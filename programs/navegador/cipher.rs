//! A `crypto.subtle` do Navegador, para `dom/cipher.js`: aqui só chegam bytes e números. Quem
//! guarda as chaves, confere os usos e diz que erro é (`DataError`, `OperationError`...) é o JS.
//!
//! O que já existe em `src/crypto` vem por `#[path]` (SHA-256/384/512, HMAC, X25519, a
//! verificação de ECDSA). O resto está aqui: SHA-1, AES (CBC e GCM), HMAC, HKDF e PBKDF2
//! genéricos, e P-256 em Montgomery para assinar, gerar chaves e fazer ECDH.
//! Nada disto foi revisto por ninguém de fora.

#[path = "../../src/crypto/hash.rs"]
#[allow(dead_code)]
mod hash;
#[path = "../../src/crypto/signature.rs"]
#[allow(dead_code)]
mod signature;
#[path = "../../src/crypto/x25519.rs"]
#[allow(dead_code)]
mod x25519;

use alloc::vec;
use alloc::string::String;
use alloc::vec::Vec;

use super::js::library::Methods;
use super::js::machine::{Call, Machine};
use super::js::value::*;

/// Os resumos que a página pode pedir.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Digest {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Digest {
    pub fn read(name: &str) -> Option<Digest> {
        Some(match name {
            "SHA-1" => Digest::Sha1,
            "SHA-256" => Digest::Sha256,
            "SHA-384" => Digest::Sha384,
            "SHA-512" => Digest::Sha512,
            _ => return None,
        })
    }

    /// Quantos bytes tem um bloco, que é o que a chave de HMAC enche.
    fn block(self) -> usize {
        match self {
            Digest::Sha1 | Digest::Sha256 => 64,
            Digest::Sha384 | Digest::Sha512 => 128,
        }
    }

    fn size(self) -> usize {
        match self {
            Digest::Sha1 => 20,
            Digest::Sha256 => 32,
            Digest::Sha384 => 48,
            Digest::Sha512 => 64,
        }
    }

    pub fn of(self, data: &[u8]) -> Vec<u8> {
        match self {
            Digest::Sha1 => sha1(data).to_vec(),
            Digest::Sha256 => hash::Hash::Sha256.of(data),
            Digest::Sha384 => hash::Hash::Sha384.of(data),
            Digest::Sha512 => hash::Hash::Sha512.of(data),
        }
    }
}

/// SHA-1 de tudo de uma vez (só para quem ainda o pede).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    let mut tail = Vec::from(&data[data.len() / 64 * 64..]);
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in data.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 80];
        for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (a, b, c, d, e) = (t, a, b.rotate_left(30), c, d);
        }
        for (old, new) in h.iter_mut().zip([a, b, c, d, e]) {
            *old = old.wrapping_add(new);
        }
    }
    let mut out = [0u8; 20];
    for (bytes, word) in out.chunks_exact_mut(4).zip(h) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// HMAC com qualquer resumo: a chave maior que um bloco vai primeiro pelo resumo.
pub fn mac(digest: Digest, key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut block = if key.len() > digest.block() { digest.of(key) } else { key.to_vec() };
    block.resize(digest.block(), 0);
    let pad = |xor: u8| block.iter().map(|byte| byte ^ xor).collect::<Vec<u8>>();
    let mut message = pad(0x36);
    for part in parts {
        message.extend_from_slice(part);
    }
    let inner = digest.of(&message);
    let mut outer = pad(0x5c);
    outer.extend_from_slice(&inner);
    digest.of(&outer)
}

/// HKDF inteiro (RFC 5869): tira a chave forte com o sal e estica-a até `len` bytes.
pub fn hkdf(digest: Digest, key: &[u8], salt: &[u8], info: &[u8], len: usize) -> Option<Vec<u8>> {
    if len > 255 * digest.size() {
        return None;
    }
    let zeros = vec![0u8; digest.size()];
    let salt: &[u8] = if salt.is_empty() { &zeros } else { salt };
    let prk = mac(digest, salt, &[key]);
    let (mut out, mut last, mut count) = (Vec::new(), Vec::new(), 1u8);
    while out.len() < len {
        let parts: [&[u8]; 3] = [last.as_slice(), info, &[count][..]];
        last = mac(digest, &prk, &parts);
        out.extend_from_slice(&last);
        count = count.wrapping_add(1);
    }
    out.truncate(len);
    Some(out)
}

