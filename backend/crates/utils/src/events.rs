pub mod local;
pub mod rabbitmq;

use futures::Stream;
use serde::Serialize;
use serde::de::DeserializeOwned;
use service::service;
use std::fmt::{Debug, Display};
use std::hash::Hash;
use std::pin::Pin;

pub trait Topic:
    Debug + Display + Clone + Eq + Hash + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

impl<T> Topic for T where
    T: Debug + Display + Clone + Eq + Hash + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

pub trait Event: Debug + Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    type Topic: Topic;

    /// Whether this is the last event of its topic
    fn is_last(&self) -> bool;
}

pub type EventStream<E> = Pin<Box<dyn Stream<Item = E> + Send + Sync>>;

/// Delivers events to the subscribers of their topics
#[service]
pub trait EventBus<E: Event> {
    /// The stream ends after the last event of the topic. Drop it to unsubscribe
    fn subscribe(&self, topic: E::Topic) -> EventStream<E>;

    fn publish(&self, topic: E::Topic, event: E);

    /// Ends all streams of the topic on this instance
    fn close(&self, topic: &E::Topic);
}
