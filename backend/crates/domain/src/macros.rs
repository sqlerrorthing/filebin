/// Defines a `Copy` newtype that can be used as a database column
macro_rules! column_newtype {
    ($name:ident($inner:ident)) => {
        #[nutype::nutype(
            const_fn,
            derive(
                Debug,
                PartialEq,
                Eq,
                Hash,
                Clone,
                Copy,
                Serialize,
                Deserialize,
                Deref,
                AsRef,
                Display,
                FromStr
            ),
            derive_unchecked(sea_orm::entity::prelude::DeriveValueType)
        )]
        pub struct $name($inner);
    };
}

/// Defines a public id: an ASCII string of a fixed max length, stored as a database string
macro_rules! public_id {
    ($name:ident($len:literal)) => {
        #[nutype::nutype(
            const_fn,
            derive(
                Debug,
                PartialEq,
                Eq,
                Clone,
                Serialize,
                Deserialize,
                Deref,
                AsRef,
                Display,
                FromStr
            )
        )]
        pub struct $name(tinystr::TinyAsciiStr<$len>);

        const _: () = {
            use sea_orm::entity::prelude::*;
            use sea_orm::sea_query::{ArrayType, Nullable, ValueType, ValueTypeErr};
            use sea_orm::{ActiveValue, ColIdx, IntoActiveValue, TryGetError, TryGetable};
            use tinystr::TinyAsciiStr;

            impl From<$name> for Value {
                fn from(source: $name) -> Self {
                    source.into_inner().as_str().into()
                }
            }

            impl TryGetable for $name {
                fn try_get_by<I: ColIdx>(res: &QueryResult, idx: I) -> Result<Self, TryGetError> {
                    let value = <String as TryGetable>::try_get_by(res, idx)?;

                    TinyAsciiStr::try_from_str(&value)
                        .map(Self::new)
                        .map_err(|_| TryGetError::DbErr(DbErr::Type("mismatch types".to_string())))
                }
            }

            impl ValueType for $name {
                fn try_from(value: Value) -> Result<Self, ValueTypeErr> {
                    let value = <String as ValueType>::try_from(value)?;

                    TinyAsciiStr::try_from_str(&value)
                        .map(Self::new)
                        .map_err(|_| ValueTypeErr)
                }

                fn type_name() -> String {
                    stringify!($name).to_owned()
                }

                fn array_type() -> ArrayType {
                    <String as ValueType>::array_type()
                }

                fn column_type() -> ColumnType {
                    <String as ValueType>::column_type()
                }
            }

            impl Nullable for $name {
                fn null() -> Value {
                    Value::String(None)
                }
            }

            impl IntoActiveValue<$name> for $name {
                fn into_active_value(self) -> ActiveValue<$name> {
                    ActiveValue::Set(self)
                }
            }

            impl sea_orm::sea_query::postgres_array::NotU8 for $name {}
        };
    };
}

pub(crate) use {column_newtype, public_id};
