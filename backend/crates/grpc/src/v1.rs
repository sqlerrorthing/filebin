pub mod dto;
pub mod files;
pub mod folder;
pub mod share;

use crate::schema::api::folder::v1::OwnedFolderRef;
use crate::schema::{OptionExt, ResultExt};
use ::folders::service::FoldersService;
use auth::service::TokenService;
use domain::models::folders;
use tonic::Status;

async fn find_folder(
    folders_service: &impl FoldersService,
    id: folders::PublicId,
) -> Result<folders::Model, Status> {
    folders_service
        .find_folder_by_public_id(id)
        .await
        .ok_or_internal()?
        .ok_or_not_found("folder")
}

/// Returns the folder if its token allows to modify it
async fn find_owned_folder(
    folders_service: &impl FoldersService,
    token_service: &impl TokenService,
    folder: OwnedFolderRef,
) -> Result<folders::Model, Status> {
    let id = folders::PublicId::try_from(folder.folder_id)?;

    if !token_service
        .is_token_valid_for_folder(&id, folder.token.value)
        .await
        .ok_or_internal()?
    {
        return Err(Status::unauthenticated("unauthenticated"));
    }

    find_folder(folders_service, id).await
}
