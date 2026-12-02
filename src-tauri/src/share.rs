//! Share codes: a compact, copy-pasteable list of CurseForge addon ids, so friends can
//! see each other's addons and pick which to install. No server involved.
//!
//! Layout before encoding: `[format version][flavor varint][count varint][sorted id
//! deltas as varints][2-byte checksum]`, then base64url with a `TUX1.` prefix. Delta
//! encoding keeps 30-40 addons to roughly 100-150 characters.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::error::{Error, Result};

const PREFIX: &str = "TUX1.";
const FORMAT_VERSION: u8 = 1;
/// Guards against pasting someone's addon list for half the Internet.
const MAX_ADDONS: u64 = 1000;

#[derive(Debug, PartialEq)]
pub struct ShareList {
    /// CurseForge game version type the sharer uses, if they picked one.
    pub game_version_type_id: Option<i64>,
    pub mod_ids: Vec<i64>,
}

fn push_varint(out: &mut Vec<u8>, mut n: u64) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut n: u64 = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        n |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

/// FNV-1a folded to 16 bits; catches codes that got truncated or mangled in chat.
fn checksum(bytes: &[u8]) -> [u8; 2] {
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h = (h ^ u32::from(*b)).wrapping_mul(0x0100_0193);
    }
    (((h >> 16) ^ h) as u16).to_le_bytes()
}

pub fn encode(list: &ShareList) -> String {
    let mut ids: Vec<u64> = list.mod_ids.iter().filter(|&&id| id > 0).map(|&id| id as u64).collect();
    ids.sort_unstable();
    ids.dedup();

    let mut bytes = vec![FORMAT_VERSION];
    push_varint(&mut bytes, list.game_version_type_id.filter(|&id| id > 0).unwrap_or(0) as u64);
    push_varint(&mut bytes, ids.len() as u64);
    let mut prev = 0;
    for id in ids {
        push_varint(&mut bytes, id - prev);
        prev = id;
    }
    let sum = checksum(&bytes);
    bytes.extend_from_slice(&sum);
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

pub fn decode(code: &str) -> Result<ShareList> {
    let invalid = || Error::msg("That doesn't look like a complete Tuxpack share code. Check it was copied in full.");
    // Chat apps like to wrap long lines and add spaces.
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let body = code.strip_prefix(PREFIX).ok_or_else(invalid)?;
    let bytes = URL_SAFE_NO_PAD.decode(body).map_err(|_| invalid())?;
    if bytes.len() < 3 {
        return Err(invalid());
    }
    let (data, sum) = bytes.split_at(bytes.len() - 2);
    if checksum(data) != sum {
        return Err(invalid());
    }
    if data[0] != FORMAT_VERSION {
        return Err(Error::msg("This share code is from a newer version of Tuxpack. Update to read it."));
    }

    let mut pos = 1;
    let flavor = read_varint(data, &mut pos).ok_or_else(invalid)?;
    let count = read_varint(data, &mut pos).ok_or_else(invalid)?;
    if count > MAX_ADDONS {
        return Err(invalid());
    }
    let mut mod_ids = Vec::with_capacity(count as usize);
    let mut prev: u64 = 0;
    for _ in 0..count {
        prev = prev.checked_add(read_varint(data, &mut pos).ok_or_else(invalid)?).ok_or_else(invalid)?;
        mod_ids.push(i64::try_from(prev).map_err(|_| invalid())?);
    }
    if pos != data.len() {
        return Err(invalid());
    }
    Ok(ShareList { game_version_type_id: (flavor > 0).then_some(flavor as i64), mod_ids })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_stays_short() {
        // The 34 projects identified in a real WoW Forever install.
        let mod_ids = vec![
            1739587, 1726774, 6124, 914482, 1714635, 282870, 989270, 1723093, 1708816, 1713547, 334918, 1817656,
            1710286, 1705364, 1733610, 1731901, 1782527, 1714201, 1735937, 1709717, 334372, 1696795, 486246, 84208,
            1708599, 1778423, 1705762, 1700375, 1660196, 1660197, 988370, 1709766, 1836384, 486717,
        ];
        let list = ShareList { game_version_type_id: Some(88568), mod_ids: mod_ids.clone() };
        let code = encode(&list);
        assert!(code.len() < 160, "{} chars: {code}", code.len());

        let decoded = decode(&format!("  {}\n{} ", &code[..40], &code[40..])).unwrap();
        let mut sorted = mod_ids;
        sorted.sort_unstable();
        assert_eq!(decoded, ShareList { game_version_type_id: Some(88568), mod_ids: sorted });
    }

    #[test]
    fn rejects_damaged_codes() {
        let code = encode(&ShareList { game_version_type_id: None, mod_ids: vec![334372, 6124] });
        assert!(decode(&code).is_ok());
        assert!(decode(&code[..code.len() - 3]).is_err());
        assert!(decode(&code.replace("TUX1.", "")).is_err());
        let mut flipped = code.clone().into_bytes();
        let last = flipped.len() - 5;
        flipped[last] = if flipped[last] == b'A' { b'B' } else { b'A' };
        assert!(decode(std::str::from_utf8(&flipped).unwrap()).is_err());
        assert!(decode("hello").is_err());
    }
}
