use super::local::LocalEventBus;
use super::{Event, EventBus, Subscription, Topic};
use amqprs::channel::{
    BasicConsumeArguments, BasicPublishArguments, Channel, ExchangeDeclareArguments,
    QueueBindArguments, QueueDeclareArguments, QueueUnbindArguments,
};
use amqprs::connection::Connection;
use amqprs::consumer::AsyncConsumer;
use amqprs::error::Error;
use amqprs::{BasicProperties, Deliver};
use async_trait::async_trait;
use derivative::Derivative;
use futures::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::spawn;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tracing::{debug, error};
use uuid::Uuid;

/// Delivers events to all instances connected to the same exchange
#[derive(Debug, Clone)]
pub struct RabbitMQEventBus<E: Event> {
    instance_id: Uuid,
    routing_prefix: &'static str,
    local: LocalEventBus<E>,
    bindings: Bindings<E::Topic>,
    publish_tx: UnboundedSender<Publish>,
}

#[derive(Serialize, Deserialize)]
struct Message<E: Event> {
    /// Id of the sender instance, it has already delivered the event to its subscribers
    origin: Uuid,
    topic: E::Topic,
    event: E,
}

struct Publish {
    routing_key: String,
    payload: Vec<u8>,
}

impl<E: Event> RabbitMQEventBus<E> {
    pub fn new(exchange: String, connection: Connection, routing_prefix: &'static str) -> Self {
        let (publish_tx, publish_rx) = unbounded_channel();
        let (binding_tx, binding_rx) = unbounded_channel();

        let bus = Self {
            instance_id: Uuid::now_v7(),
            routing_prefix,
            local: LocalEventBus::default(),
            bindings: Bindings {
                subscribers: Arc::default(),
                commands: binding_tx,
            },
            publish_tx,
        };

        spawn({
            let (connection, exchange) = (connection.clone(), exchange.clone());
            async move {
                if let Err(e) = publish_messages(connection, &exchange, publish_rx).await {
                    error!(error = %e, "failed to start publishing events");
                }
            }
        });

        let consumer = Consumer {
            instance_id: bus.instance_id,
            local: bus.local.clone(),
            bindings: bus.bindings.clone(),
        };
        spawn(async move {
            if let Err(e) =
                consume_messages(connection, &exchange, routing_prefix, consumer, binding_rx).await
            {
                error!(error = %e, "failed to start consuming events");
            }
        });

        bus
    }
}

impl<E: Event> EventBus<E> for RabbitMQEventBus<E> {
    fn subscribe(&self, topic: E::Topic) -> Subscription<E> {
        let guard = self.bindings.acquire(topic.clone());
        let Subscription { events, state } = self.local.subscribe(topic);

        Subscription {
            events: Box::pin(events.inspect(move |_| {
                // Lives as long as the stream
                let _guard = &guard;
            })),
            state,
        }
    }

    fn state(&self, topic: &E::Topic) -> Option<E::State> {
        self.local.state(topic)
    }

    fn publish(&self, topic: E::Topic, event: E) {
        self.local.publish(topic.clone(), event.clone());

        let routing_key = routing_key(self.routing_prefix, &topic);
        let message = Message {
            origin: self.instance_id,
            topic,
            event,
        };

        _ = self.publish_tx.send(Publish {
            routing_key,
            payload: postcard::to_allocvec(&message).expect("valid serialized postcard message"),
        });
    }

    fn close(&self, topic: &E::Topic) {
        self.bindings.remove(topic);
        self.local.close(topic);
    }
}

fn routing_key(prefix: &str, topic: &impl Topic) -> String {
    format!("{prefix}.{topic}")
}

async fn open_channel(connection: &Connection, exchange: &str) -> Result<Channel, Error> {
    let channel = connection.open_channel(None).await?;
    let args = ExchangeDeclareArguments::new(exchange, "topic")
        .durable(true)
        .finish();
    channel.exchange_declare(args).await?;

    Ok(channel)
}

