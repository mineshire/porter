use hmac::{Hmac, Mac};
use sha2::Sha256;

type Signer = Hmac<Sha256>;

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::getrandom(&mut bytes).expect("system random source");
    bytes
}

fn signer(secret: &[u8], nonce: &[u8], kind: u8) -> Signer {
    let mut mac = Signer::new_from_slice(secret).expect("hmac accepts any key length");
    mac.update(nonce);
    mac.update(&[kind]);
    mac
}

pub fn sign(secret: &[u8], nonce: &[u8], kind: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&signer(secret, nonce, kind).finalize().into_bytes());
    out
}

pub fn verify(secret: &[u8], nonce: &[u8], kind: u8, tag: &[u8]) -> bool {
    signer(secret, nonce, kind).verify_slice(tag).is_ok()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

pub fn new_token() -> (String, String) {
    (hex(&random::<4>()), hex(&random::<32>()))
}

pub fn split(token: &str) -> Option<(String, Vec<u8>)> {
    let (id, secret) = token.trim().split_once('.')?;
    if id.len() != 8 || unhex(id).is_none() {
        return None;
    }
    let secret = unhex(secret)?;
    (secret.len() == 32).then(|| (id.to_string(), secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_only_matches_its_own_secret_nonce_and_kind() {
        let nonce = random::<32>();
        let tag = sign(b"secret", &nonce, 1);
        assert!(verify(b"secret", &nonce, 1, &tag));
        assert!(!verify(b"other", &nonce, 1, &tag));
        assert!(!verify(b"secret", &nonce, 2, &tag));
        assert!(!verify(b"secret", &random::<32>(), 1, &tag));
    }

    #[test]
    fn a_new_token_splits_back_into_its_parts() {
        let (id, secret) = new_token();
        let (read_id, read_secret) = split(&format!("{id}.{secret}")).unwrap();
        assert_eq!(read_id, id);
        assert_eq!(hex(&read_secret), secret);
        assert!(split("short.abcd").is_none());
        assert!(split(&id).is_none());
    }
}
