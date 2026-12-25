use super::*;
use domain::models::encrypted_blobs;
use domain::models::encrypted_vault::{self, EncryptionAlgo, Version};
use domain::models::folders::{FolderName, Id, Model, PublicId};
use folders::service::{CreateFolderError, RenameFolderError};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use storage::SetTtl;
use tokio::time::{Instant, timeout};
use utils::events::local::LocalEventBus;

type Entry = (Vec<u8>, Option<Instant>);

#[derive(Debug, Clone, Default)]
struct MemoryStorage(Arc<Mutex<HashMap<String, Entry>>>);

fn expires_in(seconds: u32) -> Option<Instant> {
    Some(Instant::now() + Duration::from_secs(seconds as u64))
}

impl MemoryStorage {
    fn alive(&self) -> parking_lot::MutexGuard<'_, HashMap<String, Entry>> {
        let mut map = self.0.lock();
        map.retain(|_, (_, expires)| expires.is_none_or(|at| at > Instant::now()));
        map
    }
}

impl Storage for MemoryStorage {
    type Error = Infallible;

    async fn set<K, V>(
        &self,
        key: K,
        value: &V,
        ttl: impl Into<SetTtl> + Send,
    ) -> Result<(), Infallible>
    where
        K: Into<String> + Send,
        V: Serialize + Sync,
    {
        let key = key.into();
        let mut map = self.alive();
        let expires = match ttl.into() {
            SetTtl::Keep => map.get(&key).and_then(|(_, expires)| *expires),
            SetTtl::Set(ttl) => ttl.and_then(expires_in),
        };
        map.insert(key, (postcard::to_allocvec(value).unwrap(), expires));
        Ok(())
    }

    async fn set_if_absent<K, V>(&self, key: K, value: &V, ttl: u32) -> Result<bool, Infallible>
    where
        K: Into<String> + Send,
        V: Serialize + Sync,
    {
        let key = key.into();
        let mut map = self.alive();
        if map.contains_key(&key) {
            return Ok(false);
        }
        map.insert(
            key,
            (postcard::to_allocvec(value).unwrap(), expires_in(ttl)),
        );
        Ok(true)
    }

    async fn set_ex<K>(&self, key: K, ttl: Option<u32>) -> Result<bool, Infallible>
    where
        K: Into<String> + Send,
    {
        Ok(self
            .alive()
            .get_mut(&key.into())
            .map(|(_, expires)| *expires = ttl.and_then(expires_in))
            .is_some())
    }

    async fn get<K, V>(&self, key: K) -> Result<Option<V>, Infallible>
    where
        K: Into<String> + Send,
        V: DeserializeOwned,
    {
        Ok(self
            .alive()
            .get(&key.into())
            .map(|(value, _)| postcard::from_bytes(value).unwrap()))
    }

    async fn delete<K>(&self, key: K) -> Result<bool, Infallible>
    where
        K: Into<String> + Send,
    {
        Ok(self.alive().remove(&key.into()).is_some())
    }

    async fn bulk_delete<I>(&self, keys: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item: Into<String> + Send, IntoIter: Send> + Send,
    {
        let mut map = self.alive();
        for key in keys {
            map.remove(&key.into());
        }
        Ok(())
    }
}

/// Every folder exists
#[derive(Debug, Clone)]
struct AnyFolder;

impl FoldersService for AnyFolder {
    type Error = Infallible;

    async fn find_folder_by_public_id(
        &self,
        public_id: PublicId,
    ) -> Result<Option<Model>, Infallible> {
        Ok(Some(folder(public_id)))
    }

    async fn delete_folder(&self, _: Id) -> Result<bool, Infallible> {
        unimplemented!()
    }

    async fn delete_expired_folders(&self) -> Result<u64, Infallible> {
        unimplemented!()
    }

    async fn rename_folder(
        &self,
        _: Id,
        _: FolderName,
    ) -> Result<Option<Model>, ServiceError<RenameFolderError, Infallible>> {
        unimplemented!()
    }