async fn publish_messages(
    connection: Connection,
    exchange: &str,
    mut messages: UnboundedReceiver<Publish>,
) -> Result<(), Error> {
    let channel = open_channel(&connection, exchange).await?;

    while let Some(message) = messages.recv().await {
        let args = BasicPublishArguments::new(exchange, &message.routing_key);
        _ = channel
            .basic_publish(BasicProperties::default(), message.payload, args)
            .await;
    }

    Ok(())
}

async fn consume_messages<E: Event>(
    connection: Connection,
    exchange: &str,
    routing_prefix: &str,
    consumer: Consumer<E>,
    mut bindings: UnboundedReceiver<Binding<E::Topic>>,
) -> Result<(), Error> {
    let channel = open_channel(&connection, exchange).await?;

    let queue_args = QueueDeclareArguments::default()
        .exclusive(true)
        .auto_delete(true)
        .finish();
    let Some((queue, _, _)) = channel.queue_declare(queue_args).await? else {
        return Ok(());
    };

    let consume_args = BasicConsumeArguments::new(&queue, "")
        .manual_ack(false)
        .finish();
    channel.basic_consume(consumer, consume_args).await?;

    while let Some(binding) = bindings.recv().await {
        let (action, result) = match &binding {
            Binding::Bind(topic) => {
                let key = routing_key(routing_prefix, topic);
                let args = QueueBindArguments::new(&queue, exchange, &key);
                ("bind", channel.queue_bind(args).await)
            }
            Binding::Unbind(topic) => {
                let key = routing_key(routing_prefix, topic);
                let args = QueueUnbindArguments::new(&queue, exchange, &key);
                ("unbind", channel.queue_unbind(args).await)
            }
        };

        match result {
            Ok(()) => debug!(?binding, "queue {action} succeeded"),
            Err(e) => error!(error = %e, ?binding, "queue {action} failed"),
        }
    }

    Ok(())
}

struct Consumer<E: Event> {
    instance_id: Uuid,
    local: LocalEventBus<E>,
    bindings: Bindings<E::Topic>,
}

#[async_trait]
impl<E: Event> AsyncConsumer for Consumer<E> {
    async fn consume(
        &mut self,
        _channel: &Channel,
        _deliver: Deliver,
        _basic_properties: BasicProperties,
        content: Vec<u8>,
    ) {
        let Ok(message) = postcard::from_bytes::<Message<E>>(&content) else {
            return;
        };

        let is_last = message.event.is_last();

        if message.origin != self.instance_id {
            self.local.publish(message.topic.clone(), message.event);
        }

        if is_last {
            self.bindings.remove(&message.topic);
            self.local.close(&message.topic);
        }
    }
}

#[derive(Debug)]
enum Binding<T> {
    Bind(T),
    Unbind(T),
}

/// Keeps the queue of this instance bound only to the topics that have local subscribers
#[derive(Derivative)]
#[derivative(Debug, Clone(bound = ""))]
struct Bindings<T: Topic> {
    subscribers: Arc<Mutex<HashMap<T, usize>>>,
    commands: UnboundedSender<Binding<T>>,
}

impl<T: Topic> Bindings<T> {
    fn acquire(&self, topic: T) -> BindingGuard<T> {
        let mut subscribers = self.subscribers.lock();
        let count = subscribers.entry(topic.clone()).or_insert(0);
        if *count == 0 {
            _ = self.commands.send(Binding::Bind(topic.clone()));
        }
        *count += 1;

        BindingGuard {
            topic,
            bindings: self.clone(),
        }
    }

    fn release(&self, topic: &T) {
        let mut subscribers = self.subscribers.lock();
        if let Some(count) = subscribers.get_mut(topic) {
            *count -= 1;
            if *count == 0 {
                subscribers.remove(topic);
                _ = self.commands.send(Binding::Unbind(topic.clone()));
            }
        }
    }

    fn remove(&self, topic: &T) {
        let mut subscribers = self.subscribers.lock();
        if subscribers.remove(topic).is_some() {
            _ = self.commands.send(Binding::Unbind(topic.clone()));
        }
    }
}

struct BindingGuard<T: Topic> {
    topic: T,
    bindings: Bindings<T>,
}

impl<T: Topic> Drop for BindingGuard<T> {
    fn drop(&mut self) {
        self.bindings.release(&self.topic);
    }
}
