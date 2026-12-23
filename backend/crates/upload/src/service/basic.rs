use crate::service::{
    ConsumeChunkError, InitiateUploadError, StreamUploadFileError, UploadPart, UploadService,
};
use auth::service::TokenService;
use bytes::{Bytes, BytesMut};
use derive_builder::Builder;
use derive_new::new;
use domain::models;
use domain::models::files::{Model, UploadFileData};
use domain::models::{encrypted_blobs, encrypted_vault};
use files::service::FilesService;
use files::storage::{
    HasRawMultipartUploadHandle, IntoRawMultipartUploadHandle, LockRawMultipartUploadHandle,
    RawMultipartUploadHandle,
};
use folders::service::FoldersService;
use futures::{Stream, StreamExt};
use nutype::nutype;
use serde::{Deserialize, Serialize};
use service::business;
use service::error::{OptionExt, ResultExt, ServiceError};
use std::marker::PhantomData;
use std::ops::ControlFlow;
use std::pin::pin;
use storage::{SetTtl, Storage};
use thiserror::Error;
use tracing::error;
use updates::service::UpdatesService;
use uuid::Uuid;

const MIN_BYTES_PER_SEC: usize = 10 * 1024;

#[derive(Builder, Debug, Clone)]
pub struct Limits {
    max_filesize: u64,
    max_files_per_folder: u32,
    max_folder_size: u64,
    max_chunk_size: usize,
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

    async fn initiate_upload(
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

        (!self.is_folder_full(folder.id, 0).await?)
            .ok_or_business(InitiateUploadError::FolderIsFull)?;

        Ok(folder)
    }

    fn upload_handle(&self, upload_id: UploadId) -> UploadHandle<SS, FilesS> {
        StorageSyncUploadHandle {
            upload_id,
            storage: self.storage.clone(),
            ttl: self.upload_ttl(),
            marker: PhantomData,
        }
    }

    async fn delete_upload_state(&self, upload_id: &UploadId) {
        _ = self
            .storage
            .bulk_delete([upload_key(upload_id), handle_key(upload_id)])
            .await
            .inspect_err(|e| error!("Failed to delete upload state: {e}"));
    }

    /// Forgets the failed upload and removes its already uploaded chunks
    async fn discard_upload(&self, handle: UploadHandle<SS, FilesS>) {
        let upload_id = handle.upload_id.clone();

        if let Err(e) = self.files_service.abort_multipart_upload(handle).await {
            error!("Failed to abort upload: {e}");
        }

        self.delete_upload_state(&upload_id).await;
    }
}

impl<FilesS, FoldersS, TS, US, SS> BasicUploadService<FilesS, FoldersS, TS, US, SS> {
    fn upload_ttl(&self) -> u32 {
        (self.limits.max_chunk_size / MIN_BYTES_PER_SEC) as u32 * 2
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

impl ActiveUpload {
    fn into_upload_file_data(self, data_meta: encrypted_vault::Model) -> UploadFileData {
        UploadFileData {
            file_size: self.bytes_received,
            meta: self.file_meta,
            data_meta,
            folder_id: self.folder_id,
        }
    }
}

struct StorageSyncUploadHandle<S, R> {
    upload_id: UploadId,
    storage: S,
    ttl: u32,
    marker: PhantomData<fn() -> R>,
}

type UploadHandle<S, FilesS> = StorageSyncUploadHandle<
    S,
    <<FilesS as FilesService>::MultipartUploadHandle as HasRawMultipartUploadHandle>::Raw,
>;

impl<S: Storage, R> Clone for StorageSyncUploadHandle<S, R> {
    fn clone(&self) -> Self {
        Self {
            upload_id: self.upload_id.clone(),
            storage: self.storage.clone(),
            ttl: self.ttl,
            marker: self.marker,
        }
    }
}

impl<S, R: RawMultipartUploadHandle> HasRawMultipartUploadHandle for StorageSyncUploadHandle<S, R> {
    type Raw = R;
}

impl<S: Storage, R: RawMultipartUploadHandle> IntoRawMultipartUploadHandle
    for StorageSyncUploadHandle<S, R>
{
    type Rest = Self;

    async fn into_raw(self) -> Option<(Self::Raw, Self::Rest)> {
        let handle: R = self.storage.get(handle_key(&self.upload_id)).await.ok()??;
        Some((handle, self))
    }

    fn from_raw(_: Self::Raw, rest: Self::Rest) -> Self {
        rest
    }
}

impl<S: Storage, R: RawMultipartUploadHandle> LockRawMultipartUploadHandle
    for StorageSyncUploadHandle<S, R>
{
    type ReadRaw<'a> = Box<R>;

    async fn read_raw<'a>(&'a self) -> Option<Self::ReadRaw<'a>> {
        let handle: R = self.storage.get(handle_key(&self.upload_id)).await.ok()??;
        Some(Box::new(handle))
    }

