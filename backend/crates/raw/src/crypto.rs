use aes::Aes256;
use aes::cipher::{BlockCipherEncrypt, KeyInit, KeyIvInit, StreamCipher};
use base64::Engine as _;
use base64::alphabet::URL_SAFE;
use base64::engine::general_purpose::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use ctr::Ctr32BE;
use domain::models::encrypted_vault::EncryptionAlgo;
use domain::models::{encrypted_blobs, encrypted_vault};
use ghash::GHash;
use ghash::universal_hash::UniversalHash;
use std::str::FromStr;
use thiserror::Error;

const BLOCK_SIZE: usize = 16;

const KEY_ENCODING: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The key that a file and its metadata are encrypted with. The client derives it from
/// the key of the folder, but for files of version 1 it is the key of the folder itself.
///
/// It must not get into logs, so it implements neither `Debug` nor `Display`
#[derive(Clone)]
pub struct FileKey([u8; 32]);

#[derive(Debug, Error)]
#[error("the key must be 32 bytes in url-safe base64")]
pub struct InvalidKey;

impl FromStr for FileKey {
    type Err = InvalidKey;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        KEY_ENCODING
            .decode(s)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .map(Self)
            .ok_or(InvalidKey)
    }
}

#[derive(Debug, Error)]
pub enum DecryptError {
    #[error("unsupported encryption algorithm: {0}")]
    UnsupportedAlgo(EncryptionAlgo),
    #[error("invalid iv or tag")]
    InvalidVault,
    #[error("the authentication tag does not match")]
    TagMismatch,
}

/// AES-256-GCM over a stream, so that a file never has to fit in memory.
///
/// Decrypted bytes are not authenticated until [`Decryptor::verify`] succeeds
pub struct Decryptor {
    cipher: Ctr32BE<Aes256>,
    hash: GHash,
    /// The start of a hash block that has not been received in full
    partial: Vec<u8>,
    encrypted_len: u64,
    tag_mask: [u8; BLOCK_SIZE],
    tag: [u8; BLOCK_SIZE],
}

impl Decryptor {
    pub fn new(key: &FileKey, vault: &encrypted_vault::Model) -> Result<Self, DecryptError> {
        if vault.algo != EncryptionAlgo::Aes256Gcm {
            return Err(DecryptError::UnsupportedAlgo(vault.algo.clone()));
        }

        let iv: [u8; 12] = decode_vault_part(vault.iv.as_str())?;
        let tag = decode_vault_part(vault.tag.as_str())?;

        let mut hash_key = Default::default();
        Aes256::new(&key.0.into()).encrypt_block(&mut hash_key);

        let mut counter = [0; BLOCK_SIZE];
        counter[..iv.len()].copy_from_slice(&iv);
        counter[BLOCK_SIZE - 1] = 1;

        // The first counter block masks the tag, the content starts from the second
        let mut cipher = Ctr32BE::<Aes256>::new(&key.0.into(), &counter.into());
        let mut tag_mask = [0; BLOCK_SIZE];
        cipher.apply_keystream(&mut tag_mask);

        Ok(Self {
            cipher,
            hash: GHash::new(&hash_key),
            partial: Vec::with_capacity(BLOCK_SIZE),
            encrypted_len: 0,
            tag_mask,
            tag,
        })
    }

    /// Decrypts the next bytes in place. They may be of any length
    pub fn decrypt(&mut self, data: &mut [u8]) {
        self.authenticate(data);
        self.cipher.apply_keystream(data);
    }

    fn authenticate(&mut self, mut data: &[u8]) {
        self.encrypted_len += data.len() as u64;

        if !self.partial.is_empty() {
            let missing = data.len().min(BLOCK_SIZE - self.partial.len());
            let (head, rest) = data.split_at(missing);
            self.partial.extend_from_slice(head);
            data = rest;

            if self.partial.len() < BLOCK_SIZE {
                return;
            }

            self.hash.update_padded(&self.partial);
            self.partial.clear();
        }

        let (blocks, tail) = ghash::Block::slice_as_chunks(data);
        self.hash.update(blocks);
        self.partial.extend_from_slice(tail);
    }

