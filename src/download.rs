use crate::{default_semaphore, println_above, SEMAPHORE, STYLE_BYTE, TICK};
use anyhow::{anyhow, bail, Context as _, Error, Result};
use colored::Colorize as _;
use fs_extra::{
    dir::{copy as copy_dir, CopyOptions as DirCopyOptions},
    file::{move_file, CopyOptions as FileCopyOptions},
};
use indicatif::ProgressBar;
use libium::{iter_ext::IterExt as _, upgrade::DownloadData};
use parking_lot::Mutex;
use std::{
    ffi::OsString,
    fs::{copy, create_dir_all, read_dir, read_link, remove_file, rename, Metadata},
    mem::take,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::task::JoinSet;

/// Remove downloadables with duplicate filenames from `to_download`, and warn about them
pub fn remove_dupes(to_download: &mut Vec<DownloadData>) {
    let dupes = find_dupes_by_key(to_download, DownloadData::filename);
    if !dupes.is_empty() {
        println!(
            "{}",
            format!(
                "WARNING: {} duplicate files were found {}. Remove the mod it belongs to",
                dupes.len(),
                dupes
                    .into_iter()
                    .map(|i| to_download.remove(i).filename())
                    .display(", ")
            )
            .yellow()
            .bold()
        );
    }
}

/// Files to download to the shared directory, and the `(name, target)` symlinks to create
type Shared = (Vec<DownloadData>, Vec<(OsString, PathBuf)>);

/// Move the files in `to_download` that should go through the shared `version_dir` out of it
///
/// - If a file is already in `version_dir`, it will only be linked
/// - If a file was previously downloaded directly to `output_dir`, it is moved to `version_dir`
/// - If `version_dir` has a _different_ file with the same name (e.g. for another mod loader),
///   or if `to_install` has a file with that name, it is left in `to_download`
pub fn share(
    to_download: &mut Vec<DownloadData>,
    to_install: &[(OsString, PathBuf)],
    output_dir: &Path,
    version_dir: &Path,
) -> Result<Shared> {
    let mut to_share = Vec::new();
    let mut to_link = Vec::new();

    for downloadable in take(to_download) {
        let name = OsString::from(downloadable.filename());
        let shared_file = version_dir.join(&name);
        let existing_file = output_dir.join(&name);
        let matches = |file: &Metadata| file.is_file() && file.len() == downloadable.length as u64;

        // Installing would write through the symlink and overwrite the shared file
        if to_install.iter().any(|(installed, _)| *installed == name) {
            to_download.push(downloadable);
            continue;
        }

        if let Ok(file) = shared_file.metadata() {
            if !matches(&file) {
                to_download.push(downloadable);
                continue;
            }
        } else {
            create_dir_all(version_dir)?;
            if existing_file
                .symlink_metadata()
                .is_ok_and(|file| matches(&file))
            {
                move_file(&existing_file, &shared_file, &FileCopyOptions::new())?;
            } else {
                // Downloads are appended to the `.part` file, so remove any interrupted ones
                let part_file = shared_file.with_extension("part");
                if part_file.exists() {
                    remove_file(part_file)?;
                }
                to_share.push(downloadable);
            }
        }
        to_link.push((name, shared_file));
    }

    Ok((to_share, to_link))
}

/// Check the given `directory`
///
/// - If there are files there that are not in `to_download` or `to_install`, they will be moved to `directory`/.old
/// - If a file in `to_download` or `to_install` is already there, it will be removed from the respective vector
/// - If the file is a `.part` file or if the move failed, the file will be deleted
pub async fn clean(
    directory: &Path,
    to_download: &mut Vec<DownloadData>,
    to_install: &mut Vec<(OsString, PathBuf)>,
) -> Result<()> {
    remove_dupes(to_download);
    create_dir_all(directory.join(".old"))?;
    for file in read_dir(directory)? {
        let file = file?;
        // If it's a file
        if file.file_type()?.is_file() {
            let filename = file.file_name();
            let filename = filename.to_string_lossy();
            let filename = filename.as_ref();
            // If it is already downloaded
            if let Some(index) = to_download
                .iter()
                .position(|thing| filename == thing.filename())
            {
                // Don't download it
                to_download.remove(index);
            // Likewise, if it is already installed
            } else if let Some(index) = to_install.iter().position(|thing| filename == thing.0) {
                // Don't install it
                to_install.remove(index);
            // Or else, move the file to `directory`/.old
            // If the file is a `.part` file or if the move failed, delete the file
            } else if filename.ends_with("part")
                || move_file(
                    file.path(),
                    directory.join(".old").join(filename),
                    &FileCopyOptions::new(),
                )
                .is_err()
            {
                remove_file(file.path())?;
            }
        }
    }
    Ok(())
}

/// Check the symlinks in `directory` against `to_link`
///
/// Should be run after [`clean`], which ignores symlinks.
///
/// - If a symlink already points to the target of the `to_link` entry with its name, it is kept and removed from `to_link`
/// - If any other symlink points into `shared_dir`, it is a stale shared mod and is deleted
/// - If any other symlink has the name of a `to_link` entry, it is moved to `directory`/.old to make room
/// - All other symlinks are left alone
pub fn clean_links(
    directory: &Path,
    to_link: &mut Vec<(OsString, PathBuf)>,
    shared_dir: &Path,
) -> Result<()> {
    for file in read_dir(directory)? {
        let file = file?;
        if !file.file_type()?.is_symlink() {
            continue;
        }
        let name = file.file_name();
        let target = read_link(file.path())?;
        if let Some(index) = to_link
            .iter()
            .position(|(link_name, link_target)| *link_name == name && *link_target == target)
        {
            to_link.remove(index);
        // Stale shared mods are deleted; other symlinks in the way are moved to .old, or deleted if that fails
        } else if target.starts_with(shared_dir)
            || (to_link.iter().any(|(link_name, _)| *link_name == name)
                && rename(file.path(), directory.join(".old").join(&name)).is_err())
        {
            remove_file(file.path())?;
        }
    }
    Ok(())
}

/// Create a symlink in `output_dir` for each `(name, target)` in `to_link`
pub fn link(output_dir: &Path, to_link: Vec<(OsString, PathBuf)>) -> Result<()> {
    for (name, target) in to_link {
        let link = output_dir.join(&name);
        #[cfg(unix)]
        let result = std::os::unix::fs::symlink(&target, &link);
        #[cfg(windows)]
        let result = std::os::windows::fs::symlink_file(&target, &link);
        result.with_context(|| {
            format!(
                "Failed to create symlink {} -> {}",
                link.display(),
                target.display()
            )
        })?;
        println!(
            "{} Linked             {}",
            *TICK,
            name.to_string_lossy().dimmed()
        );
    }
    Ok(())
}

/// Construct a `to_install` vector from the `directory`
pub fn read_overrides(directory: &Path) -> Result<Vec<(OsString, PathBuf)>> {
    let mut to_install = Vec::new();
    if directory.exists() {
        for file in read_dir(directory)? {
            let file = file?;
            to_install.push((file.file_name(), file.path()));
        }
    }
    Ok(to_install)
}

/// Download and install the files in `to_download` and `to_install` to `output_dir`
pub async fn download(
    output_dir: PathBuf,
    to_download: Vec<DownloadData>,
    to_install: Vec<(OsString, PathBuf)>,
) -> Result<()> {
    let progress_bar = Arc::new(Mutex::new(
        ProgressBar::new(
            to_download
                .iter()
                .map(|downloadable| downloadable.length as u64)
                .sum(),
        )
        .with_style(STYLE_BYTE.clone()),
    ));
    progress_bar
        .lock()
        .enable_steady_tick(Duration::from_millis(100));
    let mut tasks = JoinSet::new();
    let client = reqwest::Client::new();

    for downloadable in to_download {
        let progress_bar = Arc::clone(&progress_bar);
        let client = client.clone();
        let output_dir = output_dir.clone();

        tasks.spawn(async move {
            let _permit = SEMAPHORE.get_or_init(default_semaphore).acquire().await?;

            let (length, filename) = downloadable
                .download(client, &output_dir, |additional| {
                    progress_bar.lock().inc(additional as u64);
                })
                .await?;
            println_above(
                &progress_bar.lock(),
                format!(
                    "{} Downloaded  {:>7}  {}",
                    *TICK,
                    size::Size::from_bytes(length)
                        .format()
                        .with_base(size::Base::Base10)
                        .to_string(),
                    filename.dimmed(),
                ),
            );
            Ok::<(), Error>(())
        });
    }
    for res in tasks.join_all().await {
        res?;
    }
    Arc::try_unwrap(progress_bar)
        .map_err(|_| anyhow!("Failed to run threads to completion"))?
        .into_inner()
        .finish_and_clear();
    for (name, path) in to_install {
        if path.is_file() {
            copy(path, output_dir.join(&name))?;
        } else if path.is_dir() {
            let mut copy_options = DirCopyOptions::new();
            copy_options.overwrite = true;
            copy_dir(path, &output_dir, &copy_options)?;
        } else {
            bail!("Could not determine whether installable is a file or folder")
        }
        println!(
            "{} Installed          {}",
            *TICK,
            name.to_string_lossy().dimmed()
        );
    }

    Ok(())
}

/// Find duplicates of the items in `slice` using a value obtained by the `key` closure
///
/// Returns the indices of duplicate items in reverse order for easy removal
fn find_dupes_by_key<T, V, F>(slice: &mut [T], key: F) -> Vec<usize>
where
    V: Eq + Ord,
    F: Fn(&T) -> V,
{
    let mut indices = Vec::new();
    if slice.len() < 2 {
        return indices;
    }
    slice.sort_unstable_by_key(&key);
    for i in 0..(slice.len() - 1) {
        if key(&slice[i]) == key(&slice[i + 1]) {
            indices.push(i);
        }
    }
    indices.reverse();
    indices
}
