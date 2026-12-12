use crate::settings::Settings;
use crate::storage::{decode, encode};
use crate::utils::{hex_decode, hex_encode};
use aes::Aes256;
use eax::aead::{AeadCore, AeadInPlace, KeyInit};
use eax::Eax;
use encoding_rs::Encoding;
use rand_core::OsRng;
use sha2::{Digest, Sha256};
use std::error::Error;
use std::fs;
use std::io;

pub struct SecretKey;

impl SecretKey {
    pub fn generate(keypass: &str, settings: &Settings) -> Result<(), Box<dyn Error>> {
        use std::io::Write;
        let digest = Sha256::digest(encode(keypass, settings.encoding)?);
        let path = &settings.storage_key_path;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.set_len(0)?;
        file.write_all(hex_encode(&digest).as_bytes())?;
        Ok(())
    }

    pub fn read(settings: &Settings) -> Result<Vec<u8>, Box<dyn Error>> {
        let content = fs::read_to_string(&settings.storage_key_path).map_err(|_| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "Secret key not found at {}. Run genkey first.",
                    settings.storage_key_path.display()
                ),
            )
        })?;
        hex_decode(content.trim())
    }
}

pub struct Crypto {
    key: Vec<u8>,
    encoding: &'static Encoding,
}

impl Crypto {
    pub fn new(key: Vec<u8>, encoding: &'static Encoding) -> Self {
        Self { key, encoding }
    }

    pub fn encrypt(&self, raw: &str) -> Result<String, Box<dyn Error>> {
        let cipher = Eax::<Aes256>::new_from_slice(&self.key)
            .map_err(|e| format!("cipher init: {:?}", e))?;
        let nonce = Eax::<Aes256>::generate_nonce(&mut OsRng);
        let mut buffer = encode(raw, self.encoding)?;
        let tag = cipher
            .encrypt_in_place_detached(&nonce, b"", &mut buffer)
            .map_err(|e| format!("encrypt error: {:?}", e))?;
        Ok(format!(
            "{}\\{}\\{}",
            hex_encode(&nonce),
            hex_encode(tag.as_slice()),
            hex_encode(&buffer)
        ))
    }

    pub fn decrypt(&self, encrypt: &str) -> Result<String, Box<dyn Error>> {
        let mut parts = encrypt.split('\\');
        let nonce = parts
            .next()
            .ok_or("Encryption is corrupted: missing nonce")?;
        let tag = parts.next().ok_or("Encryption is corrupted: missing tag")?;
        let body = parts
            .next()
            .ok_or("Encryption is corrupted: missing cipher")?;

        let nonce = hex_decode(nonce)?;
        let tag = hex_decode(tag)?;
        if parts.next().is_some() || nonce.len() != 16 || tag.len() != 16 {
            return Err("Invalid AES-EAX nonce, tag or field count".into());
        }
        let mut data = hex_decode(body)?;
        let cipher = Eax::<Aes256>::new_from_slice(&self.key)
            .map_err(|e| format!("cipher init: {:?}", e))?;
        cipher
            .decrypt_in_place_detached(
                nonce.as_slice().into(),
                b"",
                &mut data,
                tag.as_slice().into(),
            )
            .map_err(|e| format!("decrypt error: {:?}", e))?;
        Ok(decode(&data, self.encoding)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_round_trip() {
        let key = Eax::<Aes256>::generate_key(&mut OsRng).to_vec();
        let crypto = Crypto::new(key, encoding_rs::UTF_8);
        let plain = "secret-text";
        let enc = crypto.encrypt(plain).unwrap();
        let dec = crypto.decrypt(&enc).unwrap();
        assert_eq!(dec, plain);
        assert!(crypto.decrypt(r"00\00\00").is_err());
        assert!(crypto.decrypt(&format!("{enc}\\extra")).is_err());
    }
}