/// PBKDF2 (RFC 8018) com um HMAC qualquer. Para SHA-256 o HMAC guarda os blocos de
/// preparação, porque com 100 000 voltas é isso que deixa a conta caber em segundos.
pub fn pbkdf2(digest: Digest, password: &[u8], salt: &[u8], rounds: u32, len: usize) -> Option<Vec<u8>> {
    if rounds == 0 {
        return None;
    }
    let mut key = password.to_vec();
    if key.len() > digest.block() {
        key = digest.of(&key);
    }
    key.resize(digest.block(), 0);
    let fast = (digest == Digest::Sha256).then(|| {
        let mut inner = hash::Sha256::new();
        inner.add(&key.iter().map(|byte| byte ^ 0x36).collect::<Vec<u8>>());
        let mut outer = hash::Sha256::new();
        outer.add(&key.iter().map(|byte| byte ^ 0x5c).collect::<Vec<u8>>());
        (inner, outer)
    });
    let prf = |parts: &[&[u8]]| -> Vec<u8> {
        match &fast {
            Some((inner, outer)) => {
                let mut message = inner.clone();
                parts.iter().for_each(|part| message.add(part));
                let mut sealed = outer.clone();
                sealed.add(&message.finish());
                Vec::from(sealed.finish())
            }
            None => mac(digest, password, parts),
        }
    };
    let mut out = Vec::new();
    let mut index = 1u32;
    while out.len() < len {
        let mut u = prf(&[salt, index.to_be_bytes().as_slice()]);
        let mut block = u.clone();
        for _ in 1..rounds {
            u = prf(&[u.as_slice()]);
            for (byte, next) in block.iter_mut().zip(&u) {
                *byte ^= next;
            }
        }
        out.extend_from_slice(&block);
        index = index.checked_add(1)?;
    }
    out.truncate(len);
    Some(out)
}

fn xtime(byte: u8) -> u8 {
    (byte << 1) ^ if byte & 0x80 != 0 { 0x1b } else { 0 }
}

