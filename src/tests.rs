#![expect(clippy::unwrap_used)]

use crate::{
    actual_main,
    cli::{Ferium, FilterArguments, ModpackSubCommands, Platform, ProfileSubCommands, SubCommands},
};
use anyhow::Result;
use libium::config::structs::ModLoader;
use std::{
    assert_matches,
    env::current_dir,
    fs::{copy, create_dir_all},
    path::PathBuf,
    sync::LazyLock,
};
use tokio::runtime::Runtime;

const DEFAULT: Ferium = Ferium {
    subcommand: SubCommands::Profile { subcommand: None },
    threads: None,
    parallel_tasks: 10,
    github_token: None,
    curseforge_api_key: None,
    config_file: None,
    #[cfg(not(windows))]
    shared_dir: None,
};

/// The API clients are shared statics, and the GitHub client only works while the runtime that
/// it was first used in is alive. So all the tests have to run in the same runtime.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());

fn run(args: Ferium) -> Result<()> {
    RUNTIME.block_on(actual_main(args))
}

fn get_args(subcommand: SubCommands, config_file: Option<&str>) -> Ferium {
    let running = PathBuf::from(".")
        .join("tests")
        .join("configs")
        .join("running")
        .join(format!("{:X}.json", rand::random::<u32>()));
    let _ = create_dir_all(running.parent().unwrap());
    if let Some(config_file) = config_file {
        copy(format!("./tests/configs/{config_file}.json"), &running).unwrap();
    }
    Ferium {
        subcommand,
        config_file: Some(running),
        ..DEFAULT
    }
}

// TODO
// #[test]
// fn arg_parse() {}

#[test]
fn create_profile_no_profiles_to_import() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Create {
                    // There should be no other profiles to import mods from
                    import: Some(None),
                    game_version: vec!["1.21.4".to_owned()],
                    mod_loader: Some(ModLoader::Fabric),
                    name: Some("Test Profile".to_owned()),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods")),
                })
            },
            None,
        )),
        Err(_),
    );
}

#[test]
fn create_profile_rel_dir() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Create {
                    // There should be no other profiles to import mods from
                    import: Some(None),
                    game_version: vec!["1.21.4".to_owned()],
                    mod_loader: Some(ModLoader::Fabric),
                    name: Some("Test Profile".to_owned()),
                    output_dir: Some(PathBuf::from(".").join("tests").join("mods")),
                })
            },
            None,
        )),
        Err(_),
    );
}

#[test]
fn create_profile_import_mods() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Create {
                    // There should be no other profiles to import mods from
                    import: Some(Some("Default Modded".to_owned())),
                    game_version: vec!["1.21.4".to_owned()],
                    mod_loader: Some(ModLoader::Fabric),
                    name: Some("Test Profile".to_owned()),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods")),
                })
            },
            Some("one_profile_full"),
        )),
        Ok(()),
    );
}

#[test]
fn create_profile_existing_name() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Create {
                    import: None,
                    game_version: vec!["1.21.4".to_owned()],
                    mod_loader: Some(ModLoader::Fabric),
                    name: Some("Default Modded".to_owned()),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods"))
                })
            },
            None,
        )),
        Ok(()),
    );
}

#[test]
fn create_profile() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Create {
                    import: None,
                    game_version: vec!["1.21.4".to_owned()],
                    mod_loader: Some(ModLoader::Fabric),
                    name: Some("Test Profile".to_owned()),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods"))
                })
            },
            None,
        )),
        Ok(()),
    );
}

#[test]
fn add_modrinth() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec!["starlight".to_owned()],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
fn add_curseforge() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec!["591388".to_owned()],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
#[ignore = "requires GITHUB_TOKEN, as GitHub's GraphQL API does not allow unauthenticated requests"]
fn add_github() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec!["CaffeineMC/sodium".to_owned()],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
#[ignore = "requires GITHUB_TOKEN, as GitHub's GraphQL API does not allow unauthenticated requests"]
fn add_all() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec![
                    "starlight".to_owned(),
                    "591388".to_owned(),
                    "CaffeineMC/sodium".to_owned()
                ],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
#[ignore = "requires GITHUB_TOKEN, as GitHub's GraphQL API does not allow unauthenticated requests"]
fn already_added() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec![
                    "starlight".to_owned(),
                    "591388".to_owned(),
                    "CaffeineMC/sodium".to_owned()
                ],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("one_profile_full"),
        )),
        Ok(()),
    );
}

#[test]
#[ignore = "requires GITHUB_TOKEN, as GitHub's GraphQL API does not allow unauthenticated requests"]
fn add_all_pinned() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec![
                    "starlight:HZYU0kdg".to_owned(),
                    "591388:6713391".to_owned(),
                    "CaffeineMC/sodium:RA_kwDODijHac4Kh-Lc".to_owned()
                ],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
#[ignore = "requires GITHUB_TOKEN, as GitHub's GraphQL API does not allow unauthenticated requests"]
fn add_all_invalid_pins() {
    assert_matches!(
        run(get_args(
            SubCommands::Add {
                identifiers: vec![
                    "starlight:ihzX2Dvy".to_owned(),
                    "591388:4947005".to_owned(),
                    "CaffeineMC/sodium:kwDODijHac4Kh".to_owned()
                ],
                force: false,
                filters: FilterArguments::default(),
            },
            Some("empty_profile"),
        )),
        Err(_),
    );
}

