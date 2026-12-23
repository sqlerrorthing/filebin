use crate::service::{
    ConsumeChunkError, InitiateUploadError, StreamUploadFileError, UploadPart, UploadService,
};
use auth::service::TokenService;
use bytes::{Bytes, BytesMut};
use derive_new::new;
use domain::models;
use domain::models::files::{Model, UploadFileData};
use domain::models::{encrypted_blobs, encrypted_vault};
use files::service::FilesService;
use files::storage::MultipartUpload;
use folders::service::FoldersService;
use futures::{Stream, StreamExt};
use nutype::nutype;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use service::business;
use service::error::{OptionExt, ResultExt, ServiceError};
use std::ops::ControlFlow;
use std::pin::pin;
use storage::{SetTtl, Storage};
use thiserror::Error;
use tracing::error;
use updates::service::{FolderUpdateKind, UpdatesService};
use uuid::Uuid;

const MIN_BYTES_PER_SEC: usize = 10 * 1024;

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_filesize: u64,
    pub max_files_per_folder: u32,
    pub max_folder_size: u64,
    pub max_chunk_size: usize,
}

#[derive(Debug, Clone, new)]
pub struct BasicUploadService<FilesS, FoldersS, TS, US, SS> {
    files_service: FilesS,
    folders_service: FoldersS,
    token_service: TS,
    updates_service: US,
    storage: SS,
    limits: Limits,
}