    async fn create_folder(
        &self,
        _: FolderName,
        _: Option<Duration>,
    ) -> Result<Model, ServiceError<CreateFolderError, Infallible>> {
        unimplemented!()
    }
}

fn folder(public_id: PublicId) -> Model {
    Model {
        id: Id::new(1),
        public_id,
        encrypted_name: FolderName::new(encrypted_blobs::Model {
            meta: encrypted_vault::Model {
                iv: "AAAAAAAAAAAAAAAA".parse().unwrap(),
                tag: "AAAAAAAAAAAAAAAAAAAAAA==".parse().unwrap(),
                ver: Version::new(1),
                algo: EncryptionAlgo::Aes256Gcm,
            },
            data: Bytes::new(),
        }),
        expired_at: None,
        created_at: Default::default(),
    }
}

/// Loses every signal, like a broken connection to RabbitMQ
#[derive(Debug, Clone)]
struct DeafBus;

impl EventBus<SessionSignal> for DeafBus {
    fn subscribe(&self, _: SessionId) -> EventStream<SessionSignal> {
        Box::pin(futures::stream::pending())
    }

    fn publish(&self, _: SessionId, _: SessionSignal) {}

    fn close(&self, _: &SessionId) {}
}

type Service<B = LocalEventBus<SessionSignal>> = BasicShareService<MemoryStorage, AnyFolder, B>;

fn service() -> Service {
    BasicShareService::new(
        MemoryStorage::default(),
        AnyFolder,
        LocalEventBus::default(),
    )
}

fn folder_id() -> PublicId {
    PublicId::new("aaaaaaaa".parse().unwrap())
}

fn sender() -> SenderPublicKey {
    SenderPublicKey::try_from(Bytes::from_static(&[1; 32])).unwrap()
}

fn receiver(id: u8) -> ReceiverPublicKey {
    ReceiverPublicKey::try_from(Bytes::from(vec![id; 32])).unwrap()
}

fn joined(id: u8) -> ShareEvent {
    ShareEvent::ReceiverJoined {
        receiver_public_key: receiver(id),
    }
}

fn connected() -> ShareEvent {
    ShareEvent::SessionConnected {
        sender_public_key: sender(),
    }
}

fn key_received() -> ShareEvent {
    ShareEvent::KeyReceived {
        encrypted_folder_key: Bytes::from_static(b"key"),
        folder_public_id: folder_id(),
    }
}

/// The next event that changes something
async fn next(events: &mut EventStream<ShareEvent>) -> ShareEvent {
    timeout(Duration::from_secs(3600), async {
        loop {
            match events.next().await.expect("the stream should not end") {
                ShareEvent::KeepAlive => {}
                event => return event,
            }
        }
    })
    .await
    .expect("an event should come")
}

async fn next_code(events: &mut EventStream<ShareEvent>) -> Code {
    match next(events).await {
        ShareEvent::CodeIssued { code } => code,
        event => panic!("expected a code, got {event:?}"),
    }
}

async fn share<B: EventBus<SessionSignal> + Clone>(
    service: &Service<B>,
) -> (SessionId, EventStream<ShareEvent>, Code) {
    let (id, mut events) = service
        .initiate_session(folder_id(), sender(), None)
        .await
        .unwrap();
    let code = next_code(&mut events).await;
    (id, events, code)
}

async fn transfers_folder(service: Service<impl EventBus<SessionSignal> + Clone>) {
    let (id, mut sender_events, code) = share(&service).await;
    let (receiver_id, mut receiver_events) =
        service.join_session(code, receiver(2), None).await.unwrap();

    assert_eq!(receiver_id, id);
    assert_eq!(next(&mut receiver_events).await, connected());
    assert_eq!(next(&mut sender_events).await, joined(2));

    service
        .send_key(id, Bytes::from_static(b"key"))
        .await
        .unwrap();
    assert_eq!(next(&mut receiver_events).await, key_received());
}

#[tokio::test(start_paused = true)]
async fn folder_is_transferred() {
    transfers_folder(service()).await;
}

#[tokio::test(start_paused = true)]
async fn folder_is_transferred_without_signals() {
    transfers_folder(BasicShareService::new(
        MemoryStorage::default(),
        AnyFolder,
        DeafBus,
    ))
    .await;
}

#[test]
fn codes_use_the_whole_alphabet() {
    let mut used = std::collections::BTreeSet::new();
    for _ in 0..1000 {
        let code = generate_code().into_inner();
        assert_eq!(code.len(), CODE_LENGTH);
        used.extend(code.into_bytes());
    }
    assert!(used.iter().eq(CODE_ALPHABET));
}

#[tokio::test(start_paused = true)]
async fn code_works_while_the_sender_waits() {
    let service = service();
    let (id, events, code) = share(&service).await;
    let waiting = spawn(events.for_each(|_| async {}));

    sleep(Duration::from_secs(SESSION_TTL as u64 * 3)).await;
    let (joined_id, _events) = service.join_session(code, receiver(2), None).await.unwrap();
    assert_eq!(joined_id, id);
    waiting.abort();
}

#[tokio::test(start_paused = true)]
async fn code_is_released_when_the_sender_leaves() {
    let service = service();
    let (id, _events, code) = share(&service).await;
    service
        .leave_session(id, sender().into_inner())
        .await
        .unwrap();
    assert!(service.join_session(code, receiver(2), None).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn only_one_receiver_joins() {
    let service = service();
    let (_, _sender_events, code) = share(&service).await;

    let (_, _events) = service
        .join_session(code.clone(), receiver(2), None)
        .await
        .unwrap();
    let result = service.join_session(code.clone(), receiver(3), None).await;
    assert!(matches!(
        result.err(),
        Some(ServiceError::Business(JoinSessionError::InvalidCode))
    ));

    // The response was lost and the same receiver tries again
    assert!(service.join_session(code, receiver(2), None).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn participants_return_after_lost_connection() {
    let service = service();
    let (id, events, code) = share(&service).await;
    drop(events);
    sleep(RECONNECT_TIMEOUT / 2).await;

    // The receiver joins while the sender is away
    let (_, events) = service
        .join_session(code, receiver(2), None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    drop(events);

    let (_, mut sender_events) = service
        .initiate_session(folder_id(), sender(), Some(id))
        .await
        .unwrap();
    assert_eq!(next(&mut sender_events).await, joined(2));

    // The key arrives while the receiver is away, and the sender leaves after that
    service
        .send_key(id, Bytes::from_static(b"key"))
        .await
        .unwrap();
    service
        .leave_session(id, sender().into_inner())
        .await
        .unwrap();

    let (_, mut receiver_events) = service
        .join_session(Code::from(String::new()), receiver(2), Some(id))
        .await
        .unwrap();
    assert_eq!(next(&mut receiver_events).await, connected());
    assert_eq!(next(&mut receiver_events).await, key_received());

    // The timeouts of the old connections do not touch the session
    sleep(RECONNECT_TIMEOUT * 2).await;
    assert!(service.get_session(id).await.unwrap().is_some());
}

#[tokio::test(start_paused = true)]
async fn session_closes_if_participant_does_not_return() {
    let service = service();
    let (id, events, code) = share(&service).await;
    let (_, mut receiver_events) = service.join_session(code, receiver(2), None).await.unwrap();
    assert_eq!(next(&mut receiver_events).await, connected());

    drop(events);
    let disconnected = Instant::now();
    assert_eq!(next(&mut receiver_events).await, ShareEvent::SessionClosed);
    assert!(disconnected.elapsed() >= RECONNECT_TIMEOUT);
    assert!(receiver_events.next().await.is_none());

    let result = service
        .initiate_session(folder_id(), sender(), Some(id))
        .await;
    assert!(matches!(
        result.err(),
        Some(ServiceError::Business(
            InitiateSessionError::SessionNotFound
        ))
    ));
}

#[tokio::test(start_paused = true)]
async fn leaving_closes_session_at_once() {
    let service = service();
    let (id, mut events, code) = share(&service).await;
    let (_, _receiver_events) = service.join_session(code, receiver(2), None).await.unwrap();
    assert_eq!(next(&mut events).await, joined(2));

    // A stranger cannot close the session
    assert!(
        service
            .leave_session(id, receiver(3).into_inner())
            .await
            .is_err()
    );

    let left = Instant::now();
    service
        .leave_session(id, receiver(2).into_inner())
        .await
        .unwrap();
    assert_eq!(next(&mut events).await, ShareEvent::SessionClosed);
    assert!(left.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn idle_connection_is_kept_alive() {
    let service = service();
    let (_, mut events, code) = share(&service).await;
    let (_, _receiver_events) = service.join_session(code, receiver(2), None).await.unwrap();
    assert_eq!(next(&mut events).await, joined(2));

    for _ in 0..20 {
        let event = timeout(SYNC_INTERVAL + Duration::from_secs(1), events.next()).await;
        assert_eq!(event.unwrap(), Some(ShareEvent::KeepAlive));
    }
}