#[test]
fn scan() {
    assert_matches!(
        run(get_args(
            SubCommands::Scan {
                platform: Platform::default(),
                directory: Some(current_dir().unwrap().join("tests").join("test_mods")),
                force: false,
            },
            Some("empty_profile"),
        )),
        Ok(()),
    );
}

#[test]
fn modpack_add_modrinth() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Add {
                    identifier: "1KVo5zza".to_owned(),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods")),
                    install_overrides: Some(true),
                })
            },
            Some("empty")
        )),
        Ok(()),
    );
}

#[test]
fn modpack_add_curseforge() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Add {
                    identifier: "452013".to_owned(),
                    output_dir: Some(current_dir().unwrap().join("tests").join("mods")),
                    install_overrides: Some(true),
                })
            },
            Some("empty")
        )),
        Ok(()),
    );
}

#[test]
fn list_no_profile() {
    assert_matches!(
        run(get_args(
            SubCommands::List {
                verbose: false,
                markdown: false
            },
            Some("empty"),
        )),
        Err(_),
    );
}

#[test]
fn list_empty_profile() {
    assert_matches!(
        run(get_args(
            SubCommands::List {
                verbose: false,
                markdown: false
            },
            Some("empty_profile"),
        )),
        Err(_),
    );
}

#[test]
fn list() {
    assert_matches!(
        run(get_args(
            SubCommands::List {
                verbose: false,
                markdown: false
            },
            Some("one_profile_full"),
        )),
        Ok(()),
    );
}

#[test]
fn list_verbose() {
    assert_matches!(
        run(get_args(
            SubCommands::List {
                verbose: true,
                markdown: false
            },
            Some("one_profile_full"),
        )),
        Ok(()),
    );
}

#[test]
fn list_markdown() {
    assert_matches!(
        run(get_args(
            SubCommands::List {
                verbose: true,
                markdown: true
            },
            Some("one_profile_full"),
        )),
        Ok(()),
    );
}

#[test]
fn list_profiles() {
    assert_matches!(
        run(get_args(
            SubCommands::Profiles,
            Some("two_profiles_one_empty"),
        )),
        Ok(()),
    );
}

#[test]
fn list_modpacks() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpacks,
            Some("two_modpacks_mdactive"),
        )),
        Ok(()),
    );
}

#[test]
fn upgrade() {
    assert_matches!(
        run(get_args(SubCommands::Upgrade, Some("one_profile_full"))),
        Ok(()),
    );
}

#[test]
fn upgrade_md_modpacks() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Upgrade)
            },
            Some("two_modpacks_mdactive")
        )),
        Ok(()),
    );
}

#[test]
fn upgrade_cf_modpack() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Upgrade)
            },
            Some("two_modpacks_cfactive")
        )),
        Ok(()),
    );
}

#[test]
fn profile_switch() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Switch {
                    profile_name: Some("Profile Two".to_owned())
                })
            },
            Some("two_profiles_one_empty")
        )),
        Ok(()),
    );
}

#[test]
fn modpack_switch() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Switch {
                    modpack_name: Some("MR Fabulously Optimised".to_owned())
                })
            },
            Some("two_modpacks_cfactive")
        )),
        Ok(()),
    );
}

#[test]
fn remove_fail() {
    assert_matches!(
        run(get_args(
            SubCommands::Remove {
                mod_names: vec![
                    "starlght (fabric)".to_owned(),
                    "incendum".to_owned(),
                    "sodum".to_owned(),
                ]
            },
            Some("two_profiles_one_empty")
        )),
        Err(_),
    );
}

#[test]
fn remove_name() {
    assert_matches!(
        run(get_args(
            SubCommands::Remove {
                mod_names: vec![
                    "starlight (fabric)".to_owned(),
                    "incendium".to_owned(),
                    "sodium".to_owned(),
                ]
            },
            Some("two_profiles_one_empty")
        )),
        Ok(()),
    );
}

#[test]
fn remove_id() {
    assert_matches!(
        run(get_args(
            SubCommands::Remove {
                mod_names: vec![
                    "H8CaAYZC".to_owned(),
                    "591388".to_owned(),
                    "caffeinemc/sodium".to_owned(),
                ]
            },
            Some("two_profiles_one_empty")
        )),
        Ok(()),
    );
}

#[test]
fn remove_slug() {
    // Load the slugs into the config first
    let mut args = get_args(
        SubCommands::List {
            verbose: true,
            markdown: false,
        },
        Some("two_profiles_one_empty"),
    );
    assert_matches!(run(args.clone()), Ok(()));

    args.subcommand = SubCommands::Remove {
        mod_names: vec![
            "starlight".to_owned(),
            "incendium".to_owned(),
            "sodium".to_owned(),
        ],
    };
    assert_matches!(run(args), Ok(()));
}

#[test]
fn delete_profile() {
    assert_matches!(
        run(get_args(
            SubCommands::Profile {
                subcommand: Some(ProfileSubCommands::Delete {
                    profile_name: Some("Profile Two".to_owned()),
                    switch_to: None
                })
            },
            Some("two_profiles_one_empty")
        )),
        Ok(()),
    );
}

#[test]
fn delete_modpack() {
    assert_matches!(
        run(get_args(
            SubCommands::Modpack {
                subcommand: Some(ModpackSubCommands::Delete {
                    modpack_name: Some("MR Fabulously Optimised".to_owned()),
                    switch_to: None
                })
            },
            Some("two_modpacks_cfactive")
        )),
        Ok(()),
    );
}