/// Multiplicação no corpo de Rijndael (bit a bit: são poucas contas).
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0;
    while b != 0 {
        if b & 1 != 0 {
            product ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    product
}

/// A caixa de substituição do AES e a sua inversa, contadas e não copiadas.
fn sboxes() -> ([u8; 256], [u8; 256]) {
    let mut sbox = [0u8; 256];
    for (x, out) in sbox.iter_mut().enumerate() {
        // O inverso de x é x^254 (x^255 = 1); depois, a transformação afim.
        let mut inverse = 0u8;
        if x != 0 {
            inverse = 1;
            let (mut base, mut power) = (x as u8, 254u32);
            while power > 0 {
                if power & 1 == 1 {
                    inverse = gf_mul(inverse, base);
                }
                base = gf_mul(base, base);
                power >>= 1;
            }
        }
        *out = inverse ^ inverse.rotate_left(1) ^ inverse.rotate_left(2) ^ inverse.rotate_left(3) ^ inverse.rotate_left(4) ^ 0x63;
    }
    let mut inverse = [0u8; 256];
    for (x, byte) in sbox.iter().enumerate() {
        inverse[usize::from(*byte)] = x as u8;
    }
    (sbox, inverse)
}

/// AES com chaves de 128, 192 ou 256 bits, por bytes (sem tabelas grandes).
pub struct Aes {
    keys: Vec<[u8; 16]>,
    sbox: [u8; 256],
    inverse: [u8; 256],
}

fn xor_into(block: &mut [u8; 16], key: &[u8; 16]) {
    for (byte, k) in block.iter_mut().zip(key) {
        *byte ^= k;
    }
}

fn shift_rows(state: &mut [u8; 16], inverse: bool) {
    let old = *state;
    for row in 0..4 {
        for column in 0..4 {
            let shifted = if inverse { (column + 4 - row) % 4 } else { (column + row) % 4 };
            state[row + 4 * column] = old[row + 4 * shifted];
        }
    }
}

fn mix_columns(state: &mut [u8; 16], inverse: bool) {
    let coefficients: [u8; 4] = if inverse { [14, 11, 13, 9] } else { [2, 3, 1, 1] };
    for column in state.chunks_exact_mut(4) {
        let a = [column[0], column[1], column[2], column[3]];
        for row in 0..4 {
            column[row] = (0..4).fold(0, |sum, i| sum ^ gf_mul(a[i], coefficients[(4 + i - row) % 4]));
        }
    }
}

impl Aes {
    pub fn new(key: &[u8]) -> Option<Aes> {
        let words = match key.len() {
            16 => 4,
            24 => 6,
            32 => 8,
            _ => return None,
        };
        let (sbox, inverse) = sboxes();
        let rounds = words + 6;
        let mut schedule: Vec<[u8; 4]> = key.chunks_exact(4).map(|chunk| [chunk[0], chunk[1], chunk[2], chunk[3]]).collect();
        let mut rcon = 1u8;
        for i in words..4 * (rounds + 1) {
            let mut temp = schedule[i - 1];
            if i % words == 0 {
                temp = [sbox[usize::from(temp[1])] ^ rcon, sbox[usize::from(temp[2])], sbox[usize::from(temp[3])], sbox[usize::from(temp[0])]];
                rcon = xtime(rcon);
            } else if words > 6 && i % words == 4 {
                temp = temp.map(|byte| sbox[usize::from(byte)]);
            }
            let before = schedule[i - words];
            schedule.push([before[0] ^ temp[0], before[1] ^ temp[1], before[2] ^ temp[2], before[3] ^ temp[3]]);
        }
        let keys = (0..=rounds)
            .map(|round| {
                let mut out = [0u8; 16];
                for (column, word) in schedule[4 * round..4 * round + 4].iter().enumerate() {
                    out[4 * column..4 * column + 4].copy_from_slice(word);
                }
                out
            })
            .collect();
        Some(Aes { keys, sbox, inverse })
    }

    pub fn encrypt(&self, block: &mut [u8; 16]) {
        let last = self.keys.len() - 1;
        xor_into(block, &self.keys[0]);
        for round in 1..=last {
            block.iter_mut().for_each(|byte| *byte = self.sbox[usize::from(*byte)]);
            shift_rows(block, false);
            if round < last {
                mix_columns(block, false);
            }
            xor_into(block, &self.keys[round]);
        }
    }

    pub fn decrypt(&self, block: &mut [u8; 16]) {
        let last = self.keys.len() - 1;
        xor_into(block, &self.keys[last]);
        for round in (1..last).rev() {
            shift_rows(block, true);
            block.iter_mut().for_each(|byte| *byte = self.inverse[usize::from(*byte)]);
            xor_into(block, &self.keys[round]);
            mix_columns(block, true);
        }
        shift_rows(block, true);
        block.iter_mut().for_each(|byte| *byte = self.inverse[usize::from(*byte)]);
        xor_into(block, &self.keys[0]);
    }
}

/// AES-CBC com preenchimento PKCS#7.
pub fn cbc_seal(aes: &Aes, iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let pad = 16 - data.len() % 16;
    let mut message = data.to_vec();
    message.extend(core::iter::repeat(pad as u8).take(pad));
    let mut previous = *iv;
    let mut out = Vec::with_capacity(message.len());
    for chunk in message.chunks_exact(16) {
        let mut block = [0u8; 16];
        for (byte, (plain, before)) in block.iter_mut().zip(chunk.iter().zip(previous.iter())) {
            *byte = plain ^ before;
        }
        aes.encrypt(&mut block);
        out.extend_from_slice(&block);
        previous = block;
    }
    out
}

pub fn cbc_open(aes: &Aes, iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let mut previous = *iv;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(16) {
        let mut cipher = [0u8; 16];
        cipher.copy_from_slice(chunk);
        let mut block = cipher;
        aes.decrypt(&mut block);
        for (byte, before) in block.iter_mut().zip(previous.iter()) {
            *byte ^= before;
        }
        out.extend_from_slice(&block);
        previous = cipher;
    }
    let pad = usize::from(*out.last()?);
    if pad == 0 || pad > 16 || out.len() < pad || out[out.len() - pad..].iter().any(|byte| usize::from(*byte) != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

/// Multiplicação em GF(2^128), como a GCM a define (o bit mais à esquerda é o primeiro).
fn gmul(x: u128, y: u128) -> u128 {
    let (mut product, mut v) = (0u128, y);
    for i in 0..128 {
        if (x >> (127 - i)) & 1 == 1 {
            product ^= v;
        }
        let low = v & 1;
        v >>= 1;
        if low == 1 {
            v ^= 0xe1 << 120;
        }
    }
    product
}

fn ghash(h: u128, state: &mut u128, data: &[u8]) {
    for chunk in data.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        *state = gmul(*state ^ u128::from_be_bytes(block), h);
    }
}

fn inc32(block: &mut [u8; 16]) {
    let count = u32::from_be_bytes([block[12], block[13], block[14], block[15]]).wrapping_add(1);
    block[12..].copy_from_slice(&count.to_be_bytes());
}

fn gcm_start(aes: &Aes, iv: &[u8]) -> (u128, [u8; 16]) {
    let mut zero = [0u8; 16];
    aes.encrypt(&mut zero);
    let h = u128::from_be_bytes(zero);
    if iv.len() == 12 {
        let mut j0 = [0u8; 16];
        j0[..12].copy_from_slice(iv);
        j0[15] = 1;
        return (h, j0);
    }
    let mut state = 0u128;
    ghash(h, &mut state, iv);
    let mut lengths = [0u8; 16];
    lengths[8..].copy_from_slice(&((iv.len() as u64) * 8).to_be_bytes());
    state = gmul(state ^ u128::from_be_bytes(lengths), h);
    (h, state.to_be_bytes())
}

fn gcm_stream(aes: &Aes, j0: [u8; 16], data: &[u8]) -> Vec<u8> {
    let mut counter = j0;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        inc32(&mut counter);
        let mut stream = counter;
        aes.encrypt(&mut stream);
        out.extend(chunk.iter().zip(stream).map(|(byte, key)| byte ^ key));
    }
    out
}

fn gcm_tag(aes: &Aes, h: u128, j0: [u8; 16], aad: &[u8], cipher: &[u8]) -> [u8; 16] {
    let mut state = 0u128;
    ghash(h, &mut state, aad);
    ghash(h, &mut state, cipher);
    let mut lengths = [0u8; 16];
    lengths[..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    lengths[8..].copy_from_slice(&((cipher.len() as u64) * 8).to_be_bytes());
    state = gmul(state ^ u128::from_be_bytes(lengths), h);
    let mut mask = j0;
    aes.encrypt(&mut mask);
    let mut tag = state.to_be_bytes();
    tag.iter_mut().zip(mask).for_each(|(byte, key)| *byte ^= key);
    tag
}

/// AES-GCM: o texto cifrado vem seguido da marca, com `tag_len` bytes.
pub fn gcm_seal(aes: &Aes, iv: &[u8], aad: &[u8], plain: &[u8], tag_len: usize) -> Option<Vec<u8>> {
    if iv.is_empty() || tag_len == 0 || tag_len > 16 {
        return None;
    }
    let (h, j0) = gcm_start(aes, iv);
    let cipher = gcm_stream(aes, j0, plain);
    let tag = gcm_tag(aes, h, j0, aad, &cipher);
    let mut out = cipher;
    out.extend_from_slice(&tag[..tag_len]);
    Some(out)
}

/// Abre o que `gcm_seal` fez. `None` se a marca não bater.
pub fn gcm_open(aes: &Aes, iv: &[u8], aad: &[u8], data: &[u8], tag_len: usize) -> Option<Vec<u8>> {
    if iv.is_empty() || tag_len == 0 || tag_len > 16 || data.len() < tag_len {
        return None;
    }
    let (cipher, tag) = data.split_at(data.len() - tag_len);
    let (h, j0) = gcm_start(aes, iv);
    let want = gcm_tag(aes, h, j0, aad, cipher);
    let same = want[..tag_len].iter().zip(tag).fold(0u8, |all, (a, b)| all | (a ^ b)) == 0;
    if !same {
        return None;
    }
    Some(gcm_stream(aes, j0, cipher))
}

/// Os números de P-256, do mais pequeno para o maior (como os lê `signature.rs`).
const P: [u64; 4] = [0xffff_ffff_ffff_ffff, 0x0000_0000_ffff_ffff, 0, 0xffff_ffff_0000_0001];
const N: [u64; 4] = [0xf3b9_cac2_fc63_2551, 0xbce6_faad_a717_9e84, 0xffff_ffff_ffff_ffff, 0xffff_ffff_0000_0000];
const B: [u64; 4] = [0x3bce_3c3e_27d2_604b, 0x651d_06b0_cc53_b0f6, 0xb3eb_bd55_7698_86bc, 0x5ac6_35d8_aa3a_93e7];
const GX: [u64; 4] = [0xf4a1_3945_d898_c296, 0x7703_7d81_2deb_33a0, 0xf8bc_e6e5_63a4_40f2, 0x6b17_d1f2_e12c_4247];
const GY: [u64; 4] = [0xcbb6_4068_37bf_51f5, 0x2bce_3357_6b31_5ece, 0x8ee7_eb4a_7c0f_9e16, 0x4fe3_42e2_fe1a_7f9b];

type Limbs = [u64; 4];

fn less(a: &Limbs, b: &Limbs) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] < b[i];
        }
    }
    false
}

