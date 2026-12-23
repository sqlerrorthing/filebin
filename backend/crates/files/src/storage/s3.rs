use crate::storage::{FilesStorage, MultipartUpload, UploadedPart};
use aws_sdk_s3::Client;
use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::operation::abort_multipart_upload::AbortMultipartUploadError;
use aws_sdk_s3::operation::complete_multipart_upload::CompleteMultipartUploadError;
use aws_sdk_s3::operation::create_multipart_upload::CreateMultipartUploadError;
use aws_sdk_s3::operation::delete_object::DeleteObjectError;
use aws_sdk_s3::operation::delete_objects::DeleteObjectsError;
use aws_sdk_s3::operation::get_object::GetObjectError;
use aws_sdk_s3::operation::upload_part::UploadPartError;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart, Delete, ObjectIdentifier};
use aws_smithy_types::byte_stream;
use aws_smithy_types::error::operation::BuildError;
use bytes::Bytes;
use derive_new::new;
use domain::models::files;
use futures_core::Stream;
use futures_util::{TryStreamExt, stream};
use thiserror::Error;

const AWS_BULK_DELETE_CHUNKS: usize = 150;

#[derive(Debug, Clone, new)]
pub struct S3FilesStorage {
    client: Client,
    bucket: String,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("create multipart upload error: {0:?}")]
    CreateMultipartUpload(#[from] SdkError<CreateMultipartUploadError>),

    #[error("upload multipart part error: {0}")]
    UploadPart(#[from] SdkError<UploadPartError>),

    #[error("complete multipart upload error: {0:?}")]
    CompleteMultipartUpload(#[from] SdkError<CompleteMultipartUploadError>),

    #[error("abort multipart upload error: {0:?}")]
    AbortMultipartUpload(#[from] SdkError<AbortMultipartUploadError>),

    #[error("missing `upload_id` after create multipart upload")]
    MissingUploadId,

    #[error("build error: {0}")]
    Build(#[from] BuildError),

    #[error("delete objects error: {0}")]
    DeleteObjects(#[from] SdkError<DeleteObjectsError>),

    #[error("delete object error: {0}")]
    DeleteObject(#[from] SdkError<DeleteObjectError>),

    #[error("get object error: {0}")]
    GetObject(#[from] SdkError<GetObjectError>),

    #[error("stream error: {0}")]
    Stream(#[from] byte_stream::error::Error),
}

fn object_key(path: files::StoragePath) -> String {
    format!("files/{path}")
}

impl FilesStorage for S3FilesStorage {
    type Error = Error;
    type GetFileStream = impl Stream<Item = Result<Bytes, Self::Error>>;

    async fn create_multipart_upload(
        &self,
        key: files::StoragePath,
    ) -> Result<MultipartUpload, Self::Error> {
        let res = self
            .client
            .create_multipart_upload()
            .bucket(&self.bucket)
            .key(object_key(key))
            .send()
            .await?;

        let upload_id = res.upload_id.ok_or(Error::MissingUploadId)?;

        Ok(MultipartUpload::new(self.bucket.clone(), key, upload_id))
    }

    async fn upload_part(
        &self,
        upload: &MultipartUpload,
        part_number: i32,
        part: Bytes,
    ) -> Result<UploadedPart, Self::Error> {
        let res = self
            .client
            .upload_part()
            .bucket(&upload.bucket)
            .key(object_key(upload.key))
            .upload_id(&upload.upload_id)
            .part_number(part_number)
            .body(part.into())
            .send()
            .await?;

        Ok(UploadedPart {
            part_number,
            e_tag: res.e_tag.unwrap_or_default(),
        })
    }

    async fn complete_multipart_upload(
        &self,
        mut upload: MultipartUpload,
    ) -> Result<(), Self::Error> {
        upload.parts.sort_by_key(|p| p.part_number);
        let parts = upload
            .parts
            .into_iter()
            .map(|part| {
                CompletedPart::builder()
                    .part_number(part.part_number)
                    .e_tag(part.e_tag)
                    .build()
            })
            .collect();

        self.client
            .complete_multipart_upload()
            .bucket(upload.bucket)
            .key(object_key(upload.key))
            .upload_id(upload.upload_id)
            .multipart_upload(
                CompletedMultipartUpload::builder()
                    .set_parts(Some(parts))
                    .build(),
            )
            .send()
            .await?;

        Ok(())
    }

    async fn abort_multipart_upload(&self, upload: MultipartUpload) -> Result<(), Self::Error> {
        self.client
            .abort_multipart_upload()
            .bucket(upload.bucket)
            .key(object_key(upload.key))
            .upload_id(upload.upload_id)
            .send()
            .await?;

        Ok(())
    }

    async fn bulk_delete(&self, ids: Vec<files::StoragePath>) -> Result<(), Self::Error> {
        for chunk in ids.chunks(AWS_BULK_DELETE_CHUNKS) {
            let object_ids = chunk
                .iter()
                .map(|key| ObjectIdentifier::builder().key(object_key(*key)).build())
                .collect::<Result<Vec<_>, _>>()?;

            self.client
                .delete_objects()
                .bucket(&self.bucket)
                .delete(Delete::builder().set_objects(Some(object_ids)).build()?)
                .send()
                .await?;
        }

        Ok(())
    }

    async fn delete(&self, id: files::StoragePath) -> Result<(), Self::Error> {
        self.client
            .delete_object()
            .key(object_key(id))
            .bucket(&self.bucket)
            .send()
            .await?;

        Ok(())
    }

    async fn get_file(
        &self,
        path: files::StoragePath,
    ) -> Result<Option<Self::GetFileStream>, Self::Error> {
        let object = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(object_key(path))
            .send()
            .await;

        let object = match object {
            Err(SdkError::ServiceError(e)) if e.err().is_no_such_key() => {
                return Ok(None);
            }
            x => x?,
        };

        let mut stream = Box::pin(object.body);

        Ok(Some(
            stream::poll_fn(move |cx| stream.as_mut().poll_next(cx)).map_err(Into::into),
        ))
    }
}
