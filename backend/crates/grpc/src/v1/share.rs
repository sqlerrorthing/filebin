use crate::schema::ServiceResultExt;
use crate::schema::api::folder::v1::share_service_server::ShareService as GrpcShareService;
use crate::schema::api::folder::v1::{
    JoinRequest, SendKeyRequest, SendKeyResponse, ShareEvent as ProtoShareEvent, ShareRequest,
};
use async_trait::async_trait;
use derive_new::new;
use domain::models;
use futures::StreamExt;
use futures::stream::BoxStream;
use share::service::{
    Code, InitiateSessionError, JoinSessionError, ReceiverPublicKey, SendKeyError, SenderPublicKey,
    SessionId, ShareEvent, ShareService,
};
use tonic::{Request, Response, Status};
use utils::events::EventStream;

#[derive(new)]
pub struct BasicGrpcShareService<SS> {
    share_service: SS,
}

pub type ProtoShareStream = BoxStream<'static, Result<ProtoShareEvent, Status>>;

fn proto_events(session_id: SessionId, events: EventStream<ShareEvent>) -> ProtoShareStream {
    let session_id = session_id.to_string();

    events
        .map(move |event| {
            Ok(ProtoShareEvent {
                session_id: session_id.clone(),
                event: Some(event.into()),
            })
        })
        .boxed()
}

#[async_trait]
impl<SS> GrpcShareService for BasicGrpcShareService<SS>
where
    SS: ShareService,
{
    type ShareStream = ProtoShareStream;

    async fn share(
        &self,
        request: Request<ShareRequest>,
    ) -> Result<Response<Self::ShareStream>, Status> {
        let payload = request.into_inner();
        let folder_id = models::folders::PublicId::try_from(payload.folder_id)?;

        let public_key = SenderPublicKey::try_from(payload.public_key)
            .map_err(|_| Status::invalid_argument("invalid public key"))?;

        let (session_id, events) = self
            .share_service
            .initiate_session(folder_id, public_key)
            .await
            .split_business()?
            .map_err(|e| match e {
                InitiateSessionError::FolderNotFound => Status::not_found("folder not found"),
            })?;

        Ok(Response::new(proto_events(session_id, events)))
    }

    type JoinStream = ProtoShareStream;

    async fn join(
        &self,
        request: Request<JoinRequest>,
    ) -> Result<Response<Self::JoinStream>, Status> {
        let payload = request.into_inner();
        let code = Code::from(payload.code);
        let public_key = ReceiverPublicKey::try_from(payload.public_key)
            .map_err(|_| Status::invalid_argument("invalid public key"))?;

        let (session_id, events) = self
            .share_service
            .join_session(code, public_key)
            .await
            .split_business()?
            .map_err(|e| match e {
                JoinSessionError::InvalidCode => Status::invalid_argument("invalid code"),
                JoinSessionError::SessionNotFound => Status::not_found("session not found"),
            })?;

        Ok(Response::new(proto_events(session_id, events)))
    }

    async fn send_key(
        &self,
        request: Request<SendKeyRequest>,
    ) -> Result<Response<SendKeyResponse>, Status> {
        let payload = request.into_inner();
        let session_id = payload
            .session_id
            .parse()
            .map_err(|_| Status::invalid_argument("invalid session id"))?;
        let folder_key = payload.encrypted_folder_key;

        self.share_service
            .send_key(session_id, folder_key)
            .await
            .split_business()?
            .map_err(|e| match e {
                SendKeyError::SessionNotFound => Status::not_found("session not found"),
            })?;

        Ok(Response::new(SendKeyResponse { success: true }))
    }
}
