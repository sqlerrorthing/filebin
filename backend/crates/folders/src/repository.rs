use chrono::{DateTime, Utc};
use domain::models::folders;
use service::service;

pub mod cache;
pub mod db;

#[service]
pub trait FoldersRepository {
    type Error;

    #[result]
    async fn find_folder_by_public_id(
        &self,
        public_id: folders::PublicId,
    ) -> Option<folders::Model>;

    /// Returns up to `limit` folders that expired before `now`, the oldest first
    #[result]
    async fn find_expired_folders(&self, now: DateTime<Utc>, limit: u64) -> Vec<folders::Model>;

    #[result]
    async fn new_folder(&self, new_folder: folders::NewFolder) -> folders::Model;

    #[result]
    async fn delete(&self, folder_id: folders::Id) -> Option<folders::Model>;

    #[result]
    async fn rename(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Option<folders::Model>;
}
