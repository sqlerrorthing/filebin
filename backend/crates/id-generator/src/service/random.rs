use crate::service::IdGeneratorService;
use domain::models::{files, folders};
use rand::distr::Alphanumeric;
use rand::{RngExt, rng};
use std::array;
use tinystr::TinyAsciiStr;
use uuid::Uuid;

#[derive(Debug, Copy, Clone)]
pub struct RandomIdGeneratorService;

impl IdGeneratorService for RandomIdGeneratorService {
    fn next_public_folder_id(&self) -> folders::PublicId {
        folders::PublicId::new(random_tinystr())
    }

    fn next_public_file_id(&self) -> files::PublicId {
        files::PublicId::new(random_tinystr())
    }

    fn next_file_storage_path(&self) -> files::StoragePath {
        files::StoragePath::new(Uuid::now_v7())
    }
}

fn random_tinystr<const N: usize>() -> TinyAsciiStr<N> {
    let mut rng = rng();
    let bytes = array::from_fn(|_| rng.sample(Alphanumeric));

    TinyAsciiStr::try_from_raw(bytes).expect("alphanumeric characters are ASCII")
}
