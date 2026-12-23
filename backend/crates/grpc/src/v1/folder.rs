use crate::config::CONFIG;
use crate::schema::api::folder::v1::folder_service_server::FolderService;
use crate::schema::api::folder::v1::{
    CreateFolderRequest, DeleteFolderRequest, Folder, FolderUpdate, GetFolderRequest,
    LimitsResponse, OwnedFolder, RenameRequest, UpdatesRequest,
};
use crate::schema::{OptionExt, ResultExt, ServiceResultExt};
use crate::v1::dto::to_std_duration;
use crate::v1::{find_folder, find_owned_folder};
use async_trait::async_trait;
use auth::service::TokenService;
use derive_new::new;
use domain::models;
use domain::models::encrypted_blobs;
use folders::service::{CreateFolderError, RenameFolderError};
use futures::Stream;
use pbjson_types::Empty;
use tonic::codegen::tokio_stream::StreamExt;
use tonic::{Request, Response, Status};
use updates::service::UpdatesService;

#[derive(new)]
pub struct BasicGrpcFolderService<FS, TS, US> {
    folders_service: FS,
    token_service: TS,
    updates_service: US,
}

#[async_trait]
impl<FS, TS, US> FolderService for BasicGrpcFolderService<FS, TS, US>
where
    FS: folders::service::FoldersService,
    TS: TokenService,
    US: UpdatesService,
{
    async fn create_folder(
        &self,
        request: Request<CreateFolderRequest>,
    ) -> Result<Response<OwnedFolder>, Status> {
        let payload = request.into_inner();
        let folder_name = encrypted_blobs::Model::try_from(payload.name.value)?;

        let folder = self
            .folders_service
            .create_folder(
                models::folders::FolderName::new(folder_name),
                payload
                    .expires
                    .map(to_std_duration)
                    .transpose()
                    .ok_or_invalid_argument("invalid expiration")?,
            )
            .await
            .split_business()?
            .map_err(|e| match e {
                CreateFolderError::EmptyName => Status::invalid_argument("name is empty"),
                CreateFolderError::NameTooLong => Status::invalid_argument("name is too long"),
                CreateFolderError::InvalidExpiration => {
                    Status::invalid_argument("invalid expiration")
                }
            })?;

        let token = self
            .token_service
            .generate_token_for_folder_public_id(&folder.public_id)
            .await
            .ok_or_internal()?;

        Ok(Response::new(OwnedFolder {
            folder: folder.into(),
            token: token.into(),
        }))
    }

    async fn get_folder(
        &self,
        request: Request<GetFolderRequest>,
    ) -> Result<Response<Folder>, Status> {
        let id = request.into_inner().id.try_into()?;
        let folder = find_folder(&self.folders_service, id).await?;

        Ok(Response::new(folder.into()))
    }

    async fn delete_folder(
        &self,
        request: Request<DeleteFolderRequest>,
    ) -> Result<Response<Empty>, Status> {
        let folder = find_owned_folder(
            &self.folders_service,
            &self.token_service,
            request.into_inner().owned_folder,
        )
        .await?;

        if self
            .folders_service
            .delete_folder(folder.id)
            .await
            .ok_or_internal()?
        {
            Ok(Response::new(Empty {}))
        } else {
            Err(Status::not_found("folder not found"))
        }
    }

    async fn limits(&self, _: Request<Empty>) -> Result<Response<LimitsResponse>, Status> {
        Ok(Response::new(LimitsResponse {
            max_folder_size: CONFIG.limits.max_folder_size.as_u64(),
            max_files_per_folder: CONFIG.limits.max_files_per_folder,
            max_file_size: CONFIG.limits.max_filesize.as_u64(),
        }))
    }

    async fn rename(&self, request: Request<RenameRequest>) -> Result<Response<Empty>, Status> {
        let payload = request.into_inner();
        let new_name = encrypted_blobs::Model::try_from(payload.name.value)?;
        let folder = find_owned_folder(
            &self.folders_service,
            &self.token_service,
            payload.owned_folder,
        )
        .await?;

        self.folders_service
            .rename_folder(folder.id, models::folders::FolderName::new(new_name))
            .await
            .split_business()?
            .map_err(|e| match e {
                RenameFolderError::Empty => Status::invalid_argument("name is empty"),
                RenameFolderError::TooLong => Status::invalid_argument("name is too long"),
            })?
            .ok_or_not_found("folder")?;

        Ok(Response::new(Empty {}))
    }

    type UpdatesStream = impl Stream<Item = Result<FolderUpdate, Status>>;

    async fn updates(
        &self,
        request: Request<UpdatesRequest>,
    ) -> Result<Response<Self::UpdatesStream>, Status> {
        let id = request.into_inner().id.try_into()?;
        let folder = find_folder(&self.folders_service, id).await?;

        let stream = self
            .updates_service
            .subscribe_folder(folder.id)
            .map(|update| {
                Ok(FolderUpdate {
                    update: Some(update.kind.into()),
                })
            });

        Ok(Response::new(stream))
    }
}