/// `a - b` e se houve falta.
fn sub(a: &Limbs, b: &Limbs) -> (Limbs, bool) {
    let mut out = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        let (first, over) = a[i].overflowing_sub(b[i]);
        let (second, under) = first.overflowing_sub(borrow);
        out[i] = second;
        borrow = u64::from(over || under);
    }
    (out, borrow == 1)
}

fn add_raw(a: &Limbs, b: &Limbs) -> (Limbs, bool) {
    let mut out = [0u64; 4];
    let mut carry = 0u64;
    for i in 0..4 {
        let (first, over) = a[i].overflowing_add(b[i]);
        let (second, under) = first.overflowing_add(carry);
        out[i] = second;
        carry = u64::from(over || under);
    }
    (out, carry == 1)
}

fn from_be(bytes: &[u8]) -> Option<Limbs> {
    if bytes.len() != 32 {
        return None;
    }
    let mut out = [0u64; 4];
    for (i, limb) in out.iter_mut().enumerate() {
        let mut word = [0u8; 8];
        word.copy_from_slice(&bytes[24 - 8 * i..32 - 8 * i]);
        *limb = u64::from_be_bytes(word);
    }
    Some(out)
}

fn to_be(limbs: &Limbs) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, limb) in limbs.iter().enumerate() {
        out[24 - 8 * i..32 - 8 * i].copy_from_slice(&limb.to_be_bytes());
    }
    out
}

/// Um corpo de números módulo um primo ímpar, em Montgomery (R = 2^256).
#[derive(Clone, Copy)]
struct Field {
    m: Limbs,
    /// -m^-1 módulo 2^64.
    n0: u64,
    /// R² módulo m, para passar um número à forma de Montgomery.
    r2: Limbs,
}

