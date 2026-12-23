use crate::repository::FoldersRepository;
use domain::models::folders;
use domain::persistence::folders::{ActiveModel, Column, Entity};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set, TryIntoModel,
};

impl FoldersRepository for DatabaseConnection {
    type Error = sea_orm::DbErr;

    async fn find_folder_by_public_id(
        &self,
        public_id: folders::PublicId,
    ) -> Result<Option<folders::Model>, Self::Error> {
        let folder = Entity::find()
            .filter(Column::PublicId.eq(public_id))
            .one(self)
            .await?;

        Ok(folder.map(Into::into))
    }

    async fn new_folder(
        &self,
        new_folder: folders::NewFolder,
    ) -> Result<folders::Model, Self::Error> {
        let folder = ActiveModel {
            public_id: Set(new_folder.public_id),
            encrypted_name: Set(new_folder.encrypted_name),
            expired_at: Set(new_folder.expired_at.map(|d| d.fixed_offset())),
            ..Default::default()
        }
        .save(self)
        .await?;

        Ok(folder.try_into_model()?.into())
    }

    async fn delete(&self, folder_id: folders::Id) -> Result<Option<folders::Model>, Self::Error> {
        let res = Entity::delete_by_id(folder_id)
            .exec_with_returning(self)
            .await?;

        Ok(res.map(Into::into))
    }

    async fn rename(
        &self,
        folder_id: folders::Id,
        new_name: folders::FolderName,
    ) -> Result<Option<folders::Model>, Self::Error> {
        let model = ActiveModel {
            id: Set(folder_id),
            encrypted_name: Set(new_name),
            ..Default::default()
        };

        match Entity::update(model).validate()?.exec(self).await {
            Ok(x) => Ok(Some(x.into())),
            Err(sea_orm::DbErr::RecordNotUpdated) => Ok(None),
            Err(err) => Err(err),
        }
    }
}