    /// Checks that everything decrypted so far is exactly what was encrypted
    pub fn verify(mut self) -> Result<(), DecryptError> {
        self.hash.update_padded(&self.partial);

        let mut lengths = [0; BLOCK_SIZE];
        lengths[BLOCK_SIZE / 2..].copy_from_slice(&(self.encrypted_len * 8).to_be_bytes());
        self.hash.update(&[lengths.into()]);

        let mut tag: [u8; BLOCK_SIZE] = self.hash.finalize().into();
        for (byte, mask) in tag.iter_mut().zip(self.tag_mask) {
            *byte ^= mask;
        }

        if tag == self.tag {
            Ok(())
        } else {
            Err(DecryptError::TagMismatch)
        }
    }
}

fn decode_vault_part<const N: usize>(value: &str) -> Result<[u8; N], DecryptError> {
    STANDARD
        .decode(value)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(DecryptError::InvalidVault)
}

pub fn decrypt_blob(key: &FileKey, blob: &encrypted_blobs::Model) -> Result<Vec<u8>, DecryptError> {
    let mut decryptor = Decryptor::new(key, &blob.meta)?;
    let mut data = blob.data.to_vec();

    decryptor.decrypt(&mut data);
    decryptor.verify()?;

    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::models::encrypted_vault::Version;

    // Made with AES-256-GCM from OpenSSL: the plaintext is bytes 0..=99
    const KEY: &str = "yM_W3eTr8vkABw4VHCMqMTg_Rk1UW2JpcHd-hYyTmqE";
    const IV: &str = "MjM0NTY3ODk6Ozw9";
    const TAG: &str = "O8/Qnya+x8xTWzz6KcnMtA==";
    const CIPHERTEXT: &str = "FZeJ5Nh/I6gvRhXrT9Gb/W6JHv8JBWYJxzlfk/hMh/GKdVinXbA3NynaJtg07MO9zAMVhHvovPzHt1Hxj5xY5Qm0ahzNyyMiWX0pp9ICPPzVC9c/hqk4WeGORbBLyUoop9QpdA==";

    fn vault() -> encrypted_vault::Model {
        encrypted_vault::Model {
            iv: IV.parse().unwrap(),
            tag: TAG.parse().unwrap(),
            ver: Version::new(1),
            algo: EncryptionAlgo::Aes256Gcm,
        }
    }

    fn decrypt(key: &str, ciphertext: &[u8], part_len: usize) -> Result<Vec<u8>, DecryptError> {
        let mut decryptor = Decryptor::new(&key.parse().unwrap(), &vault())?;
        let mut data = ciphertext.to_vec();
        for part in data.chunks_mut(part_len) {
            decryptor.decrypt(part);
        }
        decryptor.verify().map(|()| data)
    }

    #[test]
    fn decrypts_parts_of_any_length() {
        let ciphertext = STANDARD.decode(CIPHERTEXT).unwrap();
        let expected: Vec<u8> = (0..100).collect();

        for part_len in 1..=100 {
            assert_eq!(decrypt(KEY, &ciphertext, part_len).unwrap(), expected);
        }
    }

    #[test]
    fn rejects_damaged_data_and_wrong_key() {
        let mut ciphertext = STANDARD.decode(CIPHERTEXT).unwrap();
        let wrong_key = "A".repeat(43);

        assert!(decrypt(&wrong_key, &ciphertext, 16).is_err());
        assert!(decrypt(KEY, &ciphertext[..99], 16).is_err());

        ciphertext[50] ^= 1;
        assert!(decrypt(KEY, &ciphertext, 16).is_err());
    }

    #[test]
    fn key_must_be_32_bytes_of_url_safe_base64() {
        assert!(KEY.parse::<FileKey>().is_ok());
        assert!(format!("{KEY}=").parse::<FileKey>().is_ok());

        for key in ["", "key", &KEY[1..], &"+".repeat(43)] {
            assert!(key.parse::<FileKey>().is_err());
        }
    }
}