impl Field {
    fn new(m: Limbs) -> Field {
        let mut inverse = 1u64;
        for _ in 0..7 {
            inverse = inverse.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(inverse)));
        }
        let mut r2 = [1, 0, 0, 0];
        for _ in 0..512 {
            r2 = Field::double_raw(&r2, &m);
        }
        Field { m, n0: inverse.wrapping_neg(), r2 }
    }

    fn double_raw(a: &Limbs, m: &Limbs) -> Limbs {
        let (sum, over) = add_raw(a, a);
        if over || !less(&sum, m) {
            sub(&sum, m).0
        } else {
            sum
        }
    }

    fn add(&self, a: &Limbs, b: &Limbs) -> Limbs {
        let (sum, over) = add_raw(a, b);
        if over || !less(&sum, &self.m) {
            sub(&sum, &self.m).0
        } else {
            sum
        }
    }

    fn sub(&self, a: &Limbs, b: &Limbs) -> Limbs {
        let (difference, under) = sub(a, b);
        if under {
            add_raw(&difference, &self.m).0
        } else {
            difference
        }
    }

    /// Multiplicação de Montgomery (CIOS): a * b / R módulo m.
    fn mul(&self, a: &Limbs, b: &Limbs) -> Limbs {
        let mut t = [0u64; 6];
        for i in 0..4 {
            let mut carry = 0u128;
            for j in 0..4 {
                let sum = u128::from(t[j]) + u128::from(a[j]) * u128::from(b[i]) + carry;
                t[j] = sum as u64;
                carry = sum >> 64;
            }
            let sum = u128::from(t[4]) + carry;
            t[4] = sum as u64;
            t[5] = (sum >> 64) as u64;
            let q = t[0].wrapping_mul(self.n0);
            let sum = u128::from(t[0]) + u128::from(q) * u128::from(self.m[0]);
            let mut carry = sum >> 64;
            for j in 1..4 {
                let sum = u128::from(t[j]) + u128::from(q) * u128::from(self.m[j]) + carry;
                t[j - 1] = sum as u64;
                carry = sum >> 64;
            }
            let sum = u128::from(t[4]) + carry;
            t[3] = sum as u64;
            t[4] = t[5] + (sum >> 64) as u64;
            t[5] = 0;
        }
        let out = [t[0], t[1], t[2], t[3]];
        if t[4] != 0 || !less(&out, &self.m) {
            sub(&out, &self.m).0
        } else {
            out
        }
    }

    fn to_mont(&self, a: &Limbs) -> Limbs {
        self.mul(a, &self.r2)
    }

    fn from_mont(&self, a: &Limbs) -> Limbs {
        self.mul(a, &[1, 0, 0, 0])
    }

    fn one(&self) -> Limbs {
        self.to_mont(&[1, 0, 0, 0])
    }

    /// `a^e` com `a` já em Montgomery.
    fn pow(&self, a: &Limbs, e: &Limbs) -> Limbs {
        let mut out = self.one();
        for bit in (0..256).rev() {
            out = self.mul(&out, &out);
            if (e[bit / 64] >> (bit % 64)) & 1 == 1 {
                out = self.mul(&out, a);
            }
        }
        out
    }

    /// Inverso (o módulo é primo), com `a` em Montgomery.
    fn invert(&self, a: &Limbs) -> Limbs {
        let (exponent, _) = sub(&self.m, &[2, 0, 0, 0]);
        self.pow(a, &exponent)
    }

    fn is_zero(a: &Limbs) -> bool {
        *a == [0; 4]
    }
}

/// Um ponto em coordenadas de Jacobi (x/z², y/z³), em Montgomery. Z = 0 é o infinito.
type Point = (Limbs, Limbs, Limbs);

fn infinity(field: &Field) -> Point {
    ([0; 4], field.one(), [0; 4])
}

/// Dobrar, com a = -3.
fn double(field: &Field, point: &Point) -> Point {
    let (x, y, z) = point;
    if Field::is_zero(z) {
        return *point;
    }
    let delta = field.mul(z, z);
    let gamma = field.mul(y, y);
    let beta = field.mul(x, &gamma);
    let alpha = {
        let product = field.mul(&field.sub(x, &delta), &field.add(x, &delta));
        field.add(&field.add(&product, &product), &product)
    };
    let beta4 = field.add(&field.add(&beta, &beta), &field.add(&beta, &beta));
    let beta8 = field.add(&beta4, &beta4);
    let gamma2 = field.mul(&gamma, &gamma);
    let gamma4 = field.add(&gamma2, &gamma2);
    let gamma8 = field.add(&gamma4, &gamma4);
    let gamma8 = field.add(&gamma8, &gamma8);
    let x3 = field.sub(&field.mul(&alpha, &alpha), &beta8);
    let yz = field.add(y, z);
    let z3 = field.sub(&field.sub(&field.mul(&yz, &yz), &gamma), &delta);
    let y3 = field.sub(&field.mul(&alpha, &field.sub(&beta4, &x3)), &gamma8);
    (x3, y3, z3)
}

