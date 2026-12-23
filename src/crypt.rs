use crate::state::Home;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};
use std::convert::TryFrom;
use std::fs;

pub fn enable(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot encrypt the vault".into());
    }
    let pass = read_passphrase_for(home)?;
    let salt = random_bytes(16);
    let key = derive(&pass, &salt);
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(&home.secrets_dir().join("crypt.salt"), &hex::encode(&salt))
        .map_err(|err| err.to_string())?;
    let check = seal(&key, b"useless-crypt-ok")?;
    crate::state::write_private(&home.secrets_dir().join("crypt.check"), &hex::encode(check))
        .map_err(|err| err.to_string())?;
    let db = home.mind_dir().join("agent.db");
    if !db.exists() {
        let _ = crate::store::open(home);
    } else if let Ok(conn) = crate::store::open(home) {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    encrypt_file(home, &db, &key)?;
    let _ = fs::remove_file(&db);
    let _ = fs::remove_file(db.with_extension("db-wal"));
    let _ = fs::remove_file(db.with_extension("db-shm"));
    fs::write(home.root.join("crypt.on"), b"1\n").map_err(|err| err.to_string())?;
    Ok("vault encryption is on".into())
}

pub fn locked(home: &Home) -> bool {
    home.root.join("crypt.on").exists() && !home.mind_dir().join("agent.db").exists()
}

pub fn status(home: &Home) -> Result<String, String> {
    if home.root.join("crypt.on").exists() {
        Ok("vault encryption is on".into())
    } else {
        Ok("vault encryption is off".into())
    }
}

pub fn unlock(home: &Home) -> Result<String, String> {
    if !home.root.join("crypt.on").exists() {
        return Ok("vault encryption is off".into());
    }
    let pass = read_passphrase_for(home)?;
    let salt = hex::decode(
        fs::read_to_string(home.secrets_dir().join("crypt.salt"))
            .map_err(|err| err.to_string())?
            .trim(),
    )
    .map_err(|err| err.to_string())?;
    let key = derive(&pass, &salt);
    let check = hex::decode(
        fs::read_to_string(home.secrets_dir().join("crypt.check"))
            .map_err(|err| err.to_string())?
            .trim(),
    )
    .map_err(|err| err.to_string())?;
    let plain = open_sealed(&key, &check)?;
    if plain != b"useless-crypt-ok" {
        return Err("passphrase is wrong".into());
    }
    decrypt_file(home, &sealed_path(&home.mind_dir().join("agent.db")), &key)?;
    Ok("vault unlocked".into())
}

fn sealed_path(path: &std::path::Path) -> std::path::PathBuf {
    path.with_extension("db.sealed")
}

fn encrypt_file(home: &Home, path: &std::path::Path, key: &[u8; 32]) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let plain = fs::read(path).map_err(|err| err.to_string())?;
    let sealed = seal(key, &plain)?;
    fs::write(path.with_extension("db.sealed"), hex::encode(sealed))
        .map_err(|err| err.to_string())?;
    let _ = home;
    Ok(())
}

fn read_passphrase_for(home: &Home) -> Result<String, String> {
    if let Ok(value) = std::env::var("USELESS_VAULT_PASSPHRASE") {
        if !value.trim().is_empty() {
            return Ok(value);
        }
    }
    if let Ok(value) = fs::read_to_string(home.secrets_dir().join("vault.key")) {
        if !value.trim().is_empty() {
            return Ok(value.trim().to_string());
        }
    }
    Err("set USELESS_VAULT_PASSPHRASE or store the vault passphrase with secret.ask".into())
}

fn decrypt_file(home: &Home, sealed_path: &std::path::Path, key: &[u8; 32]) -> Result<(), String> {
    if !sealed_path.exists() {
        return Ok(());
    }
    let raw = hex::decode(
        fs::read_to_string(sealed_path)
            .map_err(|err| err.to_string())?
            .trim(),
    )
    .map_err(|err| err.to_string())?;
    let plain = open_sealed(key, &raw)?;
    fs::write(home.mind_dir().join("agent.db"), plain).map_err(|err| err.to_string())?;
    Ok(())
}

fn seal(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>, String> {
    let cipher_key = Key::try_from(key.as_slice()).map_err(|_| "bad key".to_string())?;
    let cipher = ChaCha20Poly1305::new(&cipher_key);
    let nonce_bytes = random_bytes(12);
    let nonce = Nonce::try_from(nonce_bytes.as_slice()).map_err(|_| "bad nonce".to_string())?;
    let mut out = nonce_bytes;
    out.extend(
        cipher
            .encrypt(&nonce, plain)
            .map_err(|_| "encrypt failed".to_string())?,
    );
    Ok(out)
}

fn open_sealed(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 12 {
        return Err("ciphertext is too short".into());
    }
    let cipher_key = Key::try_from(key.as_slice()).map_err(|_| "bad key".to_string())?;
    let cipher = ChaCha20Poly1305::new(&cipher_key);
    let nonce = Nonce::try_from(&sealed[..12]).map_err(|_| "bad nonce".to_string())?;
    cipher
        .decrypt(&nonce, &sealed[12..])
        .map_err(|_| "decrypt failed".to_string())
}

fn derive(pass: &str, salt: &[u8]) -> [u8; 32] {
    let mut block = {
        let mut hasher = Sha256::new();
        hasher.update(salt);
        hasher.update(pass.as_bytes());
        hasher.finalize()
    };
    for _ in 0..20_000 {
        let mut hasher = Sha256::new();
        hasher.update(block);
        hasher.update(salt);
        hasher.update(pass.as_bytes());
        block = hasher.finalize();
    }
    block.into()
}

fn random_bytes(len: usize) -> Vec<u8> {
    (0..len).map(|_| rand::random::<u8>()).collect()
}

pub fn boot_unlock(home: &Home) -> Result<(), String> {
    if !home.root.join("crypt.on").exists() {
        return Ok(());
    }
    if home.mind_dir().join("agent.db").exists() {
        return Ok(());
    }
    match unlock(home) {
        Ok(_) => Ok(()),
        Err(_) => Err("vault is locked. Unlock it before memory work.".into()),
    }
}
