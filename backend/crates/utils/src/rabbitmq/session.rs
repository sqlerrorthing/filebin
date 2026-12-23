use crate::rabbitmq::listener::{Listener, LocalSessionData};
use crate::stream::DebugStream;
use derivative::Derivative;
use derive_new::new;
use futures::{Stream, StreamExt};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::fmt::Debug;
use std::marker::PhantomData;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

#[derive(new)]
pub struct SubscribedSession<S, L>
where
    S: Stream<Item = L::StreamItem>,
    L: Listener,
{
    pub session: S,
    pub data: L::LocalSessionData,
    marker: PhantomData<L>,
}

impl<S, L> SubscribedSession<S, L>
where
    L: Listener,
    S: Stream<Item = L::StreamItem>,
{
    pub(crate) fn map_session<N>(self, f: impl FnOnce(S) -> N) -> SubscribedSession<N, L>
    where
        N: Stream<Item = L::StreamItem>,
    {
        SubscribedSession {
            session: f(self.session),
            data: self.data,
            marker: PhantomData,
        }
    }
}

#[derive(Derivative)]
#[derivative(Debug, Clone(bound = ""))]
pub(super) struct SessionControl<L: Listener> {
    pub(super) tx: broadcast::Sender<L::StreamItem>,
    pub(super) data: L::LocalSessionData,
}

#[derive(Derivative, new)]
#[derivative(Debug(bound = ""), Clone(bound = ""))]
pub(super) struct LocalSessions<L: Listener> {
    #[new(default)]
    sessions: Arc<Mutex<HashMap<L::SessionId, SessionControl<L>>>>,
}

impl<L: Listener> LocalSessions<L> {
    pub fn subscribe_session(
        &self,
        session_id: &L::SessionId,
    ) -> SubscribedSession<impl Stream<Item = L::StreamItem> + Send + Sync + Debug + use<L>, L>
    {
        let (rx, data) = {
            let mut map = self.sessions.lock();
            map.retain(|_, control| control.tx.receiver_count() > 0);

            let control = map
                .entry(session_id.clone())
                .or_insert_with(|| SessionControl {
                    tx: broadcast::channel(32).0,
                    data: L::LocalSessionData::new(session_id),
                });

            (control.tx.subscribe(), control.data.clone())
        };

        SubscribedSession::new(
            DebugStream::new(BroadcastStream::new(rx).filter_map(|res| async move { res.ok() })),
            data,
        )
    }

    pub fn broadcast_message(&self, session_id: &L::SessionId, message: L::Message) {
        if let Some(control) = self.sessions.lock().get(session_id) {
            _ = control.tx.send(message.into());
        }
    }

    pub fn close(&self, session_id: &L::SessionId) {
        self.sessions.lock().remove(session_id);
    }

    pub fn with_session_control<R>(
        &self,
        session_id: &L::SessionId,
        f: impl FnOnce(&SessionControl<L>) -> R,
    ) -> Option<R> {
        self.sessions.lock().get(session_id).map(f)
    }
}
