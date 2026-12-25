use super::{Event, EventBus, EventStream};
use derivative::Derivative;
use futures::StreamExt;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::future::ready;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

const CHANNEL_CAPACITY: usize = 100;

/// Delivers events within this instance
#[derive(Derivative)]
#[derivative(Debug, Clone(bound = ""), Default(bound = ""))]
pub struct LocalEventBus<E: Event> {
    channels: Arc<Mutex<HashMap<E::Topic, broadcast::Sender<E>>>>,
}

impl<E: Event> EventBus<E> for LocalEventBus<E> {
    fn subscribe(&self, topic: E::Topic) -> EventStream<E> {
        let mut channels = self.channels.lock();
        channels.retain(|_, channel| channel.receiver_count() > 0);

        let channel = channels
            .entry(topic)
            .or_insert_with(|| broadcast::Sender::new(CHANNEL_CAPACITY));

        Box::pin(BroadcastStream::new(channel.subscribe()).filter_map(|event| ready(event.ok())))
    }

    fn publish(&self, topic: E::Topic, event: E) {
        let is_last = event.is_last();

        if let Some(channel) = self.channels.lock().get(&topic) {
            _ = channel.send(event);
        }

        if is_last {
            self.close(&topic);
        }
    }

    fn close(&self, topic: &E::Topic) {
        self.channels.lock().remove(topic);
    }
}
