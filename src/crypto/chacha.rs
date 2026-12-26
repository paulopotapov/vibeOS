//! ChaCha20-Poly1305: cifra e junta uma marca que mostra se alguém mexeu (RFC 8439).

use super::same;

pub const TAG: usize = 16;

fn quarter(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    for (left, right) in [(16, 12), (8, 7)] {
        state[a] = state[a].wrapping_add(state[b]);
        state[d] = (state[d] ^ state[a]).rotate_left(left);
        state[c] = state[c].wrapping_add(state[d]);
        state[b] = (state[b] ^ state[c]).rotate_left(right);
    }
}

pub fn block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let word = |bytes: &[u8]| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let mut start = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574, 0, 0, 0, 0, 0, 0, 0, 0, counter, 0, 0, 0];
    for i in 0..8 {
        start[4 + i] = word(&key[4 * i..]);
    }
    for i in 0..3 {
        start[13 + i] = word(&nonce[4 * i..]);
    }
    let mut state = start;
    for _ in 0..10 {
        for i in 0..4 {
            quarter(&mut state, i, 4 + i, 8 + i, 12 + i);
        }
        for i in 0..4 {
            quarter(&mut state, i, 4 + (i + 1) % 4, 8 + (i + 2) % 4, 12 + (i + 3) % 4);
        }
    }
    let mut out = [0; 64];
    for (i, bytes) in out.chunks_exact_mut(4).enumerate() {
        bytes.copy_from_slice(&state[i].wrapping_add(start[i]).to_le_bytes());
    }
    out
}

/// Cifrar e decifrar é a mesma coisa.
fn stream(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    for (index, part) in data.chunks_mut(64).enumerate() {
        let mask = block(key, index as u32 + 1, nonce);
        part.iter_mut().zip(mask).for_each(|(byte, mask)| *byte ^= mask);
    }
}

/// A marca é uma conta em blocos de 16 bytes, módulo 2^130 - 5. Os números andam em
/// cinco pedaços de 26 bits.
struct Poly1305 {
    r: [u64; 5],
    h: [u64; 5],
    pad: u128,
}

const MASK: u64 = (1 << 26) - 1;

fn split(value: u128, high: u64) -> [u64; 5] {
    let part = |shift: u32| (value >> shift) as u64 & MASK;
    [part(0), part(26), part(52), part(78), part(104) | high << 24]
}

impl Poly1305 {
    fn new(key: &[u8]) -> Self {
        let half = |at: usize| u128::from_le_bytes(core::array::from_fn(|index| key[at + index]));
        Self { r: split(half(0) & 0x0ffffffc_0ffffffc_0ffffffc_0fffffff, 0), h: [0; 5], pad: half(16) }
    }

    /// Junta dados, completados com zeros até um múltiplo de 16.
    fn add(&mut self, data: &[u8]) {
        for part in data.chunks(16) {
            let mut block = [0; 16];
            block[..part.len()].copy_from_slice(part);
            let block = split(u128::from_le_bytes(block), 1);
            let (r, mut h) = (&self.r, self.h);
            h.iter_mut().zip(block).for_each(|(h, block)| *h += block);
            let mut product = [0u64; 5];
            for i in 0..5 {
                for j in 0..5 {
                    // O que passa de 2^130 volta ao princípio, vezes 5.
                    let times = if j > i { 5 } else { 1 };
                    product[i] += h[j] * r[(i + 5 - j) % 5] * times;
                }
            }
            let mut carry = 0;
            for (h, product) in self.h.iter_mut().zip(product) {
                let total = product + carry;
                *h = total & MASK;
                carry = total >> 26;
            }
            self.h[0] += carry * 5;
            self.h[1] += self.h[0] >> 26;
            self.h[0] &= MASK;
        }
    }

    fn finish(self) -> [u8; TAG] {
        let mut h = self.h;
        for i in 0..10 {
            let carry = h[i % 5] >> 26;
            h[i % 5] &= MASK;
            h[(i + 1) % 5] += carry * if i % 5 == 4 { 5 } else { 1 };
        }
        // Se ainda for maior ou igual a 2^130 - 5, tira-se isso uma vez, sem que o
        // tempo mostre se foi preciso.
        let mut g = h;
        g[0] += 5;
        for i in 0..4 {
            g[i + 1] += g[i] >> 26;
            g[i] &= MASK;
        }
        let reduce = 0u64.wrapping_sub(g[4] >> 26);
        g[4] &= MASK;
        let value = (0..5).fold(0u128, |value, i| value | u128::from(h[i] & !reduce | g[i] & reduce) << (26 * i));
        value.wrapping_add(self.pad).to_le_bytes()
    }
}

fn tag(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> [u8; TAG] {
    let mut poly = Poly1305::new(&block(key, 0, nonce)[..32]);
    poly.add(extra);
    poly.add(data);
    let lengths = extra.len() as u128 | (data.len() as u128) << 64;
    poly.add(&lengths.to_le_bytes());
    poly.finish()
}

/// Cifra `data` no sítio. A marca confirma também `extra`, que vai às claras.
pub fn seal(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &mut [u8]) -> [u8; TAG] {
    stream(key, nonce, data);
    tag(key, nonce, extra, data)
}

/// Decifra no sítio. Falso, e sem mexer em nada, se a marca não bater certo.
#[must_use]
pub fn open(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &mut [u8], mark: &[u8]) -> bool {
    let good = same(&tag(key, nonce, extra, data), mark);
    if good {
        stream(key, nonce, data);
    }
    good
}
