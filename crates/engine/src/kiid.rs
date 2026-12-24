// Port of KiCad 10.0.8 common/kiid.cpp.

use std::cell::Cell;
use std::fmt;
use std::hash::{BuildHasher, Hasher, RandomState};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Kiid(pub [u8; 16]);

thread_local! {
    static SCENE_ID: Cell<Option<u64>> = const { Cell::new(None) };
}

pub fn with_scene_ids<T>(run: impl FnOnce() -> T) -> T {
    struct Restore(Option<u64>);

    impl Drop for Restore {
        fn drop(&mut self) {
            SCENE_ID.set(self.0);
        }
    }

    let _restore = Restore(SCENE_ID.replace(Some(0)));
    run()
}

impl Kiid {
    pub const NIL: Kiid = Kiid([0; 16]);

    pub fn random() -> Kiid {
        if let Some(index) = SCENE_ID.get() {
            SCENE_ID.set(Some(index + 1));
            return Self::from_name(&format!("kelvin.scene.{index}"));
        }
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&RandomState::new().build_hasher().finish().to_le_bytes());
        bytes[8..].copy_from_slice(&RandomState::new().build_hasher().finish().to_le_bytes());
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Kiid(bytes)
    }

    pub fn parse(text: &str) -> Option<Kiid> {
        let is_hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
        if !text.is_empty() && text.len() <= 8 && is_hex(text) {
            let mut bytes = [0u8; 16];
            let padded = format!("{text:0>8}");
            for i in 0..4 {
                bytes[12 + i] = u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).expect("hex digits");
            }
            return Some(Kiid(bytes));
        }
        let hex: String = text.chars().filter(|c| *c != '-').collect();
        let hyphens_in_place = text.len() == 32 || (text.len() == 36 && [8, 13, 18, 23].iter().all(|i| text.as_bytes()[*i] == b'-'));
        if hex.len() != 32 || !is_hex(&hex) || !hyphens_in_place {
            return None;
        }
        let mut bytes = [0u8; 16];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex digits");
        }
        Some(Kiid(bytes))
    }

    pub fn as_legacy_timestamp(&self) -> u32 {
        u32::from_be_bytes([self.0[12], self.0[13], self.0[14], self.0[15]])
    }

    pub fn increment(&mut self) {
        for byte in self.0.iter_mut().rev() {
            *byte = byte.wrapping_add(1);
            if *byte != 0 {
                break;
            }
        }
    }

    pub fn combine(first: &Kiid, second: &Kiid) -> Kiid {
        Kiid(std::array::from_fn(|i| first.0[i] ^ second.0[i]))
    }

    pub fn from_name(name: &str) -> Kiid {
        let namespace = Kiid::parse("8b8b58e2-3d21-4a24-9dcf-42e0f14001a2").expect("a valid namespace");
        let mut data = namespace.0.to_vec();
        data.extend_from_slice(name.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&sha1(&data)[..16]);
        bytes[6] = (bytes[6] & 0x0f) | 0x50;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Kiid(bytes)
    }
}

pub(crate) fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a82_7999),
                20..40 => (b ^ c ^ d, 0x6ed9_eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, temp);
        }
        for (state, value) in h.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(value);
        }
    }
    let mut out = [0u8; 20];
    for (chunk, state) in out.chunks_mut(4).zip(h) {
        chunk.copy_from_slice(&state.to_be_bytes());
    }
    out
}

impl fmt::Display for Kiid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut text = [0u8; 36];
        let mut at = 0;
        for (i, byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                text[at] = b'-';
                at += 1;
            }
            text[at] = HEX[usize::from(byte >> 4)];
            text[at + 1] = HEX[usize::from(byte & 15)];
            at += 2;
        }
        f.write_str(std::str::from_utf8(&text).expect("hexadecimal digits and dashes are ASCII"))
    }
}

impl serde::Serialize for Kiid {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl fmt::Debug for Kiid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Kiid({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_uuids_and_legacy_timestamps() {
        let text = "a1b2c3d4-e5f6-4789-8abc-def012345678";
        assert_eq!(Kiid::parse(text).unwrap().to_string(), text);
        assert_eq!(Kiid::parse("5F0A1B2C").unwrap().to_string(), "00000000-0000-0000-0000-00005f0a1b2c");
        assert_eq!(Kiid::parse("1B2C").unwrap().as_legacy_timestamp(), 0x1b2c);
        assert_eq!(Kiid::parse("not-a-uuid"), None);
        assert_ne!(Kiid::random(), Kiid::random());
    }

    #[test]
    fn sha1_and_name_uuids() {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let id = Kiid::from_name("/a");
        assert_eq!(id, Kiid::from_name("/a"));
        assert_eq!(id.0[6] >> 4, 5);
    }
}
