use thiserror::Error;

/// The error can be either business or internal
#[derive(Debug, Error)]
pub enum ServiceError<B, I> {
    #[error("{0}")]
    Business(#[source] B),

    #[error("internal service error: {0}")]
    Internal(#[from] I),
}

#[macro_export]
macro_rules! business {
    ($($tt:tt)*) => {
        $crate::error::ServiceError::Business($($tt)*)
    };
}

pub trait ResultExt<T, B, I> {
    fn map_business<BN>(self, f: impl FnOnce(B) -> BN) -> Result<T, ServiceError<BN, I>>;
}

impl<T, B, I> ResultExt<T, B, I> for Result<T, ServiceError<B, I>> {
    fn map_business<BN>(self, f: impl FnOnce(B) -> BN) -> Result<T, ServiceError<BN, I>> {
        self.map_err(|err| match err {
            ServiceError::Business(b) => business!(f(b)),
            ServiceError::Internal(i) => ServiceError::Internal(i),
        })
    }
}

pub trait OptionExt<T> {
    fn ok_or_business<B, I>(self, err: B) -> Result<T, ServiceError<B, I>>;
}

impl OptionExt<()> for bool {
    fn ok_or_business<B, I>(self, err: B) -> Result<(), ServiceError<B, I>> {
        self.then_some(()).ok_or_business(err)
    }
}

impl<T> OptionExt<T> for Option<T> {
    fn ok_or_business<B, I>(self, err: B) -> Result<T, ServiceError<B, I>> {
        self.ok_or(business!(err))
    }
}
