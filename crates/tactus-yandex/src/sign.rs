use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

pub(crate) const DESKTOP_CLIENT: &str = "YandexMusicDesktopAppWindows/5.95.0";
const DESKTOP_KEY: &[u8] = b"kzqU4XhfCaY6B6JTHODeq5";
const ANDROID_KEY: &[u8] = b"p93jhgh689SBReK6ghtw62";
const LINK_SALT: &str = "XGRlBW9FXlekgbPrRHuSiA";
const BLOCK: usize = 64;

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0_u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.map(|key_byte| key_byte ^ byte);
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

pub(crate) fn file_info(timestamp: i64, track_id: &str, quality: &str, codecs: &[&str], transport: &str) -> String {
    let message = format!("{timestamp}{track_id}{quality}{}{transport}", codecs.concat());
    let mut sign = STANDARD.encode(hmac_sha256(DESKTOP_KEY, message.as_bytes()));
    sign.pop();
    sign
}

pub(crate) fn track(timestamp: i64, track_id: &str) -> String {
    let numeric = track_id.split_once(':').map_or(track_id, |(id, _)| id);
    STANDARD.encode(hmac_sha256(ANDROID_KEY, format!("{numeric}{timestamp}").as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn device(token: &str) -> String {
    let digest = hex(&Sha256::digest(token.as_bytes()));
    format!(
        "os=Windows; os_version=10; manufacturer=Tactus; model=Tactus; clid=; device_id={}; uuid={}",
        &digest[..16],
        &digest[16..48]
    )
}

pub(crate) fn random_uuid() -> String {
    use std::hash::{BuildHasher, RandomState};
    let random = RandomState::new();
    let (high, low) = (random.hash_one(1_u8), random.hash_one(2_u8));
    let high = (high & !0xf000) | 0x4000;
    let low = (low & !(0xc0 << 56)) | (0x80 << 56);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xffff,
        high & 0xffff,
        low >> 48,
        low & 0xffff_ffff_ffff
    )
}

pub(crate) fn direct_link(host: &str, path: &str, ts: &str, secret: &str) -> String {
    let relative = path.strip_prefix('/').unwrap_or(path);
    let digest = md5::compute(format!("{LINK_SALT}{relative}{secret}"));
    format!("https://{host}/get-mp3/{digest:x}/{ts}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        let key = [0x0b_u8; 20];
        let expected = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
        let hex: String = hmac_sha256(&key, b"Hi There").iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, expected);
    }

    #[test]
    fn long_keys_are_hashed_first() {
        let key = [0xaa_u8; 131];
        let message = b"Test Using Larger Than Block-Size Key - Hash Key First";
        let expected = "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54";
        let hex: String = hmac_sha256(&key, message).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, expected);
    }

    #[test]
    fn file_info_sign_drops_the_padding_character() {
        let sign = file_info(1_700_000_000, "1710808", "lossless", &["flac", "mp3"], "raw");
        assert_eq!(sign.len(), 43);
    }

    #[test]
    fn track_sign_uses_the_numeric_id() {
        assert_eq!(track(1, "42:7"), track(1, "42"));
    }

    #[test]
    fn device_ids_are_stable_per_account() {
        assert_eq!(device("a"), device("a"));
        assert_ne!(device("a"), device("b"));
        assert!(!device("a").contains("uuid=tactus"));
    }

    #[test]
    fn random_uuids_are_version_4() {
        let uuid = random_uuid();
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");
        assert!(matches!(&uuid[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(uuid, random_uuid());
    }

    #[test]
    fn direct_link_signs_the_path_without_its_slash() {
        let link = direct_link("s1.storage", "/a/b", "ts1", "secret");
        let digest = md5::compute(format!("{LINK_SALT}a/bsecret"));
        assert_eq!(link, format!("https://s1.storage/get-mp3/{digest:x}/ts1/a/b"));
    }
}
