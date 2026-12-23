use crate::schema::api::folder::v1::files_service_server::FilesService;
use crate::schema::api::folder::v1::{
    Blob, DeleteRequest, DownloadRequest, DownloadStream, FileView, InitiateUploadRequest,
    InitiateUploadResponse, ListFilesRequest, ListFilesResponse, UploadChunkRequest,
    UploadChunkResponse, UploadRequest, upload_chunk_response, upload_request,
};
use crate::schema::{BoolExt, IntoInternal, ServiceErrorExt, ServiceResultExt};
use crate::v1::dto::FromStrExt;
use async_trait::async_trait;
use auth::service::TokenService;
use derive_new::new;
use domain::models;
use domain::models::{encrypted_blobs, encrypted_vault};
use download::service::DownloadService;
use futures::Stream;
use futures_util::{StreamExt, TryStreamExt};
use pbjson_types::Empty;
use std::ops::ControlFlow;
use tonic::{Request, Response, Status, Streaming};
use upload::service::{InitiateUploadError, StreamUploadFileError, UploadPart, UploadService};

#[derive(Debug, Clone, new)]
#[allow(clippy::redundant_field_names)]
pub struct BasicGrpcFilesService<FilesS, FoldersS, DS, US, TS> {
    files_service: FilesS,
    folders_service: FoldersS,
    download_service: DS,
    upload_service: US,
    token_service: TS,
}

fn initiate_upload_status(error: InitiateUploadError) -> Status {
    match error {
        InitiateUploadError::FolderNotFound => Status::not_found("folder not found"),
        InitiateUploadError::NoPermissions => Status::unauthenticated("no permissions"),
        InitiateUploadError::FolderIsFull => Status::aborted("folder is full"),
    }
}

#[async_trait]
impl<FilesS, FoldersS, DS, US, TS> FilesService
    for BasicGrpcFilesService<FilesS, FoldersS, DS, US, TS>
where
    FilesS: files::service::FilesService,
    FoldersS: folders::service::FoldersService,
    DS: DownloadService,
    US: UploadService,
    TS: TokenService,
{
    async fn list_files(
        &self,
        request: Request<ListFilesRequest>,
    ) -> Result<Response<ListFilesResponse>, Status> {
        let payload = request.into_inner();
        let folder: models::folders::PublicId = payload.folder.try_into()?;

        let folder = self
            .folders_service
            .find_folder_by_public_id(folder)
            .await
            .ok_or_internal()?
            .ok_or_not_found(None::<&str>)?;

        let files = self
            .files_service
            .list_folder_files(folder.id)
            .await
            .ok_or_internal()?;

        Ok(Response::new(ListFilesResponse {
            files: files.into_iter().map(Into::into).collect(),
        }))
    }

    type DownloadStream = impl Stream<Item = Result<DownloadStream, Status>>;

    async fn download(
        &self,
        request: Request<DownloadRequest>,
    ) -> Result<Response<Self::DownloadStream>, Status> {
        let inner = request.into_inner();
        let folder_id = models::folders::PublicId::try_from(inner.folder)?;
        let file_id = models::files::PublicId::try_from(inner.file)?;

        let (file, stream) = self
            .download_service
            .download_file_stream_by_public_ids(folder_id, file_id)
            .await
            .ok_or_internal()?
            .ok_or_not_found(None::<&str>)?;

        let mut vault = Some(file.data_meta);

        Ok(Response::new(
            stream
                .map_err(IntoInternal::into_internal)
                .map_ok(move |part| DownloadStream {
                    vault: vault.take().map(Into::into),
                    blob: Blob { part },
                }),
        ))
    }

    async fn delete(&self, request: Request<DeleteRequest>) -> Result<Response<Empty>, Status> {
        let payload = request.into_inner();
        let folder: models::folders::PublicId = payload.folder.folder_id.try_into()?;
        let file: models::files::PublicId = payload.file_id.try_into()?;
        let token = payload.folder.token.value;

        self.token_service
            .is_token_valid_for_folder(&folder, token)
            .await
            .ok_or_internal()?
            .ok_or_unauthenticated()?;

        let folder = self
            .folders_service
            .find_folder_by_public_id(folder)
            .await
            .ok_or_internal()?
            .ok_or_not_found("folder not found")?;

        self.files_service
            .delete_file_from_folder_by_public_id(folder.id, file)
            .await
            .ok_or_internal()?
            .ok_or_not_found("file not found")?;

        Ok(Response::new(Empty {}))
    }

    async fn upload(
        &self,
        request: Request<Streaming<UploadRequest>>,
    ) -> Result<Response<FileView>, Status> {
        let mut stream = request.into_inner();

        let Some(upload_request::Part::Header(header)) =
            stream.message().await?.and_then(|message| message.part)
        else {
            return Err(Status::invalid_argument("the first part must be a header"));
        };

        let parts = stream.map(|message| match message?.part {
            Some(upload_request::Part::Data(data)) => Ok(UploadPart::Data(data)),
            Some(upload_request::Part::Vault(vault)) => {
                encrypted_vault::Model::try_from(vault).map(UploadPart::Vault)
            }
            Some(upload_request::Part::Header(_)) | None => {
                Err(Status::invalid_argument("expected data or a vault"))
            }
        });

        let result: Result<_, _> = self
            .upload_service
            .stream_upload(
                models::folders::PublicId::try_from(header.folder.folder_id)?,
                header.folder.token.value,
                encrypted_blobs::Model::try_from(header.metadata.value)?,
                parts,
            )
            .await
            .ok_or_internal()?;

        let file = result.map_err(|e| match e {
            StreamUploadFileError::InitiateUpload(e) => initiate_upload_status(e),
            StreamUploadFileError::ConsumeChunk(e) => Status::aborted(e.to_string()),
            StreamUploadFileError::MissingVault => Status::invalid_argument(e.to_string()),
            StreamUploadFileError::Stream(status) => status,
        })?;

        Ok(Response::new(file.into()))
    }

    async fn initiate_upload(
        &self,
        request: Request<InitiateUploadRequest>,
    ) -> Result<Response<InitiateUploadResponse>, Status> {
        let request = request.into_inner();

        let result: Result<_, _> = self
            .upload_service
            .initiate_upload(
                models::folders::PublicId::try_from(request.folder.folder_id)?,
                request.folder.token.value,
                encrypted_blobs::Model::try_from(request.metadata.value)?,
            )
            .await
            .ok_or_internal()?;

        let (upload_id, chunk_size) = result.map_err(initiate_upload_status)?;

        Ok(Response::new(InitiateUploadResponse {
            upload_id: upload_id.to_string(),
            chunk_size: chunk_size as u32,
        }))
    }

    async fn upload_chunk(
        &self,
        request: Request<UploadChunkRequest>,
    ) -> Result<Response<UploadChunkResponse>, Status> {
        let request = request.into_inner();

        let result: Result<_, _> = self
            .upload_service
            .consume_chunk(
                <US as UploadService>::UploadId::from_str_or_invalid_argument(
                    &request.upload_id,
                    "upload_id",
                )?,
                request
                    .vault
                    .map(encrypted_vault::Model::try_from)
                    .transpose()?,
                request.chunk_data,
            )
            .await
            .ok_or_internal()?;

        let flow = result.map_err(|e| Status::aborted(e.to_string()))?;

        use upload_chunk_response::Result as UCRResult;

        Ok(Response::new(UploadChunkResponse {
            result: Some(match flow {
                ControlFlow::Continue(_) => UCRResult::Continue(Empty {}),
                ControlFlow::Break(file) => UCRResult::File(file.into()),
            }),
        }))
    }
}
