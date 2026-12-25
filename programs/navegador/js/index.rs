//! Uma tabela de dispersão que só guarda onde as coisas estão: quem as tem numa lista dá os
//! números e sabe compará-las.

use alloc::vec::Vec;

/// Um lugar vazio.
const FREE: u32 = u32::MAX;

#[derive(Default)]
pub struct Index {
    buckets: Vec<u32>,
    used: usize,
}

/// Espalha os bits: números seguidos não devem ficar todos juntos.
pub fn scramble(value: u64) -> u32 {
    (value.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as u32
}

impl Index {
    pub fn find(&self, hash: u32, mut is_it: impl FnMut(usize) -> bool) -> Option<usize> {
        let mask = self.buckets.len().checked_sub(1)?;
        let mut at = scramble(hash.into()) as usize & mask;
        loop {
            match self.buckets[at] {
                FREE => return None,
                place if is_it(place as usize) => return Some(place as usize),
                _ => at = (at + 1) & mask,
            }
        }
    }

    /// Falso se estiver cheia de mais: é preciso fazê-la outra vez com `rebuild`.
    pub fn insert(&mut self, hash: u32, place: usize) -> bool {
        if (self.used + 1) * 4 > self.buckets.len() * 3 {
            return false;
        }
        let mask = self.buckets.len() - 1;
        let mut at = scramble(hash.into()) as usize & mask;
        while self.buckets[at] != FREE {
            at = (at + 1) & mask;
        }
        self.buckets[at] = place as u32;
        self.used += 1;
        true
    }

    /// Começa de novo, com lugar para o dobro destas coisas.
    pub fn rebuild(&mut self, count: usize, all: impl Iterator<Item = (u32, usize)>) {
        self.buckets.clear();
        self.buckets.resize((count * 2 + 8).next_power_of_two(), FREE);
        self.used = 0;
        for (hash, place) in all {
            self.insert(hash, place);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
