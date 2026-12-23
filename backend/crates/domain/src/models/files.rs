use super::{encrypted_blobs, encrypted_vault, folders};
use crate::macros::{column_newtype, public_id};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

column_newtype!(Id(i64));
column_newtype!(StoragePath(Uuid));
public_id!(PublicId(16));

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Model {
    pub id: Id,
    pub public_id: PublicId,
    pub folder_id: folders::Id,
    pub data_meta: encrypted_vault::Model,
    pub meta: encrypted_blobs::Model,
    pub storage_path: StoragePath,
    pub file_size: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct UploadFileData {
    pub folder_id: folders::Id,
    pub data_meta: encrypted_vault::Model,
    pub meta: encrypted_blobs::Model,
    pub file_size: i64,
}

#[derive(Clone, Debug)]
pub struct NewFile {
    pub public_id: PublicId,
    pub folder_id: folders::Id,
    pub data_meta: encrypted_vault::Model,
    pub meta: encrypted_blobs::Model,
    pub storage_path: StoragePath,
    pub file_size: i64,
}
