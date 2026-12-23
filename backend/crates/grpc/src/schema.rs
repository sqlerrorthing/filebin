use service::error::ServiceError;
use std::error::Error;
use tonic::Status;
use tracing::error;

pub mod api {
    pub mod folder {
        pub mod v1 {
            tonic::include_proto!("folder.v1");
        }
    }

    pub mod google {
        pub mod r#type {
            tonic::include_proto!("google.r#type");
        }
    }
}

pub trait OptionExt<T> {
    fn ok_or_not_found(self, what: &str) -> Result<T, Status>;
}

impl<T> OptionExt<T> for Option<T> {
    fn ok_or_not_found(self, what: &str) -> Result<T, Status> {
        self.ok_or_else(|| Status::not_found(format!("not found: {what} not found")))
    }
}

pub trait ResultExt<T> {
    fn ok_or_invalid_argument(self, msg: &str) -> Result<T, Status>;

    fn ok_or_internal(self) -> Result<T, Status>;
}

impl<T, E: Error> ResultExt<T> for Result<T, E> {
    fn ok_or_invalid_argument(self, msg: &str) -> Result<T, Status> {
        self.map_err(|e| {
            let mut message = format!("invalid argument: {msg}");

            if cfg!(debug_assertions) {
                message += &format!("; {e}");
            }

            Status::invalid_argument(message)
        })
    }

    fn ok_or_internal(self) -> Result<T, Status> {
        self.map_err(internal)
    }
}

pub trait ServiceResultExt<T, B> {
    /// Turns internal errors into a status, leaving business errors to the caller
    fn split_business(self) -> Result<Result<T, B>, Status>;
}

impl<T, B, I: Error> ServiceResultExt<T, B> for Result<T, ServiceError<B, I>> {
    fn split_business(self) -> Result<Result<T, B>, Status> {
        match self {
            Ok(data) => Ok(Ok(data)),
            Err(ServiceError::Business(b)) => Ok(Err(b)),
            Err(ServiceError::Internal(i)) => Err(internal(i)),
        }
    }
}

pub fn internal(error: impl Error) -> Status {
    error!("Server internal error: {error}");

    Status::internal(if cfg!(debug_assertions) {
        format!("server error: {error}")
    } else {
        "server error".to_string()
    })
}
