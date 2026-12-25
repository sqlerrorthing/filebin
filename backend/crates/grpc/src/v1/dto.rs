use crate::schema::ResultExt;
use crate::schema::api::folder::v1::folder_update::Update;
use crate::schema::api::folder::v1::{
    Algorithm, CodeRotatedEvent, EncryptedBlobs, EncryptedKeyReceivedEvent, EncryptedVault,
    FileDeleted, FileId, FileMetadata, FileView, Folder, FolderId, FolderName, FolderNameChanged,
    FolderToken, NewFile, ReceiverJoinedEvent, SessionConnectedEvent, Version, share_event,
};
use crate::schema::api::google;
use chrono::{DateTime, Datelike, Timelike, Utc};
use domain::models;
use pbjson_types::Empty;
use share::service::ShareEvent;
use std::time::Duration;
use thiserror::Error;
use tinystr::{TinyStr8, TinyStr16};
use tonic::Status;
use updates::service::FolderUpdateKind;

impl From<models::folders::PublicId> for FolderId {
    fn from(value: models::folders::PublicId) -> Self {
        FolderId {
            value: value.into_inner().to_string(),
        }
    }
}

impl From<FolderUpdateKind> for Update {
    fn from(update: FolderUpdateKind) -> Self {
        match update {
            FolderUpdateKind::FileUploaded { file } => {
                Update::NewFile(NewFile { file: file.into() })
            }
            FolderUpdateKind::FolderRenamed { new_folder_name } => {
                Update::FolderNameChanged(FolderNameChanged {
                    name: new_folder_name.into_inner().into(),
                })
            }
            FolderUpdateKind::FolderDeleted { .. } => Update::FolderDeleted(Empty {}),
            FolderUpdateKind::FileDeleted { file } => Update::FileDeleted(FileDeleted {
                file_id: file.public_id.into(),
            }),
        }
    }
}

/// A keep-alive is a message without an event, so older clients ignore it
pub fn share_event_to_proto(event: ShareEvent) -> Option<share_event::Event> {
    use share_event::Event;

    Some(match event {
        ShareEvent::CodeRotated { code, ttl_seconds } => Event::CodeRotated(CodeRotatedEvent {
            code: code.into_inner(),
            ttl_seconds,
        }),
        ShareEvent::ReceiverJoined {
            receiver_public_key,
        } => Event::ReceiverJoined(ReceiverJoinedEvent {
            receiver_public_key: receiver_public_key.into_inner(),
        }),
        ShareEvent::SessionConnected { sender_public_key } => {
            Event::SessionConnected(SessionConnectedEvent {
                sender_public_key: sender_public_key.into_inner(),
            })
        }
        ShareEvent::KeyReceived {
            encrypted_folder_key,
            folder_public_id,
        } => Event::KeyReceived(EncryptedKeyReceivedEvent {
            encrypted_folder_key,
            folder_id: folder_public_id.into(),
        }),
        ShareEvent::SessionClosed => Event::SessionClosed(Empty {}),
        ShareEvent::KeepAlive => return None,
    })
}

impl From<models::files::PublicId> for FileId {
    fn from(value: models::files::PublicId) -> Self {
        FileId {
            value: value.into_inner().to_string(),
        }
    }
}

impl TryFrom<FolderId> for models::folders::PublicId {
    type Error = Status;

    fn try_from(value: FolderId) -> Result<Self, Self::Error> {
        Ok(models::folders::PublicId::new(
            TinyStr8::try_from_str(&value.value).ok_or_invalid_argument("invalid id")?,
        ))
    }
}

impl TryFrom<FileId> for models::files::PublicId {
    type Error = Status;

    fn try_from(value: FileId) -> Result<Self, Self::Error> {
        Ok(models::files::PublicId::new(
            TinyStr16::try_from_str(&value.value).ok_or_invalid_argument("invalid id")?,
        ))
    }
}

impl From<DateTime<Utc>> for google::r#type::DateTime {
    fn from(value: DateTime<Utc>) -> Self {
        google::r#type::DateTime {
            year: value.year(),
            month: value.month() as i32,
            day: value.day() as i32,
            hours: value.hour() as i32,
            minutes: value.minute() as i32,
            seconds: value.second() as i32,
            nanos: value.nanosecond() as i32,
            time_offset: Some(google::r#type::date_time::TimeOffset::UtcOffset(
                pbjson_types::Duration {
                    seconds: 0,
                    nanos: 0,
                },
            )),
        }
    }
}

impl From<String> for FolderToken {
    fn from(value: String) -> Self {
        FolderToken { value }
    }
}

impl From<models::encrypted_blobs::Model> for FolderName {
    fn from(value: models::encrypted_blobs::Model) -> Self {
        Self {
            value: value.into(),
        }
    }
}

impl From<models::folders::Model> for Folder {
    fn from(value: models::folders::Model) -> Self {
        Folder {
            id: value.public_id.into(),
            name: value.encrypted_name.into_inner().into(),
            created_at: value.created_at.into(),
            expired_at: value.expired_at.map(Into::into),
        }
    }
}

impl From<models::encrypted_blobs::Model> for EncryptedBlobs {
    fn from(value: models::encrypted_blobs::Model) -> Self {
        Self {
            meta: value.meta.into(),
            data: value.data,
        }
    }
}

impl TryFrom<EncryptedVault> for models::encrypted_vault::Model {
    type Error = Status;

    fn try_from(value: EncryptedVault) -> Result<Self, Self::Error> {
        Ok(Self {
            iv: value
                .iv
                .parse()
                .map_err(|_| Status::invalid_argument("invalid iv"))?,
            tag: value
                .tag
                .parse()
                .map_err(|_| Status::invalid_argument("invalid tag"))?,
            ver: models::encrypted_vault::Version::new(value.version.value as _),
            algo: value
                .algo
                .value
                .parse()
                .map_err(|_| Status::invalid_argument("unsupported algo"))?,
        })
    }
}

impl TryFrom<EncryptedBlobs> for models::encrypted_blobs::Model {
    type Error = Status;

    fn try_from(value: EncryptedBlobs) -> Result<Self, Self::Error> {
        Ok(Self {
            meta: value.meta.try_into()?,
            data: value.data,
        })
    }
}

impl From<models::encrypted_vault::Version> for Version {
    fn from(value: models::encrypted_vault::Version) -> Self {
        Self { value: *value as _ }
    }
}

impl From<models::encrypted_vault::EncryptionAlgo> for Algorithm {
    fn from(value: models::encrypted_vault::EncryptionAlgo) -> Self {
        Self {
            value: value.to_string(),
        }
    }
}

impl From<models::encrypted_vault::Model> for EncryptedVault {
    fn from(value: models::encrypted_vault::Model) -> Self {
        Self {
            iv: value.iv.to_string(),
            tag: value.tag.to_string(),
            version: value.ver.into(),
            algo: value.algo.into(),
        }
    }
}

impl From<models::files::Model> for FileView {
    fn from(value: models::files::Model) -> Self {
        FileView {
            id: value.public_id.into(),
            metadata: FileMetadata {
                value: value.meta.into(),
            },
            size: value.file_size,
        }
    }
}

#[derive(Debug, Error)]
#[error("the duration is negative")]
pub struct NegativeDurationError;

pub fn to_std_duration(
    duration: pbjson_types::Duration,
) -> Result<Duration, NegativeDurationError> {
    match (duration.seconds.try_into(), duration.nanos.try_into()) {
        (Ok(seconds), Ok(nanos)) => Ok(Duration::new(seconds, nanos)),
        _ => Err(NegativeDurationError),
    }
}