#[derive(Debug, Error)]
pub enum Error<FilesS: FilesService, FoldersS: FoldersService, TS: TokenService, SS: Storage> {
    #[error("files service error: {0}")]
    Files(#[source] FilesS::Error),
    #[error("folders service error: {0}")]
    Folders(#[source] FoldersS::Error),
    #[error("token service error: {0}")]
    Token(#[source] TS::Error),
    #[error("storage error: {0}")]
    Storage(#[source] SS::Error),
    #[error("the multipart upload state is missing")]
    MissingMultipart,
}

impl<FilesS, FoldersS, TS, US, SS> BasicUploadService<FilesS, FoldersS, TS, US, SS>
where
    FilesS: FilesService,
    FoldersS: FoldersService,
    TS: TokenService,
    US: UpdatesService,
    SS: Storage,
{
    async fn is_folder_full(
        &self,
        folder_id: models::folders::Id,
        extended_size: u64,
    ) -> Result<bool, <Self as UploadService>::Error> {
        let files_count = self
            .files_service
            .files_count(folder_id)
            .await
            .map_err(Error::Files)?;

        if files_count >= self.limits.max_files_per_folder as u64 {
            return Ok(true);
        }

        let files_size = self
            .files_service
            .files_size(folder_id)
            .await
            .map_err(Error::Files)?
            .unwrap_or_default();

        Ok(files_size.as_u64() + extended_size > self.limits.max_folder_size)
    }

    /// Returns the folder if the token allows uploading there and the folder isn't full
    async fn authorize_upload(
        &self,
        public_id: models::folders::PublicId,
        token: String,
    ) -> Result<
        models::folders::Model,
        ServiceError<InitiateUploadError, <Self as UploadService>::Error>,
    > {
        self.token_service
            .is_token_valid_for_folder(&public_id, token)
            .await
            .map_err(Error::Token)?
            .ok_or_business(InitiateUploadError::NoPermissions)?;

        let folder = self
            .folders_service
            .find_folder_by_public_id(public_id)
            .await
            .map_err(Error::Folders)?
            .ok_or_business(InitiateUploadError::FolderNotFound)?;

        if self.is_folder_full(folder.id, 0).await? {
            return Err(business!(InitiateUploadError::FolderIsFull));
        }

        Ok(folder)
    }

    fn upload_ttl(&self) -> u32 {
        (self.limits.max_chunk_size / MIN_BYTES_PER_SEC) as u32 * 2
    }

    async fn get_state<T: DeserializeOwned>(
        &self,
        key: String,
    ) -> Result<Option<T>, <Self as UploadService>::Error> {
        self.storage.get(key).await.map_err(Error::Storage)
    }

    async fn save_state<T: Serialize + Sync>(
        &self,
        key: String,
        state: &T,
    ) -> Result<(), <Self as UploadService>::Error> {
        self.storage
            .set(key, state, self.upload_ttl())
            .await
            .map_err(Error::Storage)
    }

    async fn get_multipart(
        &self,
        upload_id: &UploadId,
    ) -> Result<MultipartUpload, <Self as UploadService>::Error> {
        self.get_state(multipart_key(upload_id))
            .await?
            .ok_or(Error::MissingMultipart)
    }

    async fn upload_part(
        &self,
        upload_id: &UploadId,
        bytes: Bytes,
    ) -> Result<(), <Self as UploadService>::Error> {
        let mut multipart = self.get_multipart(upload_id).await?;
        let part_number = multipart.take_part_number();
        self.save_state(multipart_key(upload_id), &multipart)
            .await?;

        let part = self
            .files_service
            .upload_file_part(&multipart, part_number, bytes)
            .await
            .map_err(Error::Files)?;

        // The state could have been changed by a concurrent request during the upload
        let mut multipart = self.get_multipart(upload_id).await?;
        multipart.add_part(part);
        self.save_state(multipart_key(upload_id), &multipart).await
    }

    async fn complete_upload(
        &self,
        upload_id: &UploadId,
        file: UploadFileData,
    ) -> Result<Model, <Self as UploadService>::Error> {
        let multipart = self.get_multipart(upload_id).await?;

        self.files_service
            .complete_multipart_upload(file, multipart)
            .await
            .map_err(Error::Files)
    }

    async fn delete_upload_state(&self, upload_id: &UploadId) {
        _ = self
            .storage
            .bulk_delete([upload_key(upload_id), multipart_key(upload_id)])
            .await
            .inspect_err(|e| error!("Failed to delete upload state: {e}"));
    }

    /// Forgets the failed upload and removes its already uploaded chunks
    async fn discard_upload(&self, upload_id: &UploadId) {
        let aborted = async {
            let multipart = self.get_multipart(upload_id).await?;
            self.files_service
                .abort_multipart_upload(multipart)
                .await
                .map_err(Error::Files)
        };

        if let Err(e) = aborted.await {
            error!("Failed to abort upload: {e}");
        }

        self.delete_upload_state(upload_id).await;
    }
}

#[nutype(derive(Serialize, Deserialize, Display, Debug, Clone, FromStr))]
pub struct UploadId(Uuid);

#[derive(Serialize, Deserialize)]
struct ActiveUpload {
    bytes_received: i64,
    folder_id: models::folders::Id,
    file_meta: encrypted_blobs::Model,
}

impl<FilesS, FoldersS, TS, US, SS> UploadService
    for BasicUploadService<FilesS, FoldersS, TS, US, SS>
where
    FilesS: FilesService,
    FoldersS: FoldersService,
    TS: TokenService,
    US: UpdatesService,
    SS: Storage,
{
    type Error = Error<FilesS, FoldersS, TS, SS>;
    type UploadId = UploadId;

    async fn stream_upload<E>(
        &self,
        public_id: models::folders::PublicId,
        token: String,
        file_meta: encrypted_blobs::Model,
        parts: impl Stream<Item = Result<UploadPart, E>> + Send,
    ) -> Result<Model, ServiceError<StreamUploadFileError<E>, Self::Error>>
    where
        E: std::error::Error + Send + 'static,
    {
        let (upload_id, chunk_size) = self
            .initiate_upload(public_id, token, file_meta)
            .await
            .map_business(Into::into)?;

        let mut parts = pin!(parts);
        let mut buffer = BytesMut::new();

        let error = loop {
            match parts.next().await {
                Some(Ok(UploadPart::Data(data))) => {
                    buffer.extend_from_slice(&data);

                    while buffer.len() >= chunk_size {
                        let chunk = buffer.split_to(chunk_size).freeze();
                        _ = self
                            .consume_chunk(upload_id.clone(), None, chunk)
                            .await
                            .map_business(StreamUploadFileError::from)?;
                    }
                }
                Some(Ok(UploadPart::Vault(vault))) => {
                    let flow = self
                        .consume_chunk(upload_id.clone(), Some(vault), buffer.freeze())
                        .await
                        .map_business(StreamUploadFileError::from)?;

                    match flow {
                        ControlFlow::Break(file) => return Ok(file),
                        ControlFlow::Continue(()) => {
                            unreachable!("a chunk with a vault is always final")
                        }
                    }
                }
                Some(Err(e)) => break StreamUploadFileError::Stream(e),
                None => break StreamUploadFileError::MissingVault,
            }
        };

        self.discard_upload(&upload_id).await;
        Err(business!(error))
    }

    async fn initiate_upload(
        &self,
        public_id: models::folders::PublicId,
        token: String,
        file_meta: encrypted_blobs::Model,
    ) -> Result<(Self::UploadId, usize), ServiceError<InitiateUploadError, Self::Error>> {
        let folder = self.authorize_upload(public_id, token).await?;

        let multipart = self
            .files_service
            .initiate_storage_upload()
            .await
            .map_err(Error::Files)?;

        let upload = ActiveUpload {
            bytes_received: 0,
            folder_id: folder.id,
            file_meta,
        };

        let upload_id = UploadId::new(Uuid::now_v7());
        self.save_state(upload_key(&upload_id), &upload).await?;
        self.save_state(multipart_key(&upload_id), &multipart)
            .await?;

        Ok((upload_id, self.limits.max_chunk_size))
    }

    async fn consume_chunk(
        &self,
        upload_id: Self::UploadId,
        data_meta: Option<encrypted_vault::Model>,
        bytes: Bytes,
    ) -> Result<ControlFlow<Model>, ServiceError<ConsumeChunkError, Self::Error>> {
        let len = bytes.len();

        if len == 0 && data_meta.is_none() {
            return Err(business!(ConsumeChunkError::EmptyChunk));
        }

        if len > self.limits.max_chunk_size {
            return Err(business!(ConsumeChunkError::ChunkTooLarge));
        }

        let mut upload: ActiveUpload = self
            .get_state(upload_key(&upload_id))
            .await?
            .ok_or_business(ConsumeChunkError::NotFound)?;
        upload.bytes_received += len as i64;

        if upload.bytes_received > self.limits.max_filesize as i64 {
            self.discard_upload(&upload_id).await;
            return Err(business!(ConsumeChunkError::FileTooLarge));
        }

        if self
            .is_folder_full(upload.folder_id, upload.bytes_received as u64)
            .await?
        {
            self.discard_upload(&upload_id).await;
            return Err(business!(ConsumeChunkError::FolderIsFull));
        }

        self.storage
            .set_ex(upload_key(&upload_id), Some(self.upload_ttl()))
            .await
            .map_err(Error::Storage)?;

        if !bytes.is_empty() {
            if let Err(e) = self.upload_part(&upload_id, bytes).await {
                self.discard_upload(&upload_id).await;
                return Err(e.into());
            }

            self.storage
                .set(upload_key(&upload_id), &upload, SetTtl::Keep)
                .await
                .map_err(Error::Storage)?;
        }

        let Some(data_meta) = data_meta else {
            if len == self.limits.max_chunk_size {
                return Ok(ControlFlow::Continue(()));
            }

            self.discard_upload(&upload_id).await;
            return Err(business!(ConsumeChunkError::InvalidFinalChunk));
        };

        if upload.bytes_received == 0 {
            self.discard_upload(&upload_id).await;
            return Err(business!(ConsumeChunkError::EmptyChunk));
        }

        let file = UploadFileData {
            folder_id: upload.folder_id,
            data_meta,
            meta: upload.file_meta,
            file_size: upload.bytes_received,
        };

        let file = match self.complete_upload(&upload_id, file).await {
            Ok(file) => file,
            Err(e) => {
                self.discard_upload(&upload_id).await;
                return Err(e.into());
            }
        };

        self.delete_upload_state(&upload_id).await;
        self.updates_service.fire(
            file.folder_id,
            FolderUpdateKind::FileUploaded { file: file.clone() },
        );

        Ok(ControlFlow::Break(file))
    }
}

fn upload_key(upload_id: &UploadId) -> String {
    format!("uploading:{upload_id}")
}

fn multipart_key(upload_id: &UploadId) -> String {
    format!("uploading:{upload_id}:handle")
}
