use bytes::Bytes;
use domain::models::files;
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use service::service;

pub mod s3;

/// State of a multipart upload. It isn't bound to the storage client,
/// so it can be saved and used by another instance
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultipartUpload {
    pub(crate) bucket: String,
    pub(crate) key: files::StoragePath,
    pub(crate) upload_id: String,
    next_part_number: i32,
    pub(crate) parts: Vec<UploadedPart>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadedPart {
    pub(crate) part_number: i32,
    pub(crate) e_tag: String,
}

impl MultipartUpload {
    pub(crate) fn new(bucket: String, key: files::StoragePath, upload_id: String) -> Self {
        Self {
            bucket,
            key,
            upload_id,
            next_part_number: 1,
            parts: Vec::new(),
        }
    }

    /// Reserves a number for the next part
    pub fn take_part_number(&mut self) -> i32 {
        let number = self.next_part_number;
        self.next_part_number += 1;
        number
    }

    pub fn add_part(&mut self, part: UploadedPart) {
        self.parts.push(part);
    }
}

#[service]
pub trait FilesStorage {
    type Error;

    type GetFileStream: Stream<Item = Result<Bytes, Self::Error>>;

    /// Starts a multipart upload. It must be either completed or aborted
    #[result]
    async fn create_multipart_upload(&self, key: files::StoragePath) -> MultipartUpload;

    #[result]
    async fn upload_part(
        &self,
        upload: &MultipartUpload,
        part_number: i32,
        part: Bytes,
    ) -> UploadedPart;

    #[result]
    async fn complete_multipart_upload(&self, upload: MultipartUpload);

    /// Aborts the multipart upload, removing all already uploaded parts
    #[result]
    async fn abort_multipart_upload(&self, upload: MultipartUpload);

    /// Bulk deletes the provided ids
    #[result]
    async fn bulk_delete(&self, ids: Vec<files::StoragePath>);

    /// Deletes only one provided file
    #[result]
    async fn delete(&self, id: files::StoragePath);

    #[result]
    async fn get_file(&self, path: files::StoragePath) -> Option<Self::GetFileStream>;
}