    async fn with_write<T: Send>(&self, f: impl FnOnce(&mut Self::Raw) -> T + Send) -> Option<T> {
        let key = handle_key(&self.upload_id);
        let mut handle: R = self.storage.get(key.clone()).await.ok()??;
        let result = f(&mut handle);

        self.storage
            .set(key, &handle, Some(self.ttl))
            .await
            .inspect_err(|e| error!("Failed to update handle state: {e}"))
            .ok()?;

        Some(result)
    }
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
        let (upload_id, chunk_size) =
            UploadService::initiate_upload(self, public_id, token, file_meta)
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

        self.discard_upload(self.upload_handle(upload_id)).await;
        Err(business!(error))
    }

    async fn initiate_upload(
        &self,
        public_id: models::folders::PublicId,
        token: String,
        file_meta: encrypted_blobs::Model,
    ) -> Result<(Self::UploadId, usize), ServiceError<InitiateUploadError, Self::Error>> {
        let folder = self.initiate_upload(public_id, token).await?;

        let handle = self
            .files_service
            .initiate_storage_upload()
            .await
            .map_err(Error::Files)?
            .into_raw()
            .await
            .expect("should be valid handle right after initialization")
            .0;

        let upload = ActiveUpload {
            bytes_received: 0,
            folder_id: folder.id,
            file_meta,
        };

        let upload_id = UploadId::new(Uuid::now_v7());

        self.storage
            .set(upload_key(&upload_id), &upload, Some(self.upload_ttl()))
            .await
            .map_err(Error::Storage)?;

        self.storage
            .set(handle_key(&upload_id), &handle, Some(self.upload_ttl()))
            .await
            .map_err(Error::Storage)?;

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
            .storage
            .get(upload_key(&upload_id))
            .await
            .map_err(Error::Storage)?
            .ok_or_business(ConsumeChunkError::NotFound)?;

        let handle = self.upload_handle(upload_id.clone());

        if len as i64 + upload.bytes_received > self.limits.max_filesize as _ {
            self.discard_upload(handle).await;
            return Err(business!(ConsumeChunkError::FileTooLarge));
        }

        if self
            .is_folder_full(upload.folder_id, upload.bytes_received as u64 + len as u64)
            .await?
        {
            self.discard_upload(handle).await;
            return Err(business!(ConsumeChunkError::FolderIsFull));
        }

        self.storage
            .set_ex(upload_key(&upload_id), Some(self.upload_ttl()))
            .await
            .map_err(Error::Storage)?;

        if !bytes.is_empty() {
            if let Err(e) = self
                .files_service
                .upload_file_chunk(bytes, handle.clone())
                .await
            {
                self.discard_upload(handle).await;
                return Err(Error::Files(e).into());
            }

            upload.bytes_received += len as i64;
            self.storage
                .set(upload_key(&upload_id), &upload, SetTtl::Keep)
                .await
                .map_err(Error::Storage)?;
        }

        match (len == self.limits.max_chunk_size, data_meta) {
            (true, None) => Ok(ControlFlow::Continue(())),
            (_, Some(meta)) => {
                if upload.bytes_received == 0 {
                    self.discard_upload(handle).await;
                    return Err(business!(ConsumeChunkError::EmptyChunk));
                }

                let file = match self
                    .files_service
                    .complete_multipart_upload(upload.into_upload_file_data(meta), handle.clone())
                    .await
                {
                    Ok(file) => file,
                    Err(e) => {
                        self.discard_upload(handle).await;
                        return Err(Error::Files(e).into());
                    }
                };

                self.delete_upload_state(&upload_id).await;
                self.updates_service.fire_file_uploaded(file.clone());
                Ok(ControlFlow::Break(file))
            }
            (false, None) => {
                self.discard_upload(handle).await;
                Err(business!(ConsumeChunkError::InvalidFinalChunk))
            }
        }
    }
}

fn upload_key(upload_id: &UploadId) -> String {
    format!("uploading:{upload_id}")
}

fn handle_key(upload_id: &UploadId) -> String {
    format!("uploading:{upload_id}:handle")
}
