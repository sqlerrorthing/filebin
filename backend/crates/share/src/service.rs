pub mod basic;

use bytes::Bytes;
use domain::models::folders;
use nutype::nutype;
use serde::{Deserialize, Serialize};
use service::service;
use thiserror::Error;
use utils::events::{Event, EventStream};
use uuid::Uuid;

/// What a participant of the session sees.
/// The same event can come again after the participant reconnects
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Nothing has changed. Keeps proxies from closing an idle connection
    /// and lets the client notice a dead one
    KeepAlive,
}

/// Tells the connections of the session to read its state again
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SessionSignal {
    Changed,
    Closed,
}

impl Event for SessionSignal {
    type Topic = SessionId;

    fn is_last(&self) -> bool {
        matches!(self, SessionSignal::Closed)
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
    #[error("session not found")]
    SessionNotFound,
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

#[derive(Debug, Error)]
pub enum LeaveSessionError {
    #[error("session not found")]
    SessionNotFound,
}

/// Dropping an event stream does not close the session at once: the participant
/// has some time to come back with `resume` and the same public key
#[service]
pub trait ShareService {
    type Error;

    #[result(InitiateSessionError)]
    async fn initiate_session(
        &self,
        folder_id: folders::PublicId,
        public_key: SenderPublicKey,
        resume: Option<SessionId>,
    ) -> (SessionId, EventStream<ShareEvent>);

    #[result(JoinSessionError)]
    async fn join_session(
        &self,
        code: Code,
        public_key: ReceiverPublicKey,
        resume: Option<SessionId>,
    ) -> (SessionId, EventStream<ShareEvent>);

    #[result(SendKeyError)]
    async fn send_key(&self, session_id: SessionId, folder_key: Bytes);

    /// `public_key` tells which of the participants leaves
    #[result(LeaveSessionError)]
    async fn leave_session(&self, session_id: SessionId, public_key: Bytes);
}