/// Somar dois pontos (add-2007-bl), com os casos iguais e opostos.
fn add(field: &Field, p: &Point, q: &Point) -> Point {
    if Field::is_zero(&p.2) {
        return *q;
    }
    if Field::is_zero(&q.2) {
        return *p;
    }
    let (z1z1, z2z2) = (field.mul(&p.2, &p.2), field.mul(&q.2, &q.2));
    let u1 = field.mul(&p.0, &z2z2);
    let u2 = field.mul(&q.0, &z1z1);
    let s1 = field.mul(&p.1, &field.mul(&q.2, &z2z2));
    let s2 = field.mul(&q.1, &field.mul(&p.2, &z1z1));
    let h = field.sub(&u2, &u1);
    let r = field.sub(&s2, &s1);
    if Field::is_zero(&h) {
        return if Field::is_zero(&r) { double(field, p) } else { infinity(field) };
    }
    let r = field.add(&r, &r);
    let i = field.mul(&field.add(&h, &h), &field.add(&h, &h));
    let j = field.mul(&h, &i);
    let v = field.mul(&u1, &i);
    let x3 = field.sub(&field.sub(&field.mul(&r, &r), &j), &field.add(&v, &v));
    let y3 = field.sub(&field.mul(&r, &field.sub(&v, &x3)), &field.mul(&field.add(&s1, &s1), &j));
    let zz = field.add(&p.2, &q.2);
    let z3 = field.mul(&field.sub(&field.sub(&field.mul(&zz, &zz), &z1z1), &z2z2), &h);
    (x3, y3, z3)
}

/// k × P, da esquerda para a direita (k tem de ser menor que a ordem).
fn multiply(field: &Field, k: &Limbs, point: &Point) -> Point {
    let mut out = infinity(field);
    for bit in (0..256).rev() {
        out = double(field, &out);
        if (k[bit / 64] >> (bit % 64)) & 1 == 1 {
            out = add(field, &out, point);
        }
    }
    out
}

/// Passa a coordenadas normais (x, y), sem Montgomery. `None` no infinito.
fn affine(field: &Field, point: &Point) -> Option<(Limbs, Limbs)> {
    if Field::is_zero(&point.2) {
        return None;
    }
    let z = field.invert(&point.2);
    let z2 = field.mul(&z, &z);
    let z3 = field.mul(&z2, &z);
    let x = field.from_mont(&field.mul(&point.0, &z2));
    let y = field.from_mont(&field.mul(&point.1, &z3));
    Some((x, y))
}

/// Os dois corpos de P-256: os números módulo p e os escalares módulo n.
fn curve() -> (Field, Field) {
    (Field::new(P), Field::new(N))
}

/// Um segredo válido: de 1 até n - 1. Vem de 32 bytes quaisquer (quase sempre é o próprio).
fn scalar(field: &Field, bytes: &[u8]) -> Option<Limbs> {
    let value = from_be(bytes)?;
    if !less(&value, &field.m) || Field::is_zero(&value) {
        return None;
    }
    Some(value)
}

/// Os 32 bytes de um segredo que vêm de números aleatórios: caem sempre em [1, n - 1].
fn reduce_random(bytes: &[u8]) -> Option<Limbs> {
    let (_, order) = curve();
    let value = from_be(bytes)?;
    let (top, _) = sub(&order.m, &[1, 0, 0, 0]);
    let value = if less(&value, &top) { value } else { sub(&value, &top).0 };
    let (plus, _) = add_raw(&value, &[1, 0, 0, 0]);
    Some(plus)
}

/// O ponto público de um segredo, como 04 || x || y.
pub fn p256_public(secret: &[u8]) -> Option<Vec<u8>> {
    let (field, order) = curve();
    let d = scalar(&order, secret)?;
    let generator = (field.to_mont(&GX), field.to_mont(&GY), field.one());
    let (x, y) = affine(&field, &multiply(&field, &d, &generator))?;
    let mut out = vec![4u8];
    out.extend_from_slice(&to_be(&x));
    out.extend_from_slice(&to_be(&y));
    Some(out)
}

/// Um ponto de 65 bytes que está mesmo na curva.
pub fn p256_on_curve(point: &[u8]) -> bool {
    let (field, _) = curve();
    if point.len() != 65 || point[0] != 4 {
        return false;
    }
    let (Some(x), Some(y)) = (from_be(&point[1..33]), from_be(&point[33..])) else { return false };
    if !less(&x, &P) || !less(&y, &P) {
        return false;
    }
    let (x, y) = (field.to_mont(&x), field.to_mont(&y));
    let b = field.to_mont(&B);
    let three = field.add(&field.add(&field.one(), &field.one()), &field.one());
    let right = field.add(&field.sub(&field.mul(&field.mul(&x, &x), &x), &field.mul(&three, &x)), &b);
    field.mul(&y, &y) == right
}

/// Um par de chaves a partir de 32 bytes aleatórios: `d || 04 x y`.
pub fn p256_generate(random: &[u8]) -> Option<Vec<u8>> {
    let secret = reduce_random(random)?;
    let mut out = to_be(&secret).to_vec();
    out.extend(p256_public(&to_be(&secret))?);
    Some(out)
}

