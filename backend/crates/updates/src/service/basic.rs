use crate::service::{FolderUpdate, FolderUpdateKind, UpdatesService};
use derive_new::new;
use domain::models::folders;
use utils::events::{EventBus, EventStream};

#[derive(Debug, Clone, new)]
pub struct BasicUpdatesService<B> {
    bus: B,
}

impl<B: EventBus<FolderUpdate>> UpdatesService for BasicUpdatesService<B> {
    fn subscribe_folder(&self, folder_id: folders::Id) -> EventStream<FolderUpdate> {
        self.bus.subscribe(folder_id).events
    }

    fn fire(&self, folder_id: folders::Id, kind: FolderUpdateKind) {
        self.bus
            .publish(folder_id, FolderUpdate { folder_id, kind });
    }
}
