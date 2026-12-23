use super::{Event, EventBus, Subscription};
use derivative::Derivative;
use futures::StreamExt;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::future::ready;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

const CHANNEL_CAPACITY: usize = 100;

#[derive(Debug)]
struct Channel<E: Event> {
    tx: broadcast::Sender<E>,
    state: E::State,
}

/// Delivers events within this instance
#[derive(Derivative)]
#[derivative(Debug, Clone(bound = ""), Default(bound = ""))]
pub struct LocalEventBus<E: Event> {
    channels: Arc<Mutex<HashMap<E::Topic, Channel<E>>>>,
}

impl<E: Event> EventBus<E> for LocalEventBus<E> {
    fn subscribe(&self, topic: E::Topic) -> Subscription<E> {
        let mut channels = self.channels.lock();
        channels.retain(|_, channel| channel.tx.receiver_count() > 0);

        let channel = channels.entry(topic).or_insert_with(|| Channel {
            tx: broadcast::Sender::new(CHANNEL_CAPACITY),
            state: E::State::default(),
        });

        Subscription {
            events: Box::pin(
                BroadcastStream::new(channel.tx.subscribe()).filter_map(|event| ready(event.ok())),
            ),
            state: channel.state.clone(),
        }
    }

    fn state(&self, topic: &E::Topic) -> Option<E::State> {
        self.channels.lock().get(topic).map(|c| c.state.clone())
    }

    fn publish(&self, topic: E::Topic, event: E) {
        let is_last = event.is_last();

        if let Some(channel) = self.channels.lock().get(&topic) {
            _ = channel.tx.send(event);
        }

        if is_last {
            self.close(&topic);
        }
    }

    fn close(&self, topic: &E::Topic) {
        self.channels.lock().remove(topic);
    }
}
