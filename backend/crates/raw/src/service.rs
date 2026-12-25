pub mod basic;

use crate::crypto::FileKey;
use bytes::Bytes;
use domain::models::folders;
use futures_core::Stream;
use service::service;
use thiserror::Error;

#[derive(Debug)]
pub struct RawFile<S> {
    /// The MIME type reported by the uploader, so it can't be trusted. May be empty
    pub declared_type: String,
    pub size: u64,
    /// Fails before the last part if the content turns out to be damaged
    pub content: S,
}

#[derive(Debug, Error)]
pub enum OpenRawFileError {
    #[error("folder not found")]
    FolderNotFound,
    /// Paths are encrypted, so a wrong key can't be told from a missing file
    #[error("file not found or the key does not fit it")]
    FileNotFound,
}

#[service]
pub trait RawService {
    type Error;

    type ContentStream: Stream<Item = Result<Bytes, Self::Error>>;

    /// Finds a file by its decrypted path and decrypts its content.
    ///
    /// If several files have the same path, the newest one is returned
    #[result(OpenRawFileError)]
    async fn open_raw_file(
        &self,
        folder_id: folders::PublicId,
        path: &str,
        key: FileKey,
    ) -> RawFile<Self::ContentStream>;
}
