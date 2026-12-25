use crate::repository::FoldersRepository;
use crate::service::{CreateFolderError, FoldersService, RenameFolderError};
use chrono::{DateTime, Utc};
use derive_new::new;
use domain::models::folders;
use files::service::FilesService;
use id_generator::service::IdGeneratorService;
use service::business;
use service::error::ServiceError;
use std::time::Duration;
use thiserror::Error;
use tokio::spawn;
use tracing::{error, info};
use updates::service::{FolderUpdateKind, UpdatesService};

/// Max size of the encrypted name in bytes: 32 characters, up to 4 bytes each in UTF-8
const MAX_FOLDER_NAME_SIZE: usize = 32 * 4;

const MIN_LIFETIME: Duration = Duration::from_secs(60);
const MAX_LIFETIME: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// How many expired folders are loaded at once
const EXPIRED_BATCH_SIZE: u64 = 100;

fn expiration_date(
    now: DateTime<Utc>,
    expires: Option<Duration>,
) -> Result<DateTime<Utc>, CreateFolderError> {
    let lifetime = expires.unwrap_or(MAX_LIFETIME);

    if !(MIN_LIFETIME..=MAX_LIFETIME).contains(&lifetime) {
        return Err(CreateFolderError::InvalidExpiration);
    }

    Ok(now + lifetime)
}

#[derive(Debug, Clone, new)]
pub struct BasicFoldersService<FR, FS, IGS, US> {
    folder_repository: FR,
    files_service: FS,
    id_generator_service: IGS,
    updates_service: US,
}

#[derive(Debug, Error)]
pub enum Error<FR: FoldersRepository, FS: FilesService> {
    #[error("folders repository error: {0}")]
    Repository(#[source] FR::Error),
    #[error("files service error: {0}")]
    Files(#[source] FS::Error),
}

impl<FR, FS, IGS, US> BasicFoldersService<FR, FS, IGS, US>
where
    FR: FoldersRepository,
    FS: FilesService,
    IGS: IdGeneratorService,
    US: UpdatesService,
    Self: Clone,
{
    /// Returns if expired
    fn delete_if_expired(&self, folder: &folders::Model) -> bool {
        if folder.expired_at.is_none_or(|exp| Utc::now() <= exp) {
            return false;
        }

        info!("expired folder found, deleting");
        let folder_id = folder.id;
        let this = self.clone();
        spawn(async move {
            if let Err(err) = this.delete_folder(folder_id).await {
                error!(folder = %folder_id, error = %err, "failed to remove expired folder");
            }
        });

        true
    }
}

impl<FR, FS, IGS, US> FoldersService for BasicFoldersService<FR, FS, IGS, US>
where
    FR: FoldersRepository,
    FS: FilesService,
    IGS: IdGeneratorService,
    US: UpdatesService,
    Self: Clone,
{
    type Error = Error<FR, FS>;

    async fn delete_folder(&self, folder_id: folders::Id) -> Result<bool, Self::Error> {
        self.files_service
            .delete_files_from_folder(folder_id)
            .await
            .map_err(Error::Files)?;

        self.folder_repository
            .delete(folder_id)
            .await
            .map_err(Error::Repository)
            .map(|folder| {
                let Some(folder) = folder else {
                    return false;
                };

                self.updates_service
                    .fire(folder_id, FolderUpdateKind::FolderDeleted { folder });
                true
            })
    }

    async fn delete_expired_folders(&self) -> Result<u64, Self::Error> {
        let mut deleted = 0;

        loop {
            let folders = self
                .folder_repository
                .find_expired_folders(Utc::now(), EXPIRED_BATCH_SIZE)
                .await
                .map_err(Error::Repository)?;
            let is_last = (folders.len() as u64) < EXPIRED_BATCH_SIZE;

            for folder in folders {
                if self.delete_folder(folder.id).await? {
                    deleted += 1;
                }
            }

            if is_last {
                return Ok(deleted);
            }
        }
    }

    async fn rename_folder(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Result<Option<folders::Model>, ServiceError<RenameFolderError, Self::Error>> {
        match new_name.data.len() {
            0 => return Err(business!(RenameFolderError::Empty)),
            1..=MAX_FOLDER_NAME_SIZE => {}
            _ => return Err(business!(RenameFolderError::TooLong)),
        }

        let model = self
            .folder_repository
            .rename(folder_id, new_name)
            .await
            .map_err(Error::Repository)?;

        if let Some(folder) = &model {
            if self.delete_if_expired(folder) {
                return Ok(None);
            }

            self.updates_service.fire(
                folder_id,
                FolderUpdateKind::FolderRenamed {
                    new_folder_name: folder.encrypted_name.clone(),
                },
            );
        }

        Ok(model)
    }

    async fn find_folder_by_public_id(
        &self,
        public_id: folders::PublicId,
    ) -> Result<Option<folders::Model>, Self::Error> {
        let folder = self
            .folder_repository
            .find_folder_by_public_id(public_id)
            .await
            .map_err(Error::Repository)?;

        if let Some(folder) = &folder
            && self.delete_if_expired(folder)
        {
            return Ok(None);
        }

        Ok(folder)
    }

    async fn create_folder(
        &self,
        encrypted_name: folders::FolderName,
        expires: Option<Duration>,
    ) -> Result<folders::Model, ServiceError<CreateFolderError, Self::Error>> {
        match encrypted_name.data.len() {
            0 => return Err(business!(CreateFolderError::EmptyName)),
            1..=MAX_FOLDER_NAME_SIZE => {}
            _ => return Err(business!(CreateFolderError::NameTooLong)),
        }

        let expired_at = expiration_date(Utc::now(), expires).map_err(|e| business!(e))?;

        let model = folders::NewFolder {
            public_id: self.id_generator_service.next_public_folder_id(),
            encrypted_name,
            expired_at: Some(expired_at),
        };

        self.folder_repository
            .new_folder(model)
            .await
            .map_err(Error::Repository)
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_without_expiration_gets_the_longest_lifetime() {
        let now = Utc::now();
        assert_eq!(expiration_date(now, None).unwrap(), now + MAX_LIFETIME);
    }

    #[test]
    fn lifetime_must_be_within_limits() {
        let now = Utc::now();
        let second = Duration::from_secs(1);

        for lifetime in [MIN_LIFETIME, MAX_LIFETIME] {
            assert_eq!(
                expiration_date(now, Some(lifetime)).unwrap(),
                now + lifetime
            );
        }
        for lifetime in [
            Duration::ZERO,
            MIN_LIFETIME - second,
            MAX_LIFETIME + second,
            Duration::MAX,
        ] {
            assert!(expiration_date(now, Some(lifetime)).is_err());
        }
    }
}
