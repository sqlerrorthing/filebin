pub mod basic;

use bytes::Bytes;
use domain::models;
use domain::models::{encrypted_blobs, encrypted_vault, files, folders};
use futures::Stream;
use serde::Serialize;
use serde::de::DeserializeOwned;
use service::service;
use std::error::Error;
use std::fmt::{Debug, Display};
use std::ops::ControlFlow;
use std::str::FromStr;
use thiserror::Error;

#[derive(Debug)]
pub enum UploadPart {
    Data(Bytes),
    /// Known only after the whole file is encrypted, so it goes last
    Vault(encrypted_vault::Model),
}

#[derive(Debug, Error)]
pub enum StreamUploadFileError<E> {
    #[error("initiate upload error: {0}")]
    InitiateUpload(#[from] InitiateUploadError),
    #[error("{0}")]
    ConsumeChunk(#[from] ConsumeChunkError),
    #[error("the stream ended without a vault")]
    MissingVault,
    #[error("stream error: {0}")]
    Stream(#[source] E),
}

#[derive(Debug, Error)]
pub enum InitiateUploadError {
    #[error("the folder is not found")]
    FolderNotFound,
    #[error("no enough permissions to upload")]
    NoPermissions,
    #[error("the folder is full")]
    FolderIsFull,
}

#[derive(Debug, Error)]
pub enum ConsumeChunkError {
    #[error("the chunk is exceeds the limits")]
    Overflow,
    #[error("the file is too large")]
    FileTooLarge,
    #[error("the chunk is too large")]
    ChunkTooLarge,
    #[error("the folder is full")]
    FolderIsFull,
    #[error("the upload is not found")]
    NotFound,
    #[error("chunk is empty")]
    EmptyChunk,
    #[error("invalid final chunk")]
    InvalidFinalChunk,
}

#[service]
pub trait UploadService {
    type Error;

    type UploadId: Serialize + DeserializeOwned + FromStr<Err: std::error::Error> + Display;

    /// Uploads a file from a stream of parts of any size.
    ///
    /// The stream must end with [`UploadPart::Vault`]
    #[result(StreamUploadFileError<E>)]
    async fn stream_upload<E>(
        &self,
        public_id: folders::PublicId,
        token: String,
        file_meta: encrypted_blobs::Model,
        parts: impl Stream<Item = Result<UploadPart, E>> + Send,
    ) -> files::Model
    where
        E: Error + Send + 'static;

    /// Returns the upload id and max chunk size
    #[result(InitiateUploadError)]
    async fn initiate_upload(
        &self,
        public_id: folders::PublicId,
        token: String,
        file_meta: encrypted_blobs::Model,
    ) -> (Self::UploadId, usize);

    #[result(ConsumeChunkError)]
    async fn consume_chunk(
        &self,
        upload_id: Self::UploadId,
        data_meta: Option<models::encrypted_vault::Model>,
        bytes: Bytes,
    ) -> ControlFlow<files::Model>;
}
