use crate::crypto::{DecryptError, Decryptor, FolderKey, decrypt_blob};
use crate::service::{OpenRawFileError, RawFile, RawService};
use bytes::{Bytes, BytesMut};
use derive_new::new;
use domain::models;
use files::service::FilesService;
use folders::service::FoldersService;
use futures_core::Stream;
use futures_util::{TryStreamExt, stream};
use serde::Deserialize;
use service::error::{OptionExt, ServiceError};
use thiserror::Error;

#[derive(Debug, Clone, new)]
pub struct BasicRawService<FilesS, FoldersS> {
    files_service: FilesS,
    folders_service: FoldersS,
}

#[derive(Debug, Error)]
pub enum Error<FilesS, FoldersS>
where
    FilesS: FilesService,
    FoldersS: FoldersService,
{
    #[error("files error: {0}")]
    Files(#[source] FilesS::Error),
    #[error("folders error: {0}")]
    Folders(#[source] FoldersS::Error),
    #[error("failed to decrypt a file: {0}")]
    Decrypt(#[from] DecryptError),
}

/// Encrypted by the uploader together with the file
#[derive(Debug, Deserialize)]
struct Metadata {
    path: String,
    #[serde(default, rename = "type")]
    content_type: String,
}

/// Splits a path the same way as the site does when it builds the file tree
fn path_segments(path: &str) -> impl Iterator<Item = &str> {
    path.split('/')
        .filter(|name| !matches!(*name, "" | "." | ".."))
}

fn decrypt_metadata(key: &FolderKey, file: &models::files::Model) -> Option<Metadata> {
    let metadata = decrypt_blob(key, &file.meta).ok()?;
    serde_json::from_slice(&metadata).ok()
}

/// Decrypts the content on the way. The last part is held back until the
/// authentication tag is checked, so a damaged file is never received in full
fn decrypt_content<E: From<DecryptError>>(
    content: impl Stream<Item = Result<Bytes, E>>,
    decryptor: Decryptor,
) -> impl Stream<Item = Result<Bytes, E>> {
    let state = (Box::pin(content), Some(decryptor), None);

    stream::try_unfold(state, |(mut content, mut decryptor, mut held)| async move {
        while let Some(active) = &mut decryptor {
            match content.try_next().await? {
                Some(part) if part.is_empty() => {}
                Some(part) => {
                    let mut part = BytesMut::from(part);
                    active.decrypt(&mut part);

                    if let Some(ready) = held.replace(part.freeze()) {
                        return Ok(Some((ready, (content, decryptor, held))));
                    }
                }
                None => {
                    if let Some(finished) = decryptor.take() {
                        finished.verify()?;
                    }
                }
            }
        }

        Ok(held.take().map(|last| (last, (content, None, None))))
    })
}

impl<FilesS, FoldersS> RawService for BasicRawService<FilesS, FoldersS>
where
    FilesS: FilesService,
    FoldersS: FoldersService,
{
    type Error = Error<FilesS, FoldersS>;
    type ContentStream = impl Stream<Item = Result<Bytes, Self::Error>>;

    async fn open_raw_file(
        &self,
        folder_id: models::folders::PublicId,
        path: &str,
        key: FolderKey,
    ) -> Result<RawFile<Self::ContentStream>, ServiceError<OpenRawFileError, Self::Error>> {
        let folder = self
            .folders_service
            .find_folder_by_public_id(folder_id)
            .await
            .map_err(Error::Folders)?
            .ok_or_business(OpenRawFileError::FolderNotFound)?;

        decrypt_blob(&key, &folder.encrypted_name)
            .is_ok()
            .ok_or_business(OpenRawFileError::WrongKey)?;

        let (file, metadata) = self
            .files_service
            .list_folder_files(folder.id)
            .await
            .map_err(Error::Files)?
            .into_iter()
            .filter_map(|file| decrypt_metadata(&key, &file).map(|metadata| (file, metadata)))
            .filter(|(_, metadata)| path_segments(&metadata.path).eq(path_segments(path)))
            .max_by_key(|(file, _)| *file.id)
            .ok_or_business(OpenRawFileError::FileNotFound)?;

        let decryptor = Decryptor::new(&key, &file.data_meta).map_err(Error::Decrypt)?;
        let content = self
            .files_service
            .get_file_by_storage_path(file.storage_path)
            .await
            .map_err(Error::Files)?
            .ok_or_business(OpenRawFileError::FileNotFound)?
            .map_err(Error::Files);

        Ok(RawFile {
            declared_type: metadata.content_type,
            size: file.file_size as u64,
            content: decrypt_content(content, decryptor),
        })
    }
}
