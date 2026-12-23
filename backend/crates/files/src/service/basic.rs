use crate::repository::FilesRepository;
use crate::service::FilesService;
use crate::storage::{FilesStorage, MultipartUpload, UploadedPart};
use byte_unit::Byte;
use bytes::Bytes;
use derive_new::new;
use domain::models::files::{NewFile, UploadFileData};
use domain::models::{files, folders};
use futures_core::Stream;
use futures_util::TryStreamExt;
use id_generator::service::IdGeneratorService;
use thiserror::Error;
use tracing::error;
use updates::service::{FolderUpdateKind, UpdatesService};

#[derive(Clone, Debug, new)]
pub struct BasicFilesService<FS, FR, IGS, US> {
    files_storage: FS,
    files_repository: FR,
    id_generator_service: IGS,
    updates_service: US,
}

#[derive(Debug, Error)]
pub enum Error<FS: FilesStorage, FR: FilesRepository> {
    #[error("files storage error: {0}")]
    Storage(#[source] FS::Error),
    #[error("files repository error: {0}")]
    Repository(#[source] FR::Error),
}

impl<FS, FR, IGS, US> BasicFilesService<FS, FR, IGS, US>
where
    FS: FilesStorage,
    FR: FilesRepository,
{
    /// Saves the uploaded file, removing its content from the storage on failure
    async fn save_file(&self, new_file: NewFile) -> Result<files::Model, Error<FS, FR>> {
        let storage_path = new_file.storage_path;

        match self.files_repository.new_file(new_file).await {
            Ok(file) => Ok(file),
            Err(err) => {
                if let Err(e) = self.files_storage.delete(storage_path).await {
                    error!(error = %e, "failed to delete unsaved file from storage!")
                }

                Err(Error::Repository(err))
            }
        }
    }
}

impl<FS, FR, IGS, US> FilesService for BasicFilesService<FS, FR, IGS, US>
where
    FS: FilesStorage,
    FR: FilesRepository,
    IGS: IdGeneratorService,
    US: UpdatesService,
{
    type Error = Error<FS, FR>;
    type GetFileStream = impl Stream<Item = Result<Bytes, Self::Error>>;

    async fn files_count(&self, folder_id: folders::Id) -> Result<u64, Self::Error> {
        self.files_repository
            .files_count(folder_id)
            .await
            .map_err(Error::Repository)
    }

    async fn files_size(&self, folder_id: folders::Id) -> Result<Option<Byte>, Self::Error> {
        self.files_repository
            .files_size(folder_id)
            .await
            .map_err(Error::Repository)
    }

    async fn delete_files_from_folder(&self, folder_id: folders::Id) -> Result<(), Self::Error> {
        let files = self
            .files_repository
            .delete_files_from_folder(folder_id)
            .await
            .map_err(Error::Repository)?;

        if files.is_empty() {
            return Ok(());
        }

        // The files are already gone from the repository, so a storage error
        // must not prevent the folder itself from being deleted
        if let Err(e) = self
            .files_storage
            .bulk_delete(files.into_iter().map(|f| f.storage_path).collect())
            .await
        {
            error!(error = %e, %folder_id, "failed to delete folder files from storage!")
        }

        Ok(())
    }

    async fn list_folder_files(
        &self,
        folder_id: folders::Id,
    ) -> Result<Vec<files::Model>, Self::Error> {
        self.files_repository
            .list_folder_files(folder_id)
            .await
            .map_err(Error::Repository)
    }

    async fn find_file_by_public_id_in_folder_by_id(
        &self,
        folder_id: folders::Id,
        public_id: files::PublicId,
    ) -> Result<Option<files::Model>, Self::Error> {
        Ok(self
            .files_repository
            .find_file_by_public_id(public_id)
            .await
            .map_err(Error::Repository)?
            .filter(|f| f.folder_id == folder_id))
    }

    async fn initiate_storage_upload(&self) -> Result<MultipartUpload, Self::Error> {
        self.files_storage
            .create_multipart_upload(self.id_generator_service.next_file_storage_path())
            .await
            .map_err(Error::Storage)
    }

    async fn upload_file_part(
        &self,
        upload: &MultipartUpload,
        part_number: i32,
        part: Bytes,
    ) -> Result<UploadedPart, Self::Error> {
        self.files_storage
            .upload_part(upload, part_number, part)
            .await
            .map_err(Error::Storage)
    }

    async fn complete_multipart_upload(
        &self,
        file: UploadFileData,
        upload: MultipartUpload,
    ) -> Result<files::Model, Self::Error> {
        let storage_path = upload.key;

        self.files_storage
            .complete_multipart_upload(upload)
            .await
            .map_err(Error::Storage)?;

        self.save_file(NewFile {
            public_id: self.id_generator_service.next_public_file_id(),
            folder_id: file.folder_id,
            data_meta: file.data_meta,
            meta: file.meta,
            storage_path,
            file_size: file.file_size,
        })
        .await
    }

    async fn abort_multipart_upload(&self, upload: MultipartUpload) -> Result<(), Self::Error> {
        self.files_storage
            .abort_multipart_upload(upload)
            .await
            .map_err(Error::Storage)
    }

    async fn get_file_by_storage_path(
        &self,
        storage_path: files::StoragePath,
    ) -> Result<Option<Self::GetFileStream>, Self::Error> {
        Ok(self
            .files_storage
            .get_file(storage_path)
            .await
            .map_err(Error::Storage)?
            .map(|stream| stream.map_err(Error::Storage)))
    }

    async fn delete_file(&self, file_id: files::Id) -> Result<Option<files::Model>, Self::Error> {
        let deleted = self
            .files_repository
            .delete_file(file_id)
            .await
            .map_err(Error::Repository)?;

        if let Some(deleted) = &deleted {
            if let Err(e) = self.files_storage.delete(deleted.storage_path).await {
                error!(error = %e, "failed to delete file from storage!")
            }

            self.updates_service.fire(
                deleted.folder_id,
                FolderUpdateKind::FileDeleted {
                    file: deleted.clone(),
                },
            );
        }

        Ok(deleted)
    }

    async fn delete_file_from_folder_by_public_id(
        &self,
        folder_id: folders::Id,
        public_id: files::PublicId,
    ) -> Result<Option<files::Model>, Self::Error> {
        match self
            .find_file_by_public_id_in_folder_by_id(folder_id, public_id)
            .await?
        {
            Some(file) => self.delete_file(file.id).await,
            None => Ok(None),
        }
    }
}
