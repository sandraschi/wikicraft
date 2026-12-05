//! Keys: one `age` post-quantum identity per member, stored wrapped under the
//! member's passphrase (scrypt). Encryption helpers for many recipients.

use crate::error::DocsError;
use age::secrecy::{ExposeSecret, SecretString};
use std::io::{Read, Write};

/// Read a passphrase (for comparing and length checks in front ends).
pub fn expose(s: &SecretString) -> &str {
    s.expose_secret()
}

/// scrypt cost. `None` uses age's default (about 2 s on Goliath, measured in D0).
/// Tests pass a low value so they stay fast.
#[derive(Debug, Clone, Copy, Default)]
pub struct KdfCost(pub Option<u8>);

pub fn wrap_identity(
    identity: &age::pq::Identity,
    passphrase: &SecretString,
    cost: KdfCost,
) -> Result<Vec<u8>, DocsError> {
    let mut recipient = age::scrypt::Recipient::new(passphrase.clone());
    if let Some(log_n) = cost.0 {
        recipient.set_work_factor(log_n);
    }
    let text = identity.to_string();
    Ok(age::encrypt(&recipient, text.expose_secret().as_bytes())?)
}

pub fn unwrap_identity(
    wrapped: &[u8],
    passphrase: &SecretString,
) -> Result<age::pq::Identity, DocsError> {
    let id = age::scrypt::Identity::new(passphrase.clone());
    let plain = age::decrypt(&id, wrapped).map_err(|_| DocsError::WrongPassphrase)?;
    let text = std::str::from_utf8(&plain).map_err(|_| DocsError::Decrypt)?;
    parse_identity(text).map_err(|_| DocsError::Decrypt)
}

pub fn parse_identity(text: &str) -> Result<age::pq::Identity, DocsError> {
    text.trim()
        .parse::<age::pq::Identity>()
        .map_err(|_| DocsError::WrongRecoveryKey)
}

pub fn parse_recipient(text: &str) -> Result<age::pq::Recipient, DocsError> {
    text.trim()
        .parse::<age::pq::Recipient>()
        .map_err(|_| DocsError::Config("a member's public key is invalid".into()))
}

/// Encrypt to every recipient at once.
pub fn encrypt_to(recipients: &[age::pq::Recipient], data: &[u8]) -> Result<Vec<u8>, DocsError> {
    if recipients.is_empty() {
        return Err(DocsError::Config("the space has no members".into()));
    }
    let enc = age::Encryptor::with_recipients(recipients.iter().map(|r| r as &dyn age::Recipient))?;
    let mut out = Vec::with_capacity(data.len() + 4096);
    let mut w = enc.wrap_output(&mut out)?;
    w.write_all(data)?;
    w.finish()?;
    Ok(out)
}

pub fn decrypt_with(identity: &age::pq::Identity, data: &[u8]) -> Result<Vec<u8>, DocsError> {
    let dec = age::Decryptor::new(data)?;
    let mut r = dec.decrypt(std::iter::once(identity as &dyn age::Identity))?;
    let mut out = Vec::new();
    r.read_to_end(&mut out).map_err(|_| DocsError::Decrypt)?;
    Ok(out)
}
