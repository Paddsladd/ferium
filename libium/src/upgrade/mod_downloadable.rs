use super::{
    check, from_gh_asset, from_gh_releases, from_mr_version, try_from_cf_file,
    DistributionDeniedError, DownloadData, Metadata,
};
use crate::{
    config::{
        filters::Filter,
        structs::{Mod, ModIdentifier},
    },
    iter_ext::IterExt as _,
    CURSEFORGE_API, GITHUB_API, MODRINTH_API,
};
use octocrab::{models::repos::Release, Page};
use std::{cmp::Reverse, mem::take};

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub enum Error {
    DistributionDenied(#[from] DistributionDeniedError),
    CheckError(#[from] super::check::Error),
    #[error("The pin provided is an invalid identifier")]
    InvalidPinID,
    #[error("Modrinth: {0}")]
    ModrinthError(#[from] ferinth::Error),
    #[error("CurseForge: {0}")]
    CurseForgeError(#[from] furse::Error),
    #[error("GitHub: {0:#?}")]
    GitHubError(#[from] octocrab::Error),
}
type Result<T> = std::result::Result<T, Error>;

/// Get the most recent releases of a GitHub repository
async fn first_releases_page(owner: &str, repo: &str) -> Result<Page<Release>> {
    Ok(GITHUB_API
        .repos(owner, repo)
        .releases()
        .list()
        .per_page(100)
        .send()
        .await?)
}

impl Mod {
    /// Get the index of the latest file that matches the filters
    async fn select_file(
        &self,
        files: &[(Metadata, DownloadData)],
        profile_filters: &[Filter],
    ) -> Result<usize> {
        Ok(check::select_latest(
            files.iter().map(|(m, _)| m),
            if self.override_filters {
                self.filters.clone()
            } else {
                [profile_filters, &self.filters].concat()
            },
        )
        .await?)
    }

    pub async fn fetch_download_file(&self, profile_filters: Vec<Filter>) -> Result<DownloadData> {
        match &self.identifier {
            ModIdentifier::CurseForgeProject(mod_id, Some(pin)) => {
                Ok(try_from_cf_file(CURSEFORGE_API.get_mod_file(*mod_id, *pin).await?)?.1)
            }
            ModIdentifier::ModrinthProject(_, Some(pin)) => {
                Ok(from_mr_version(MODRINTH_API.version_get(pin).await?).1)
            }
            ModIdentifier::GitHubRepository((owner, repo), Some(pin)) => {
                let mut page = first_releases_page(owner, repo).await?;
                loop {
                    if let Some(asset) = take(&mut page.items)
                        .into_iter()
                        .flat_map(|release| release.assets)
                        .find(|asset| &asset.node_id == pin)
                    {
                        return Ok(from_gh_asset(asset));
                    }
                    page = GITHUB_API
                        .get_page(&page.next)
                        .await?
                        .ok_or(Error::InvalidPinID)?;
                }
            }
            ModIdentifier::GitHubRepository((owner, repo), None) => {
                let mut page = first_releases_page(owner, repo).await?;
                let mut download_files = Vec::new();
                // Only request older releases if there is nothing compatible in the newer ones
                loop {
                    download_files.extend(from_gh_releases(take(&mut page.items)));
                    let err = match self.select_file(&download_files, &profile_filters).await {
                        Ok(index) => return Ok(download_files.swap_remove(index).1),
                        Err(
                            err @ Error::CheckError(
                                check::Error::FilterEmpty(_) | check::Error::IntersectFailure,
                            ),
                        ) => err,
                        Err(err) => return Err(err),
                    };
                    page = GITHUB_API.get_page(&page.next).await?.ok_or(err)?;
                }
            }
            id => {
                let download_files = match &id {
                    ModIdentifier::CurseForgeProject(id, None) => {
                        let mut files = CURSEFORGE_API.get_mod_files(*id).await?;
                        files.sort_unstable_by_key(|f| Reverse(f.file_date));
                        files
                            .into_iter()
                            .map(|f| try_from_cf_file(f).map_err(Into::into))
                            .collect::<Result<Vec<_>>>()?
                    }
                    ModIdentifier::ModrinthProject(id, None) => MODRINTH_API
                        .version_list(id)
                        .await?
                        .into_iter()
                        .map(from_mr_version)
                        .collect_vec(),
                    _ => unreachable!(),
                };

                let index = self.select_file(&download_files, &profile_filters).await?;
                Ok(download_files.into_iter().nth(index).unwrap().1)
            }
        }
    }
}
