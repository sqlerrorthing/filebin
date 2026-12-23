use super::encrypted_blobs;
use crate::macros::{column_newtype, public_id};
use chrono::{DateTime, Utc};
use nutype::nutype;
use sea_orm::FromJsonQueryResult;
use serde::{Deserialize, Serialize};

column_newtype!(Id(i64));
public_id!(PublicId(8));

#[derive(FromJsonQueryResult)]
#[nutype(derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize, Deref, AsRef))]
pub struct FolderName(encrypted_blobs::Model);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Model {
    pub id: Id,
    pub public_id: PublicId,
    pub encrypted_name: FolderName,
    pub expired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct NewFolder {
    pub public_id: PublicId,
    pub encrypted_name: FolderName,
    pub expired_at: Option<DateTime<Utc>>,
}
