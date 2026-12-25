use crate::service::{
    Code, InitiateSessionError, JoinSessionError, LeaveSessionError, ReceiverPublicKey,
    SendKeyError, SenderPublicKey, SessionId, SessionSignal, ShareEvent, ShareService,
};
use bytes::Bytes;
use derive_new::new;
use domain::models;
use folders::service::FoldersService;
use futures::StreamExt;
use rand::RngExt;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use service::business;
use service::error::{OptionExt, ServiceError};
use std::fmt::{self, Debug, Display};
use std::time::Duration;
use storage::Storage;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio::{select, spawn};
use tokio_stream::wrappers::ReceiverStream;
use tracing::error;
use utils::events::{EventBus, EventStream};
use uuid::Uuid;

const SESSION_TTL: u32 = 3600;

/// Digits and the capital letters that look the same in Latin and Cyrillic, so a code
/// can be typed in any keyboard layout. There are no letters that are easy to confuse
/// with digits: O and 0, I or L and 1, B and 8
const CODE_ALPHABET: &[u8; 20] = b"0123456789ACEHKMPTXY";

/// There are 20^5 = 3.2 million codes. A stranger who tries 100 codes per second
/// takes over a session that waits for 2 minutes with a probability of 0.4%
const CODE_LENGTH: usize = 5;

/// How long the session waits for a participant that has lost the connection
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How often connections check the session, even if the bus has delivered nothing
const SYNC_INTERVAL: Duration = Duration::from_secs(5);

/// The part of the session that never changes. The rest has its own keys, so
/// that concurrent writes do not overwrite each other.
///
/// The code does not change either: a new one is as easy to guess as the old one,
/// and it only gets in the way of the receiver who is typing
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    folder_id: models::folders::PublicId,
    sender_public_key: SenderPublicKey,
    code: Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Sender,
    Receiver,
}

impl Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Role::Sender => "sender",
            Role::Receiver => "receiver",
        })
    }
}

