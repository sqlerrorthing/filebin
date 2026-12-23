pub mod basic;

use bytes::Bytes;
use domain::models::folders;
use nutype::nutype;
use serde::{Deserialize, Serialize};
use service::service;
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use utils::events::{Event, EventStream};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ShareEvent {
    CodeRotated {
        code: Code,
        ttl_seconds: i32,
    },
    ReceiverJoined {
        receiver_public_key: ReceiverPublicKey,
    },
    SessionConnected {
        sender_public_key: SenderPublicKey,
    },
    KeyReceived {
        encrypted_folder_key: Bytes,
        folder_public_id: folders::PublicId,
    },
    SessionClosed,
}

impl Event for ShareEvent {
    type Topic = SessionId;

    /// Stops the rotation of the session code
    type State = CancellationToken;

    fn is_last(&self) -> bool {
        matches!(self, ShareEvent::SessionClosed)
    }
}

macro_rules! keys {
    ($($key:ident)*) => {
        $(
            #[nutype(
                derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TryFrom),
                validate(predicate = |b| b.len() == 32)
            )]
            pub struct $key(bytes::Bytes);
        )*
    };
}

keys!(SenderPublicKey ReceiverPublicKey);

#[nutype(derive(
    Debug,
    Copy,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Display,
    From,
    FromStr,
    Serialize,
    Deserialize
))]
pub struct SessionId(Uuid);

#[nutype(derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Display,
    From,
    FromStr,
    Serialize,
    Deserialize,
    AsRef
))]
pub struct Code(String);

#[derive(Debug, Error)]
pub enum InitiateSessionError {
    #[error("folder not found")]
    FolderNotFound,
}

#[derive(Debug, Error)]
pub enum JoinSessionError {
    #[error("invalid code")]
    InvalidCode,
    #[error("session not found")]
    SessionNotFound,
}

#[derive(Debug, Error)]
pub enum SendKeyError {
    #[error("session not found")]
    SessionNotFound,
}

#[service]
pub trait ShareService {
    type Error;

    #[result(InitiateSessionError)]
    async fn initiate_session(
        &self,
        folder_id: folders::PublicId,
        public_key: SenderPublicKey,
    ) -> (SessionId, EventStream<ShareEvent>);

    #[result(JoinSessionError)]
    async fn join_session(
        &self,
        code: Code,
        public_key: ReceiverPublicKey,
    ) -> (SessionId, EventStream<ShareEvent>);

    #[result(SendKeyError)]
    async fn send_key(&self, session_id: SessionId, folder_key: Bytes);
}
