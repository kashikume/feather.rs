//! A fast hasher for the engine's per-frame maps, whose keys are small integers or short byte
//! strings made by the engine itself: SipHash, the standard library's default, resists keys
//! chosen by an attacker, which these are not, and costs several times more.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Mixes the key a word at a time (the multiply-and-rotate step of rustc's FxHasher).
#[derive(Clone, Copy, Default)]
pub struct FastHasher(u64);

const K: u64 = 0x517c_c1b7_2722_0a95;

impl FastHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for word in &mut words {
            self.add(u64::from_le_bytes(word.try_into().unwrap()));
        }
        let rest = words.remainder();
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(last) ^ ((rest.len() as u64) << 56));
        }
    }

    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }

    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }

    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A `HashMap` with `FastHasher`.
pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_apart() {
        let mut map = FastMap::default();
        for shader in 0..20usize {
            for block in 0..4usize {
                map.insert((shader, block, Some(block * 7)), shader * 4 + block);
            }
        }
        assert_eq!(map.len(), 80);
        assert_eq!(map[&(5, 2, Some(14))], 22);

        let mut bytes: FastMap<Vec<u8>, u32> = FastMap::default();
        bytes.insert(vec![1, 2, 3], 1);
        bytes.insert(vec![1, 2, 3, 0], 2);
        bytes.insert(vec![0; 16], 3);
        bytes.insert(vec![0; 17], 4);
        assert_eq!(bytes.len(), 4);
        assert_eq!(bytes.get([1u8, 2, 3].as_slice()), Some(&1));
    }
}
