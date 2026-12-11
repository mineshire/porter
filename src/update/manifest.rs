use ed25519_compact::{PublicKey, Signature};
use serde::Deserialize;
use std::collections::HashMap;

pub const PUBLIC_KEY: &str = "a34ee6cda5c0217793dac96fb7ab2cc17e8bce79601125c346f5b57b30beae69";

#[derive(Deserialize, Debug)]
pub struct Manifest {
    pub product: String,
    pub version: String,
    pub files: HashMap<String, Entry>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub sha256: String,
    pub signature: String,
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_str(text).map_err(|e| format!("the update list can't be read: {e}"))?;
    if manifest.product != "porter" {
        return Err("the update list is not Porter's".into());
    }
    if version(&manifest.version).is_none() {
        return Err(format!("the update list names an odd version: {}", manifest.version));
    }
    Ok(manifest)
}

pub fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim_start_matches('P').split('.').map(|p| p.parse::<u64>().ok());
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

pub fn newer(candidate: &str, current: &str) -> bool {
    match (version(candidate), version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn message(version: &str, arch: &str, sha256: &str) -> String {
    format!("porter {version} {arch} {sha256}")
}

pub fn verify(key_hex: &str, version: &str, arch: &str, sha256: &str, signature_hex: &str) -> Result<(), String> {
    let key = hex(key_hex).and_then(|b| PublicKey::from_slice(&b).ok()).ok_or("Porter's update key is damaged")?;
    let signature = hex(signature_hex)
        .and_then(|b| Signature::from_slice(&b).ok())
        .ok_or("the update's signature can't be read")?;
    key.verify(message(version, arch, sha256).as_bytes(), &signature)
        .map_err(|_| "the update's signature doesn't match; it was not installed".to_string())
}

pub fn hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_compact::{KeyPair, Seed};

    #[test]
    fn compares_calendar_versions() {
        assert!(newer("26.1212.2", "26.1212.1"));
        assert!(newer("26.1213.1", "26.1212.9"));
        assert!(newer("27.105.1", "26.1231.4"));
        assert!(newer("P26.1212.2", "26.1212.1"));
        assert!(!newer("26.1212.1", "26.1212.1"));
        assert!(!newer("26.1211.5", "26.1212.1"));
        assert!(!newer("latest", "26.1212.1"));
        assert!(version("26.1212").is_none());
        assert!(version("26.1212.1.4").is_none());
    }

    #[test]
    fn accepts_only_a_matching_signature() {
        let pair = KeyPair::from_seed(Seed::new([7; 32]));
        let key = to_hex(pair.pk.as_ref());
        let sha = "ab".repeat(32);
        let signature = to_hex(pair.sk.sign(message("26.1212.2", "x86_64", &sha), None).as_ref());
        assert!(verify(&key, "26.1212.2", "x86_64", &sha, &signature).is_ok());
        assert!(verify(&key, "26.1212.3", "x86_64", &sha, &signature).is_err());
        assert!(verify(&key, "26.1212.2", "aarch64", &sha, &signature).is_err());
        assert!(verify(&key, "26.1212.2", "x86_64", &"cd".repeat(32), &signature).is_err());
        assert!(verify(PUBLIC_KEY, "26.1212.2", "x86_64", &sha, &signature).is_err());
    }

    #[test]
    fn refuses_another_product() {
        assert!(parse(r#"{"product":"other","version":"26.1212.2","files":{}}"#).is_err());
        assert!(parse(r#"{"product":"porter","version":"26.1212.2","files":{}}"#).is_ok());
    }
}
