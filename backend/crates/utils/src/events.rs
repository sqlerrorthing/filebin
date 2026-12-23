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

    /// State shared by all subscribers of the topic on this instance
    type State: Debug + Default + Clone + Send + Sync + 'static;

    /// Whether this is the last event of its topic
    fn is_last(&self) -> bool;
}

pub type EventStream<E> = Pin<Box<dyn Stream<Item = E> + Send + Sync>>;

pub struct Subscription<E: Event> {
    /// Ends after the last event of the topic. Drop it to unsubscribe
    pub events: EventStream<E>,
    pub state: E::State,
}

/// Delivers events to the subscribers of their topics
#[service]
pub trait EventBus<E: Event> {
    fn subscribe(&self, topic: E::Topic) -> Subscription<E>;

    /// Returns None if nobody is subscribed to the topic on this instance
    fn state(&self, topic: &E::Topic) -> Option<E::State>;

    fn publish(&self, topic: E::Topic, event: E);

    /// Ends all streams of the topic on this instance
    fn close(&self, topic: &E::Topic);
}
