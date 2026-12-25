//! AES-128-GCM: outra forma de cifrar e marcar, para os sites que não sabem ChaCha20
//! (NIST SP 800-38D). As contas estão em `aes.s`, com instruções próprias para isto,
//! que nem todos os processadores têm.

use super::same;

pub const TAG: usize = 16;

pub struct Key {
    rounds: [u8; 176],
    /// O número por que se multiplica para fazer a marca.
    h: [u8; 16],
}

#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    fn aes_expand(key: *const u8, rounds: *mut u8);
    fn aes_counter(rounds: *const u8, counter: *mut u8, data: *mut u8, len: usize);
    fn ghash(sum: *mut u8, h: *const u8, data: *const u8, blocks: usize);
}

/// Se este processador tem as instruções.
#[cfg(target_arch = "aarch64")]
pub fn is_available() -> bool {
    let features: u64;
    unsafe { core::arch::asm!("mrs {}, id_aa64isar0_el1", out(reg) features, options(nomem, nostack)) };
    features >> 4 & 0xf >= 2
}

// No computador dos testes não há `aes.s`; quem a experimenta é `smoke_network.py`.
#[cfg(not(target_arch = "aarch64"))]
pub fn is_available() -> bool {
    false
}
#[cfg(not(target_arch = "aarch64"))]
unsafe fn aes_expand(_: *const u8, _: *mut u8) {}
#[cfg(not(target_arch = "aarch64"))]
unsafe fn aes_counter(_: *const u8, _: *mut u8, _: *mut u8, _: usize) {}
#[cfg(not(target_arch = "aarch64"))]
unsafe fn ghash(_: *mut u8, _: *const u8, _: *const u8, _: usize) {}

impl Key {
    pub fn new(key: &[u8; 16]) -> Self {
        let mut new = Self { rounds: [0; 176], h: [0; 16] };
        unsafe { aes_expand(key.as_ptr(), new.rounds.as_mut_ptr()) };
        let mut h = [0; 16];
        new.count(&mut [0; 16], &mut h);
        new.h = h;
        new
    }

    /// Cifra e decifra, que é a mesma coisa.
    fn count(&self, counter: &mut [u8; 16], data: &mut [u8]) {
        unsafe { aes_counter(self.rounds.as_ptr(), counter.as_mut_ptr(), data.as_mut_ptr(), data.len()) };
    }

    /// Junta dados à soma, completados com zeros até um múltiplo de 16.
    fn add(&self, sum: &mut [u8; 16], data: &[u8]) {
        let (blocks, rest) = data.split_at(data.len() / 16 * 16);
        unsafe { ghash(sum.as_mut_ptr(), self.h.as_ptr(), blocks.as_ptr(), blocks.len() / 16) };
        if !rest.is_empty() {
            let mut last = [0; 16];
            last[..rest.len()].copy_from_slice(rest);
            unsafe { ghash(sum.as_mut_ptr(), self.h.as_ptr(), last.as_ptr(), 1) };
        }
    }

    fn tag(&self, nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> [u8; TAG] {
        let mut sum = [0; 16];
        self.add(&mut sum, extra);
        self.add(&mut sum, data);
        let mut lengths = [0; 16];
        lengths[..8].copy_from_slice(&(extra.len() as u64 * 8).to_be_bytes());
        lengths[8..].copy_from_slice(&(data.len() as u64 * 8).to_be_bytes());
        self.add(&mut sum, &lengths);
        self.count(&mut counter(nonce, 1), &mut sum);
        sum
    }

    /// Cifra `data` no sítio. A marca confirma também `extra`, que vai às claras.
    pub fn seal(&self, nonce: &[u8; 12], extra: &[u8], data: &mut [u8]) -> [u8; TAG] {
        self.count(&mut counter(nonce, 2), data);
        self.tag(nonce, extra, data)
    }

    /// Decifra no sítio. Falso, e sem mexer em nada, se a marca não bater certo.
    #[must_use]
    pub fn open(&self, nonce: &[u8; 12], extra: &[u8], data: &mut [u8], mark: &[u8]) -> bool {
        let good = same(&self.tag(nonce, extra, data), mark);
        if good {
            self.count(&mut counter(nonce, 2), data);
        }
        good
    }
}

fn counter(nonce: &[u8; 12], start: u8) -> [u8; 16] {
    let mut counter = [0; 16];
    counter[..12].copy_from_slice(nonce);
    counter[15] = start;
    counter
}
