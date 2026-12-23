use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use derive_more::{Display, FromStr};
use nutype::nutype;
use sea_orm::FromJsonQueryResult;
use serde::{Deserialize, Serialize};
use tinystr::TinyAsciiStr;

fn is_base64_of_len<const N: usize>(s: &TinyAsciiStr<N>) -> bool {
    s.len() == N && STANDARD.decode(s.as_str()).is_ok()
}

#[nutype(
    derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize, Hash, Deref, Display, FromStr),
    validate(predicate = is_base64_of_len)
)]
pub struct IV(TinyAsciiStr<16>);

#[nutype(
    derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize, Hash, Deref, Display, FromStr),
    validate(predicate = is_base64_of_len)
)]
pub struct Tag(TinyAsciiStr<24>);

#[nutype(
    const_fn,
    derive(Debug, PartialEq, Eq, Clone, Copy, Serialize, Deserialize, Deref)
)]
pub struct Version(i16);

#[derive(Display, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromStr)]
#[from_str(rename_all = "kebab-case")]
#[display(rename_all = "kebab-case")]
pub enum EncryptionAlgo {
    Aes256Gcm,
    Aes128Gcm,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, FromJsonQueryResult)]
pub struct Model {
    pub iv: IV,
    pub tag: Tag,
    pub ver: Version,
    pub algo: EncryptionAlgo,
}