/// ECDH em P-256: a coordenada x do ponto do outro, multiplicada pelo nosso segredo.
pub fn p256_ecdh(secret: &[u8], peer: &[u8]) -> Option<Vec<u8>> {
    if !p256_on_curve(peer) {
        return None;
    }
    let (field, order) = curve();
    let d = scalar(&order, secret)?;
    let point = (field.to_mont(&from_be(&peer[1..33])?), field.to_mont(&from_be(&peer[33..])?), field.one());
    let (x, _) = affine(&field, &multiply(&field, &d, &point))?;
    Some(to_be(&x).to_vec())
}

/// ECDSA em P-256 com um `k` dado. Só os testes o usam com um `k` fixo: a página passa
/// sempre bytes aleatórios para `k`.
pub fn p256_sign_with(secret: &[u8], hash: Digest, data: &[u8], k: &[u8]) -> Option<Vec<u8>> {
    let (field, order) = curve();
    let d = scalar(&order, secret)?;
    let k = scalar(&order, k)?;
    let generator = (field.to_mont(&GX), field.to_mont(&GY), field.one());
    let (x, _) = affine(&field, &multiply(&field, &k, &generator))?;
    let (r, _) = sub(&x, &N);
    let r = if less(&x, &N) { x } else { r };
    if Field::is_zero(&r) {
        return None;
    }
    // Do resumo só contam os primeiros 256 bits, e reduz-se módulo n como em `signature.rs`.
    let digest = hash.of(data);
    let mut padded = [0u8; 32];
    let take = digest.len().min(32);
    padded[32 - take..].copy_from_slice(&digest[..take]);
    let mut e = from_be(&padded)?;
    if !less(&e, &N) {
        e = sub(&e, &N).0;
    }
    let (rm, dm, em, km) = (order.to_mont(&r), order.to_mont(&d), order.to_mont(&e), order.to_mont(&k));
    let s = order.mul(&order.invert(&km), &order.add(&em, &order.mul(&rm, &dm)));
    let s = order.from_mont(&s);
    if Field::is_zero(&s) {
        return None;
    }
    let mut out = to_be(&r).to_vec();
    out.extend_from_slice(&to_be(&s));
    Some(out)
}

/// Assina com números aleatórios para `k` (32 bytes, reduzidos como um segredo).
pub fn p256_sign(secret: &[u8], hash: Digest, data: &[u8], random: &[u8]) -> Option<Vec<u8>> {
    let k = reduce_random(random)?;
    p256_sign_with(secret, hash, data, &to_be(&k))
}

/// Confere uma assinatura ECDSA P-256 (`r || s`, 64 bytes).
pub fn p256_verify(public: &[u8], hash: Digest, data: &[u8], signature: &[u8]) -> bool {
    let hash = match hash {
        Digest::Sha256 => hash::Hash::Sha256,
        Digest::Sha384 => hash::Hash::Sha384,
        Digest::Sha512 => hash::Hash::Sha512,
        Digest::Sha1 => return false,
    };
    if signature.len() != 64 {
        return false;
    }
    let (r, s) = signature.split_at(32);
    signature::check_ecdsa(signature::Curve::P256, public, hash, data, r, s)
}

/// X25519: o ponto público, ou a chave partilhada (que não pode ser toda a zeros).
pub fn x25519_public(secret: &[u8]) -> Option<Vec<u8>> {
    let secret: [u8; 32] = secret.try_into().ok()?;
    Some(x25519::public(&secret).to_vec())
}

pub fn x25519_shared(secret: &[u8], peer: &[u8]) -> Option<Vec<u8>> {
    let secret: [u8; 32] = secret.try_into().ok()?;
    let peer: [u8; 32] = peer.try_into().ok()?;
    let shared = x25519::multiply_point(&secret, &peer);
    if shared.iter().all(|byte| *byte == 0) {
        None
    } else {
        Some(shared.to_vec())
    }
}

/// Um valor do JS como bytes, ou o erro de tipo.
fn bytes_at(machine: &mut Machine, args: &[Value], at: usize) -> Answer<Vec<u8>> {
    let value = args.get(at).cloned().unwrap_or(Value::Undefined);
    let found = machine.read_bytes(&value);
    found.ok_or_else(|| machine.type_error("Argument is not a BufferSource"))
}

fn text_at(machine: &mut Machine, args: &[Value], at: usize) -> Answer<String> {
    let value = args.get(at).cloned().unwrap_or(Value::Undefined);
    Ok(machine.to_text(&value)?.show())
}

fn number_at(machine: &mut Machine, args: &[Value], at: usize) -> Answer<f64> {
    let value = args.get(at).cloned().unwrap_or(Value::Undefined);
    machine.to_number(&value)
}

fn bytes_out(machine: &mut Machine, out: Option<Vec<u8>>) -> Value {
    out.map_or(Value::Null, |bytes| machine.bytes(bytes).into())
}

