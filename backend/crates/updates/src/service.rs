pub mod basic;

use domain::models::{files, folders};
use serde::{Deserialize, Serialize};
use service::service;
use utils::events::{Event, EventStream};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderUpdate {
    pub folder_id: folders::Id,
    pub kind: FolderUpdateKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FolderUpdateKind {
    FileUploaded {
        file: files::Model,
    },
    FileDeleted {
        file: files::Model,
    },
    FolderRenamed {
        new_folder_name: folders::FolderName,
    },
    FolderDeleted {
        folder: folders::Model,
    },
}

impl Event for FolderUpdate {
    type Topic = folders::Id;
    type State = ();

    fn is_last(&self) -> bool {
        matches!(self.kind, FolderUpdateKind::FolderDeleted { .. })
    }
}

#[service]
pub trait UpdatesService {
    /// The stream will close when the folder is deleted.
    /// This stream can be dropped to unsubscribe.
    fn subscribe_folder(&self, folder_id: folders::Id) -> EventStream<FolderUpdate>;

    fn fire(&self, folder_id: folders::Id, update: FolderUpdateKind);
}
