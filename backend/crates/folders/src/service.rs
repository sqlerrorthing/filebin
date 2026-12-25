pub mod basic;

use domain::models::folders;
use service::service;
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RenameFolderError {
    #[error("folder name is empty")]
    Empty,
    #[error("folder name is too long")]
    TooLong,
}

#[derive(Debug, Error)]
pub enum CreateFolderError {
    #[error("folder name is empty")]
    EmptyName,
    #[error("folder name is too long")]
    NameTooLong,
    #[error("invalid expiration")]
    InvalidExpiration,
}

#[service]
pub trait FoldersService {
    type Error;

    #[result]
    async fn delete_folder(&self, folder_id: folders::Id) -> bool;

    /// Deletes all expired folders with their files, returning how many were deleted
    #[result]
    async fn delete_expired_folders(&self) -> u64;

    #[result(RenameFolderError)]
    async fn rename_folder(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Option<folders::Model>;

    #[result]
    async fn find_folder_by_public_id(
        &self,
        public_id: folders::PublicId,
    ) -> Option<folders::Model>;

    /// Without `expires` the folder lives for the longest allowed time
    #[result(CreateFolderError)]
    async fn create_folder(
        &self,
        encrypted_name: folders::FolderName,
        expires: Option<Duration>,
    ) -> folders::Model;
}
