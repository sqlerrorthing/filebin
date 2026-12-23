use crate::repository::FoldersRepository;
use crate::service::{CreateFolderError, FoldersService, RenameFolderError};
use chrono::{TimeDelta, Utc};
use derive_new::new;
use domain::models::folders;
use files::service::FilesService;
use id_generator::service::IdGeneratorService;
use service::business;
use service::error::ServiceError;
use std::hint::cold_path;
use std::time::Duration;
use thiserror::Error;
use tokio::spawn;
use tracing::{error, info};
use updates::service::UpdatesService;

/// Max size of the encrypted name in bytes: 32 characters, up to 4 bytes each in UTF-8
const MAX_FOLDER_NAME_SIZE: usize = 32 * 4;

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
    #[inline(always)]
    fn delete_if_expired(&self, folder: &folders::Model) -> bool {
        if folder.expired_at.is_some_and(|exp| Utc::now() > exp) {
            cold_path();

            info!("expired folder found, deleting");
            let folder_id = folder.id;
            let this = self.clone();
            spawn(async move {
                if let Err(err) = this.delete_folder(folder_id).await {
                    error!(fodler = %folder_id, error = %err, "failed to remove expired folder");
                }
            });
            true
        } else {
            false
        }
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
            .map(|res| {
                if let Some(model) = res {
                    self.updates_service.fire_folder_deleted(model);
                    return true;
                }

                false
            })
    }

    async fn rename_folder(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Result<Option<folders::Model>, ServiceError<RenameFolderError, Self::Error>> {
        match new_name.as_ref().data.len() {
            0 => return Err(business!(RenameFolderError::Empty)),
            len if len > MAX_FOLDER_NAME_SIZE => return Err(business!(RenameFolderError::TooLong)),
            _ => {}
        };

        let model = self
            .folder_repository
            .rename(folder_id, new_name.clone())
            .await
            .map_err(Error::Repository)?;

        if let Some(folder) = &model {
            if self.delete_if_expired(folder) {
                return Ok(None);
            }

            self.updates_service
                .fire_folder_renamed(folder_id, folder.encrypted_name.clone());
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
        match encrypted_name.as_ref().data.len() {
            0 => return Err(business!(CreateFolderError::EmptyName)),
            len if len > MAX_FOLDER_NAME_SIZE => {
                return Err(business!(CreateFolderError::NameTooLong));
            }
            _ => {}
        };

        let expired_at = match expires {
            Some(expires) => Some(
                TimeDelta::from_std(expires)
                    .ok()
                    .and_then(|expires| Utc::now().checked_add_signed(expires))
                    .ok_or_else(|| business!(CreateFolderError::InvalidExpiration))?,
            ),
            None => None,
        };

        let model = folders::NewFolder {
            public_id: self.id_generator_service.next_public_folder_id(),
            encrypted_name,
            expired_at,
        };

        self.folder_repository
            .new_folder(model)
            .await
            .map_err(Error::Repository)
            .map_err(Into::into)
    }
}
