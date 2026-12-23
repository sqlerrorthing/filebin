use crate::rabbitmq::listener::Listener;
use crate::rabbitmq::message::Message;
use crate::rabbitmq::session::LocalSessions;
use amqprs::BasicProperties;
use amqprs::Deliver;
use amqprs::channel::Channel;
use amqprs::consumer::AsyncConsumer;
use async_trait::async_trait;
use derive_new::new;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

#[derive(new)]
pub(super) struct InstanceRabbitMQConsumer<L: Listener> {
    /// Id of this instance, its own messages are already delivered locally
    instance_id: Uuid,
    listener: L,
    local: LocalSessions<L>,
    counts: Arc<Mutex<HashMap<L::SessionId, usize>>>,
    binding_tx: UnboundedSender<BindingCmd<L::SessionId>>,
}

#[derive(Debug, new, Serialize, Deserialize)]
pub struct BindingCmd<Id> {
    pub(super) session_id: Id,
    pub(super) kind: BindingCmdKind,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingCmdKind {
    Bind,
    Unbind,
}

#[derive(Serialize, Deserialize)]
pub(super) struct QueueMessage<L: Listener> {
    pub origin: Uuid,
    pub session_id: L::SessionId,
    pub message: L::Message,
}

#[async_trait]
impl<L> AsyncConsumer for InstanceRabbitMQConsumer<L>
where
    L: Listener,
{
    async fn consume(
        &mut self,
        _channel: &Channel,
        _deliver: Deliver,
        _basic_properties: BasicProperties,
        content: Vec<u8>,
    ) {
        if let Ok(msg) = postcard::from_bytes::<QueueMessage<L>>(&content) {
            let session_id = msg.session_id;
            let is_close = msg.message.is_close();

            self.listener.on_message(&session_id, &msg.message);

            if msg.origin != self.instance_id {
                self.local.broadcast_message(&session_id, msg.message);
            }

            if is_close {
                self.local.close(&session_id);

                let mut counts = self.counts.lock();
                if counts.remove(&session_id).is_some() {
                    let _ = self
                        .binding_tx
                        .send(BindingCmd::new(session_id, BindingCmdKind::Unbind));
                }
            }
        }
    }
}
