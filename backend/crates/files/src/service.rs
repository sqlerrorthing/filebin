pub mod basic;

use crate::storage::{MultipartUpload, UploadedPart};
use byte_unit::Byte;
use bytes::Bytes;
use domain::models::files::UploadFileData;
use domain::models::{files, folders};
use futures_core::Stream;
use service::service;

#[service]
pub trait FilesService {
    type Error;
    type GetFileStream: Stream<Item = Result<Bytes, Self::Error>>;

    #[result]
    async fn files_count(&self, folder_id: folders::Id) -> u64;

    #[result]
    async fn files_size(&self, folder_id: folders::Id) -> Option<Byte>;

    #[result]
    async fn delete_files_from_folder(&self, folder_id: folders::Id);

    #[result]
    async fn list_folder_files(&self, folder_id: folders::Id) -> Vec<files::Model>;

    #[result]
    async fn find_file_by_public_id_in_folder_by_id(
        &self,
        folder_id: folders::Id,
        public_id: files::PublicId,
    ) -> Option<files::Model>;

    /// Starts uploading a file to the storage. The upload must be either completed or aborted
    #[result]
    async fn initiate_storage_upload(&self) -> MultipartUpload;

    #[result]
    async fn upload_file_part(
        &self,
        upload: &MultipartUpload,
        part_number: i32,
        part: Bytes,
    ) -> UploadedPart;

    #[result]
    async fn complete_multipart_upload(
        &self,
        file: UploadFileData,
        upload: MultipartUpload,
    ) -> files::Model;

    /// Aborts the initiated upload, removing already uploaded parts from the storage
    #[result]
    async fn abort_multipart_upload(&self, upload: MultipartUpload);

    #[result]
    async fn get_file_by_storage_path(
        &self,
        storage_path: files::StoragePath,
    ) -> Option<Self::GetFileStream>;

    #[result]
    async fn delete_file(&self, file_id: files::Id) -> Option<files::Model>;

    #[result]
    async fn delete_file_from_folder_by_public_id(
        &self,
        folder_id: folders::Id,
        public_id: files::PublicId,
    ) -> Option<files::Model>;
}
