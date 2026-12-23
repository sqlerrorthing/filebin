use crate::service::{
    Code, InitiateSessionError, JoinSessionError, ReceiverPublicKey, SendKeyError, SenderPublicKey,
    SessionId, ShareEvent, ShareService,
};
use bytes::Bytes;
use derive_new::new;
use domain::models;
use folders::service::FoldersService;
use futures::StreamExt;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use service::business;
use service::error::{OptionExt, ServiceError};
use std::fmt::Debug;
use std::time::Duration;
use storage::Storage;
use thiserror::Error;
use tokio::spawn;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use utils::events::{EventBus, EventStream, Subscription};
use uuid::Uuid;

const SESSION_TTL: u32 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionState {
    session_id: SessionId,
    folder_id: models::folders::PublicId,
    sender_public_key: SenderPublicKey,
    receiver_public_key: Option<ReceiverPublicKey>,
    code: Code,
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
    code_ttl: Duration,
    bus: B,
}

fn generate_code() -> Code {
    let code: u32 = rand::rng().random_range(100000..=999999);
    code.to_string().into()
}

fn session_key(session_id: SessionId) -> String {
    format!("share:session:{session_id}")
}

fn code_key(code: &Code) -> String {
    format!("share:code:{code}")
}

impl<S, FS, B> BasicShareService<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<ShareEvent> + Clone,
{
    async fn save_session(&self, state: &SessionState) -> Result<(), Error<S, FS>> {
        self.storage
            .set(session_key(state.session_id), state, SESSION_TTL)
            .await
            .map_err(Error::Storage)
    }

    async fn get_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<SessionState>, Error<S, FS>> {
        self.storage
            .get(session_key(session_id))
            .await
            .map_err(Error::Storage)
    }

    async fn set_code_mapping(
        &self,
        code: &Code,
        session_id: SessionId,
    ) -> Result<(), Error<S, FS>> {
        self.storage
            .set(code_key(code), &session_id, self.code_ttl.as_secs() as u32)
            .await
            .map_err(Error::Storage)
    }

    async fn get_session_id_by_code(&self, code: &Code) -> Result<Option<SessionId>, Error<S, FS>> {
        self.storage
            .get(code_key(code))
            .await
            .map_err(Error::Storage)
    }

    /// Returns whether the code was still valid
    async fn delete_code_mapping(&self, code: &Code) -> Result<bool, Error<S, FS>> {
        self.storage
            .delete(code_key(code))
            .await
            .map_err(Error::Storage)
    }

    fn publish_code(&self, session_id: SessionId, code: Code) {
        self.bus.publish(
            session_id,
            ShareEvent::CodeRotated {
                code,
                ttl_seconds: self.code_ttl.as_secs() as i32,
            },
        );
    }

    /// Replaces the session code, returning the new one.
    /// Returns None if the session no longer needs a code
    async fn rotate_code(
        &self,
        session_id: SessionId,
        old_code: &Code,
    ) -> Result<Option<Code>, Error<S, FS>> {
        let Some(mut session) = self.get_session(session_id).await? else {
            return Ok(None);
        };

        if session.receiver_public_key.is_some() {
            return Ok(None);
        }

        _ = self.delete_code_mapping(old_code).await;

        let code = generate_code();
        session.code = code.clone();
        self.save_session(&session).await?;
        self.set_code_mapping(&code, session_id).await?;
        self.publish_code(session_id, code.clone());

        Ok(Some(code))
    }

    fn spawn_code_rotation(&self, session_id: SessionId, mut code: Code, stop: CancellationToken) {
        let this = self.clone();
        spawn(async move {
            while stop
                .run_until_cancelled(sleep(this.code_ttl))
                .await
                .is_some()
            {
                match this.rotate_code(session_id, &code).await {
                    Ok(Some(new_code)) => code = new_code,
                    _ => break,
                }
            }
        });
    }

    fn stop_code_rotation(&self, session_id: SessionId) {
        if let Some(rotation) = self.bus.state(&session_id) {
            rotation.cancel();
        }
    }