/// As operações, pelo nome que `dom/cipher.js` lhes dá. Erros de uso (que o JS já confere)
/// viram `null`; só os tipos errados é que lançam.
fn run(machine: &mut Machine, op: &str, args: &[Value]) -> Answer<Value> {
    Ok(match op {
        "digest" => {
            let (name, data) = (text_at(machine, args, 0)?, bytes_at(machine, args, 1)?);
            let out = Digest::read(&name).map(|digest| digest.of(&data));
            bytes_out(machine, out)
        }
        "hmac" => {
            let (name, key, data) = (text_at(machine, args, 0)?, bytes_at(machine, args, 1)?, bytes_at(machine, args, 2)?);
            let out = Digest::read(&name).map(|digest| mac(digest, &key, &[data.as_slice()]));
            bytes_out(machine, out)
        }
        "pbkdf2" => {
            let name = text_at(machine, args, 0)?;
            let (password, salt) = (bytes_at(machine, args, 1)?, bytes_at(machine, args, 2)?);
            let rounds = number_at(machine, args, 3)? as u32;
            let len = number_at(machine, args, 4)? as usize;
            let out = Digest::read(&name).and_then(|digest| pbkdf2(digest, &password, &salt, rounds, len));
            bytes_out(machine, out)
        }
        "hkdf" => {
            let name = text_at(machine, args, 0)?;
            let (key, salt, info) = (bytes_at(machine, args, 1)?, bytes_at(machine, args, 2)?, bytes_at(machine, args, 3)?);
            let len = number_at(machine, args, 4)? as usize;
            let out = Digest::read(&name).and_then(|digest| hkdf(digest, &key, &salt, &info, len));
            bytes_out(machine, out)
        }
        "aes" => {
            // Modo ("CBC" ou "GCM"), se cifra, chave, IV, dados, dados extra, tamanho da marca.
            let mode = text_at(machine, args, 0)?;
            let encrypt = args.get(1).is_some_and(|value| value.is_true());
            let (key, iv, data, aad) = (bytes_at(machine, args, 2)?, bytes_at(machine, args, 3)?, bytes_at(machine, args, 4)?, bytes_at(machine, args, 5)?);
            let tag = number_at(machine, args, 6)? as usize;
            let out = Aes::new(&key).and_then(|aes| match mode.as_str() {
                "CBC" => {
                    let iv: [u8; 16] = iv.as_slice().try_into().ok()?;
                    if encrypt { Some(cbc_seal(&aes, &iv, &data)) } else { cbc_open(&aes, &iv, &data) }
                }
                "GCM" if encrypt => gcm_seal(&aes, &iv, &aad, &data, tag),
                "GCM" => gcm_open(&aes, &iv, &aad, &data, tag),
                _ => None,
            });
            bytes_out(machine, out)
        }
        "ec-generate" => {
            let random = bytes_at(machine, args, 1)?;
            let out = p256_generate(&random);
            bytes_out(machine, out)
        }
        "ec-public" => {
            let secret = bytes_at(machine, args, 1)?;
            let out = p256_public(&secret);
            bytes_out(machine, out)
        }
        "ec-check" => {
            let point = bytes_at(machine, args, 1)?;
            Value::Bool(p256_on_curve(&point))
        }
        "ecdh" => {
            let (secret, peer) = (bytes_at(machine, args, 1)?, bytes_at(machine, args, 2)?);
            let out = p256_ecdh(&secret, &peer);
            bytes_out(machine, out)
        }
        "ecdsa-sign" => {
            // Curva, resumo, segredo, dados e 32 bytes aleatórios.
            let name = text_at(machine, args, 1)?;
            let (secret, data, random) = (bytes_at(machine, args, 2)?, bytes_at(machine, args, 3)?, bytes_at(machine, args, 4)?);
            let out = Digest::read(&name).and_then(|digest| p256_sign(&secret, digest, &data, &random));
            bytes_out(machine, out)
        }
        "ecdsa-verify" => {
            let name = text_at(machine, args, 1)?;
            let (public, data, signature) = (bytes_at(machine, args, 2)?, bytes_at(machine, args, 3)?, bytes_at(machine, args, 4)?);
            let ok = Digest::read(&name).is_some_and(|digest| p256_verify(&public, digest, &data, &signature));
            Value::Bool(ok)
        }
        "x25519-public" => {
            let secret = bytes_at(machine, args, 0)?;
            let out = x25519_public(&secret);
            bytes_out(machine, out)
        }
        "x25519" => {
            let (secret, peer) = (bytes_at(machine, args, 0)?, bytes_at(machine, args, 1)?);
            let out = x25519_shared(&secret, &peer);
            bytes_out(machine, out)
        }
        _ => Value::Null,
    })
}

pub const BRIDGE: Methods<'static> = &[
    // `d.subtle(operação, ...)`: o trabalho das contas. Devolve bytes, um booleano ou `null`.
    ("subtle", 1, |machine, call: &Call| {
        let op = {
            let value = machine.argument(call, 0);
            machine.to_text(&value)?.show()
        };
        let args: Vec<Value> = (1..call.count).map(|at| machine.argument(call, at)).collect();
        run(machine, &op, &args)
    }),
];
