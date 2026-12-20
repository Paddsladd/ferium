use crate::{
    default_semaphore,
    download::{clean, clean_links, download, link, remove_dupes, share},
    println_above, CROSS, SEMAPHORE, STYLE_NO, TICK,
};
use anyhow::{anyhow, bail, Result};
use colored::Colorize as _;
use indicatif::ProgressBar;
use libium::{
    config::{
        filters::ProfileParameters as _,
        structs::{Mod, ModIdentifier, ModLoader, Profile},
    },
    upgrade::{mod_downloadable, DownloadData},
};
use parking_lot::Mutex;
use std::{
    fs::read_dir,
    mem::take,
    path::{absolute, Path},
    sync::{mpsc, Arc},
    time::Duration,
};
use tokio::task::JoinSet;

/// Get the latest compatible downloadable for the mods in `profile`
///
/// If an error occurs with a resolving task, instead of failing immediately,
/// resolution will continue and the error return flag is set to true.
pub async fn get_platform_downloadables(profile: &Profile) -> Result<(Vec<DownloadData>, bool)> {
    let progress_bar = Arc::new(Mutex::new(ProgressBar::new(0).with_style(STYLE_NO.clone())));
    let mut tasks = JoinSet::new();
    let mut done_mods = Vec::new();
    let (mod_sender, mod_rcvr) = mpsc::channel();

    // Wrap it again in an Arc so that I can count the references to it,
    // because I cannot drop the main thread's sender due to the recursion
    let mod_sender = Arc::new(mod_sender);

    println!("{}\n", "Determining the Latest Compatible Versions".bold());
    progress_bar
        .lock()
        .enable_steady_tick(Duration::from_millis(100));
    let pad_len = profile
        .mods
        .iter()
        .map(|m| m.name.len())
        .max()
        .unwrap_or(20)
        .clamp(20, 50);

    for mod_ in profile.mods.clone() {
        mod_sender.send(mod_)?;
    }

    let mut initial = true;

    // A race condition exists where if the last task drops its sender before this thread receives the message,
    // that particular message will get ignored. I used the ostrich algorithm to solve this.

    // `initial` accounts for the edge case where at first,
    // no tasks have been spawned yet but there are messages in the channel
    while Arc::strong_count(&mod_sender) > 1 || initial {
        if let Ok(mod_) = mod_rcvr.try_recv() {
            initial = false;

            if done_mods.contains(&mod_.identifier) {
                continue;
            }

            done_mods.push(mod_.identifier.clone());
            progress_bar.lock().inc_length(1);

            let filters = profile.filters.clone();
            let dep_sender = Arc::clone(&mod_sender);
            let progress_bar = Arc::clone(&progress_bar);

            tasks.spawn(async move {
                let permit = SEMAPHORE.get_or_init(default_semaphore).acquire().await?;

                let result = mod_.fetch_download_file(filters).await;

                drop(permit);

                progress_bar.lock().inc(1);
                match result {
                    Ok(mut download_file) => {
                        println_above(
                            &progress_bar.lock(),
                            format!(
                                "{} {:pad_len$}  {}",
                                TICK.clone(),
                                mod_.name,
                                download_file.filename().dimmed()
                            ),
                        );
                        for dep in take(&mut download_file.dependencies) {
                            dep_sender.send(Mod::new(
                                format!(
                                    "Dependency: {}",
                                    match &dep {
                                        ModIdentifier::CurseForgeProject(id, _) => id.to_string(),
                                        ModIdentifier::ModrinthProject(id, _) => id.to_owned(),
                                        ModIdentifier::GitHubRepository(..) => unreachable!(),
                                    }
                                ),
                                match dep {
                                    ModIdentifier::ModrinthProject(id, Some(_)) => {
                                        ModIdentifier::ModrinthProject(id, None)
                                    }
                                    _ => dep,
                                },
                                vec![],
                                false,
                            ))?;
                        }
                        Ok(Some(download_file))
                    }
                    Err(err) => {
                        if let mod_downloadable::Error::ModrinthError(
                            ferinth::Error::RateLimitExceeded(_),
                        ) = err
                        {
                            // Immediately fail if the rate limit has been exceeded
                            progress_bar.lock().finish_and_clear();
                            bail!(err);
                        }
                        println_above(
                            &progress_bar.lock(),
                            format!("{CROSS} {:pad_len$}  {err}", mod_.name)
                                .red()
                                .to_string(),
                        );
                        Ok(None)
                    }
                }
            });
        }
    }

    Arc::try_unwrap(progress_bar)
        .map_err(|_| anyhow!("Failed to run threads to completion"))?
        .into_inner()
        .finish_and_clear();

    let tasks = tasks
        .join_all()
        .await
        .into_iter()
        .collect::<Result<Vec<_>>>()?;

    let error = tasks.iter().any(Option::is_none);
    let to_download = tasks.into_iter().flatten().collect();

    Ok((to_download, error))
}

/// Upgrade the mods in `profile`
///
/// If `shared_dir` is provided, mods are downloaded to `shared_dir`/<game version>
/// and symlinked into the output directory, so that profiles can share them.
pub async fn upgrade(profile: &Profile, shared_dir: Option<&Path>) -> Result<()> {
    let (mut to_download, error) = get_platform_downloadables(profile).await?;
    let mut to_install = Vec::new();
    if profile.output_dir.join("user").exists()
        && profile.filters.mod_loader() != Some(&ModLoader::Quilt)
    {
        for file in read_dir(profile.output_dir.join("user"))? {
            let file = file?;
            let path = file.path();
            if path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            {
                to_install.push((file.file_name(), path));
            }
        }
    }

    // Download directly to the output directory
    for downloadable in &mut to_download {
        downloadable.output = downloadable.filename().into();
    }
    remove_dupes(&mut to_download);

    // Make the path absolute so that the symlinks resolve from the output directory
    let shared_dir = shared_dir.map(absolute).transpose()?;
    // Profiles without a game version download directly to the output directory
    let version_dir = shared_dir.as_ref().and_then(|shared_dir| {
        let version = profile.filters.game_versions()?.first()?;
        Some(shared_dir.join(version))
    });
    let (to_share, mut to_link) = match &version_dir {
        Some(version_dir) => share(
            &mut to_download,
            &to_install,
            &profile.output_dir,
            version_dir,
        )?,
        None => (Vec::new(), Vec::new()),
    };

    clean(&profile.output_dir, &mut to_download, &mut to_install).await?;
    if let Some(shared_dir) = &shared_dir {
        clean_links(&profile.output_dir, &mut to_link, shared_dir)?;
    }

    if to_download.is_empty() && to_install.is_empty() && to_share.is_empty() && to_link.is_empty()
    {
        println!("\n{}", "All up to date!".bold());
    } else {
        println!("\n{}\n", "Downloading Mod Files".bold());
        if let Some(version_dir) = version_dir {
            download(version_dir, to_share, Vec::new()).await?;
        }
        download(profile.output_dir.clone(), to_download, to_install).await?;
        link(&profile.output_dir, to_link)?;
    }

    if error {
        Err(anyhow!(
            "\nCould not get the latest compatible version of some mods"
        ))
    } else {
        Ok(())
    }
}
