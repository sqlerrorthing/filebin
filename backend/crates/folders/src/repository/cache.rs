use crate::repository::FoldersRepository;
use cache::Cache;
use chrono::{DateTime, Utc};
use domain::models::folders;
use storage::Storage;

const PREFIX: &str = "cache:folders";

fn key_by_public_id(public_id: &folders::PublicId) -> String {
    format!("{PREFIX}:pub:{public_id}")
}

impl<S, R> FoldersRepository for Cache<S, R>
where
    S: Storage,
    R: FoldersRepository,
{
    type Error = R::Error;

    async fn find_folder_by_public_id(
        &self,
        public_id: folders::PublicId,
    ) -> Result<Option<folders::Model>, Self::Error> {
        self.load_or_cache(key_by_public_id(&public_id), async |repo| {
            repo.find_folder_by_public_id(public_id).await
        })
        .await
    }

    async fn find_expired_folders(
        &self,
        now: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<folders::Model>, Self::Error> {
        self.repository().find_expired_folders(now, limit).await
    }

    async fn new_folder(
        &self,
        new_folder: folders::NewFolder,
    ) -> Result<folders::Model, Self::Error> {
        self.repository().new_folder(new_folder).await
    }

    async fn delete(&self, folder_id: folders::Id) -> Result<Option<folders::Model>, Self::Error> {
        let folder = self.repository().delete(folder_id).await?;
        if let Some(folder) = &folder {
            self.clear_cache_keys([key_by_public_id(&folder.public_id)])
                .await;
        }
        Ok(folder)
    }

    async fn rename(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Result<Option<folders::Model>, Self::Error> {
        let folder = self.repository().rename(folder_id, new_name).await?;
        if let Some(folder) = &folder {
            self.clear_cache_keys([key_by_public_id(&folder.public_id)])
                .await;
        }
        Ok(folder)
    }
}
