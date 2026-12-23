pub mod basic;

use crate::storage::{
    HasRawMultipartUploadHandle, IntoRawMultipartUploadHandle, MultipartUploadHandle,
};
use byte_unit::Byte;
use bytes::Bytes;
use domain::models::files::UploadFileData;
use domain::models::{encrypted_blobs, encrypted_vault, files, folders};
use futures_core::Stream;
use service::service;
use std::fmt::Debug;

#[service]
pub trait FilesService {
    type Error;
    type GetFileStream: Stream<Item = Result<Bytes, Self::Error>> + Debug;
    type MultipartUploadHandle: MultipartUploadHandle;

    fn min_upload_chunk_size(&self) -> i64;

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

    /// Uploads the file to folder.
    /// To cancel the upload, just drop the future or send [`Err`] through the chunks stream
    #[result(E)]
    async fn upload_file<E>(
        &self,
        folder_id: folders::Id,
        data_meta: encrypted_vault::Model,
        file_meta: encrypted_blobs::Model,
        chunks: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    ) -> files::Model
    where
        E: Send + 'static;

    #[result]
    async fn initiate_storage_upload(&self) -> Self::MultipartUploadHandle;

    #[result]
    async fn upload_file_chunk<H>(&self, chunk: Bytes, handle: H)
    where
        H: IntoRawMultipartUploadHandle<
            Raw = <Self::MultipartUploadHandle as HasRawMultipartUploadHandle>::Raw,
        >;

    #[result]
    async fn complete_multipart_upload<H>(
        &self,
        upload_file: UploadFileData,
        handle: H,
    ) -> files::Model
    where
        H: IntoRawMultipartUploadHandle<
            Raw = <Self::MultipartUploadHandle as HasRawMultipartUploadHandle>::Raw,
        >;

    /// Aborts the initiated upload, removing already uploaded chunks from the storage
    #[result]
    async fn abort_multipart_upload<H>(&self, handle: H)
    where
        H: IntoRawMultipartUploadHandle<
            Raw = <Self::MultipartUploadHandle as HasRawMultipartUploadHandle>::Raw,
        >;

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