    async fn close_session(&self, session_id: SessionId) -> Result<(), Error<S, FS>> {
        self.stop_code_rotation(session_id);

        if let Some(session) = self.get_session(session_id).await? {
            _ = self.delete_code_mapping(&session.code).await;
            self.storage
                .delete(session_key(session_id))
                .await
                .map_err(Error::Storage)?;

            self.bus.publish(session_id, ShareEvent::SessionClosed);
        }

        self.bus.close(&session_id);

        Ok(())
    }

    /// Closes the session when the stream is dropped
    fn close_on_drop(
        &self,
        session_id: SessionId,
        events: EventStream<ShareEvent>,
    ) -> EventStream<ShareEvent> {
        let guard = SessionGuard {
            service: self.clone(),
            session_id,
        };

        Box::pin(events.inspect(move |_| {
            let _guard = &guard;
        }))
    }
}

struct SessionGuard<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<ShareEvent> + Clone,
{
    service: BasicShareService<S, FS, B>,
    session_id: SessionId,
}

impl<S, FS, B> Drop for SessionGuard<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<ShareEvent> + Clone,
{
    fn drop(&mut self) {
        let service = self.service.clone();
        let session_id = self.session_id;
        spawn(async move {
            _ = service.close_session(session_id).await;
        });
    }
}

impl<S, FS, B> ShareService for BasicShareService<S, FS, B>
where
    S: Storage,
    FS: FoldersService + Clone,
    B: EventBus<ShareEvent> + Clone,
{
    type Error = Error<S, FS>;

    async fn initiate_session(
        &self,
        folder_id: models::folders::PublicId,
        public_key: SenderPublicKey,
    ) -> Result<(SessionId, EventStream<ShareEvent>), ServiceError<InitiateSessionError, Self::Error>>
    {
        let folder = self
            .folders_service
            .find_folder_by_public_id(folder_id)
            .await
            .map_err(Error::Folders)?
            .ok_or_business(InitiateSessionError::FolderNotFound)?;

        let session_id = Uuid::now_v7().into();
        let code = generate_code();

        self.save_session(&SessionState {
            session_id,
            folder_id: folder.public_id,
            sender_public_key: public_key,
            receiver_public_key: None,
            code: code.clone(),
        })
        .await?;
        self.set_code_mapping(&code, session_id).await?;

        let Subscription { events, state } = self.bus.subscribe(session_id);
        self.publish_code(session_id, code.clone());
        self.spawn_code_rotation(session_id, code, state);

        Ok((session_id, self.close_on_drop(session_id, events)))
    }

    async fn join_session(
        &self,
        code: Code,
        receiver_public_key: ReceiverPublicKey,
    ) -> Result<(SessionId, EventStream<ShareEvent>), ServiceError<JoinSessionError, Self::Error>>
    {
        let session_id = self
            .get_session_id_by_code(&code)
            .await?
            .ok_or_business(JoinSessionError::InvalidCode)?;

        let mut session = self
            .get_session(session_id)
            .await?
            .ok_or_business(JoinSessionError::SessionNotFound)?;

        // Deletion is atomic, so only one of the concurrent receivers can claim the code
        if !self.delete_code_mapping(&code).await? {
            return Err(business!(JoinSessionError::InvalidCode));
        }

        if session.code != code {
            _ = self.delete_code_mapping(&session.code).await;
        }

        self.stop_code_rotation(session_id);

        session.receiver_public_key = Some(receiver_public_key.clone());
        self.save_session(&session).await?;

        let Subscription { events, .. } = self.bus.subscribe(session_id);
        self.bus.publish(
            session_id,
            ShareEvent::ReceiverJoined {
                receiver_public_key,
            },
        );
        self.bus.publish(
            session_id,
            ShareEvent::SessionConnected {
                sender_public_key: session.sender_public_key,
            },
        );

        Ok((session_id, self.close_on_drop(session_id, events)))
    }

    async fn send_key(
        &self,
        session_id: SessionId,
        folder_key: Bytes,
    ) -> Result<(), ServiceError<SendKeyError, Self::Error>> {
        let session = self
            .get_session(session_id)
            .await?
            .ok_or_business(SendKeyError::SessionNotFound)?;

        self.bus.publish(
            session_id,
            ShareEvent::KeyReceived {
                encrypted_folder_key: folder_key,
                folder_public_id: session.folder_id,
            },
        );

        Ok(())
    }
}