#[derive(Debug, Error)]
pub enum Error<S, FS>
where
    S: Storage,
    FS: FoldersService,
{
    #[error("storage error: {0}")]
    Storage(#[source] S::Error),
    #[error("folders service error: {0}")]
    Folders(#[source] FS::Error),
}

#[derive(Debug, Clone, new)]
pub struct BasicShareService<S, FS, B> {
    storage: S,
    folders_service: FS,
    bus: B,
}

fn generate_code() -> Code {
    let mut rng = rand::rng();
    (0..CODE_LENGTH)
        .map(|_| CODE_ALPHABET[rng.random_range(0..CODE_ALPHABET.len())] as char)
        .collect::<String>()
        .into()
}

fn session_key(session_id: SessionId) -> String {
    format!("share:session:{session_id}")
}

fn receiver_key(session_id: SessionId) -> String {
    format!("share:receiver:{session_id}")
}

fn folder_key_key(session_id: SessionId) -> String {
    format!("share:folder-key:{session_id}")
}

/// The latest connection of the participant
fn connection_key(session_id: SessionId, role: Role) -> String {
    format!("share:connection:{session_id}:{role}")
}

fn code_key(code: &Code) -> String {
    format!("share:code:{code}")
}

impl<S, FS, B> BasicShareService<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<SessionSignal> + Clone,
{
    async fn load<V: DeserializeOwned>(&self, key: String) -> Result<Option<V>, Error<S, FS>> {
        self.storage.get(key).await.map_err(Error::Storage)
    }

    async fn save<V: Serialize + Sync>(&self, key: String, value: &V) -> Result<(), Error<S, FS>> {
        self.storage
            .set(key, value, SESSION_TTL)
            .await
            .map_err(Error::Storage)
    }

    async fn get_session(&self, session_id: SessionId) -> Result<Option<Session>, Error<S, FS>> {
        self.load(session_key(session_id)).await
    }

    async fn get_receiver(
        &self,
        session_id: SessionId,
    ) -> Result<Option<ReceiverPublicKey>, Error<S, FS>> {
        self.load(receiver_key(session_id)).await
    }

    /// Reserves a code that no other session uses
    async fn reserve_code(&self, session_id: SessionId) -> Result<Code, Error<S, FS>> {
        loop {
            let code = generate_code();
            if self
                .storage
                .set_if_absent(code_key(&code), &session_id, SESSION_TTL)
                .await
                .map_err(Error::Storage)?
            {
                return Ok(code);
            }
        }
    }

    /// Keeps the session open while its sender is waiting for a receiver
    async fn prolong(&self, session_id: SessionId, code: &Code) -> Result<(), Error<S, FS>> {
        for key in [session_key(session_id), code_key(code)] {
            self.storage
                .set_ex(key, Some(SESSION_TTL))
                .await
                .map_err(Error::Storage)?;
        }
        Ok(())
    }

    /// Everything that the participant should know about the session by now
    async fn session_events(
        &self,
        session_id: SessionId,
        role: Role,
    ) -> Result<Vec<ShareEvent>, Error<S, FS>> {
        let Some(session) = self.get_session(session_id).await? else {
            return Ok(vec![ShareEvent::SessionClosed]);
        };

        let mut events = Vec::new();
        match role {
            Role::Sender => {
                if let Some(receiver_public_key) = self.get_receiver(session_id).await? {
                    events.push(ShareEvent::ReceiverJoined {
                        receiver_public_key,
                    });
                } else {
                    self.prolong(session_id, &session.code).await?;
                    events.push(ShareEvent::CodeIssued { code: session.code });
                }
            }
            Role::Receiver => {
                events.push(ShareEvent::SessionConnected {
                    sender_public_key: session.sender_public_key,
                });
                if let Some(encrypted_folder_key) = self.load(folder_key_key(session_id)).await? {
                    events.push(ShareEvent::KeyReceived {
                        encrypted_folder_key,
                        folder_public_id: session.folder_id,
                    });
                }
            }
        }

        Ok(events)
    }

    /// Opens the event stream of the participant, replacing the previous one
    async fn connect(
        &self,
        session_id: SessionId,
        role: Role,
    ) -> Result<EventStream<ShareEvent>, Error<S, FS>> {
        let connection_id = Uuid::now_v7();
        self.save(connection_key(session_id, role), &connection_id)
            .await?;

        let signals = self.bus.subscribe(session_id);
        let (events_tx, events_rx) = mpsc::channel(8);

        let this = self.clone();
        spawn(async move {
            if this
                .send_events(session_id, role, signals, events_tx)
                .await
                .is_err()
            {
                this.close_abandoned(session_id, role, connection_id).await;
            }
        });

        Ok(Box::pin(ReceiverStream::new(events_rx)))
    }

    /// Returns an error if the participant has disconnected before the session was closed
    async fn send_events(
        &self,
        session_id: SessionId,
        role: Role,
        mut signals: EventStream<SessionSignal>,
        events_tx: mpsc::Sender<ShareEvent>,
    ) -> Result<(), mpsc::error::SendError<ShareEvent>> {
        let mut sent = Vec::new();
        let mut ticks = interval(SYNC_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            select! {
                _ = ticks.tick() => {}
                Some(_) = signals.next() => {}
                _ = events_tx.closed() => {}
            }

            let events = match self.session_events(session_id, role).await {
                Ok(events) => events,
                Err(e) => {
                    error!(error = %e, "failed to read a share session");
                    sent.clone()
                }
            };

            let mut is_idle = true;
            for event in events.iter().filter(|event| !sent.contains(event)) {
                is_idle = false;
                events_tx.send(event.clone()).await?;
            }

            if events.contains(&ShareEvent::SessionClosed) {
                return Ok(());
            }
            if is_idle {
                events_tx.send(ShareEvent::KeepAlive).await?;
            }

            sent = events;
        }
    }

    /// Closes the session if the participant does not come back in time
    async fn close_abandoned(&self, session_id: SessionId, role: Role, connection_id: Uuid) {
        sleep(RECONNECT_TIMEOUT).await;

        let result = async {
            let latest: Option<Uuid> = self.load(connection_key(session_id, role)).await?;
            if latest.is_none_or(|latest| latest == connection_id) {
                self.leave(session_id, role).await?;
            }
            Ok::<_, Error<S, FS>>(())
        };

        if let Err(e) = result.await {
            error!(error = %e, "failed to close an abandoned share session");
        }
    }

    async fn leave(&self, session_id: SessionId, role: Role) -> Result<(), Error<S, FS>> {
        // The sender has done its part, the receiver can still pick the key up
        if role == Role::Sender
            && self
                .load::<Bytes>(folder_key_key(session_id))
                .await?
                .is_some()
        {
            return Ok(());
        }

        let Some(session) = self.get_session(session_id).await? else {
            return Ok(());
        };

        self.storage
            .bulk_delete([
                session_key(session_id),
                code_key(&session.code),
                receiver_key(session_id),
                folder_key_key(session_id),
            ])
            .await
            .map_err(Error::Storage)?;
        self.bus.publish(session_id, SessionSignal::Closed);

        Ok(())
    }
}

impl<S, FS, B> ShareService for BasicShareService<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<SessionSignal> + Clone,
{
    type Error = Error<S, FS>;

    async fn initiate_session(
        &self,
        folder_id: models::folders::PublicId,
        public_key: SenderPublicKey,
        resume: Option<SessionId>,
    ) -> Result<(SessionId, EventStream<ShareEvent>), ServiceError<InitiateSessionError, Self::Error>>
    {
        let session_id = if let Some(session_id) = resume {
            self.get_session(session_id)
                .await?
                .filter(|session| session.sender_public_key == public_key)
                .ok_or_business(InitiateSessionError::SessionNotFound)?;
            session_id
        } else {
            let folder = self
                .folders_service
                .find_folder_by_public_id(folder_id)
                .await
                .map_err(Error::Folders)?
                .ok_or_business(InitiateSessionError::FolderNotFound)?;

            let session_id = Uuid::now_v7().into();
            let code = self.reserve_code(session_id).await?;
            self.save(
                session_key(session_id),
                &Session {
                    folder_id: folder.public_id,
                    sender_public_key: public_key,
                    code,
                },
            )
            .await?;
            session_id
        };

        Ok((session_id, self.connect(session_id, Role::Sender).await?))
    }

    async fn join_session(
        &self,
        code: Code,
        public_key: ReceiverPublicKey,
        resume: Option<SessionId>,
    ) -> Result<(SessionId, EventStream<ShareEvent>), ServiceError<JoinSessionError, Self::Error>>
    {
        if let Some(session_id) = resume {
            self.get_receiver(session_id)
                .await?
                .filter(|receiver| *receiver == public_key)
                .ok_or_business(JoinSessionError::SessionNotFound)?;

            return Ok((session_id, self.connect(session_id, Role::Receiver).await?));
        }

        let session_id = self
            .load(code_key(&code))
            .await?
            .ok_or_business(JoinSessionError::InvalidCode)?;

        self.get_session(session_id)
            .await?
            .ok_or_business(JoinSessionError::InvalidCode)?;

        let is_first = self
            .storage
            .set_if_absent(receiver_key(session_id), &public_key, SESSION_TTL)
            .await
            .map_err(Error::Storage)?;

        // The same receiver repeats the request if it has not got the response
        if !is_first && self.get_receiver(session_id).await? != Some(public_key) {
            return Err(business!(JoinSessionError::InvalidCode));
        }

        let events = self.connect(session_id, Role::Receiver).await?;
        self.bus.publish(session_id, SessionSignal::Changed);

        Ok((session_id, events))
    }

    async fn send_key(
        &self,
        session_id: SessionId,
        folder_key: Bytes,
    ) -> Result<(), ServiceError<SendKeyError, Self::Error>> {
        self.get_session(session_id)
            .await?
            .ok_or_business(SendKeyError::SessionNotFound)?;

        self.save(folder_key_key(session_id), &folder_key).await?;
        self.bus.publish(session_id, SessionSignal::Changed);

        Ok(())
    }

    async fn leave_session(
        &self,
        session_id: SessionId,
        public_key: Bytes,
    ) -> Result<(), ServiceError<LeaveSessionError, Self::Error>> {
        let session = self
            .get_session(session_id)
            .await?
            .ok_or_business(LeaveSessionError::SessionNotFound)?;

        let role = if session.sender_public_key.into_inner() == public_key {
            Role::Sender
        } else if self
            .get_receiver(session_id)
            .await?
            .is_some_and(|receiver| receiver.into_inner() == public_key)
        {
            Role::Receiver
        } else {
            return Err(business!(LeaveSessionError::SessionNotFound));
        };

        self.leave(session_id, role).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
