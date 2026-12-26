//! PDFs fechados à chave. Muitos abrem sem palavra-passe nenhuma: estão só a pedir que não
//! se imprimam ou copiem. Aqui faz-se a chave e abre-se cada texto e cada bocado de dados.

use alloc::vec::Vec;

use super::things::{Map, Thing};
use crate::hash::{sha256, sha384, sha512};
use crate::maths::{floor, sin};

/// O que se junta às palavras-passe curtas.
const FILLING: [u8; 32] = [
    0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08, 0x2e, 0x2e, 0x00, 0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c,
    0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a,
];

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Open,
    Stream,
    /// AES com a chave misturada com o número de cada peça, ou sempre a mesma.
    Mixed,
    Whole,
}

pub struct Lock {
    key: Vec<u8>,
    texts: Way,
    flows: Way,
}

pub enum Trouble {
    /// Não se conhece esta maneira de fechar.
    Unknown,
    /// É preciso outra palavra-passe.
    Password,
}

pub fn md5(data: &[u8]) -> [u8; 16] {
    const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let sines: [u32; 64] = core::array::from_fn(|at| floor(sin((at + 1) as f64).abs() * 4_294_967_296.0) as u32);
    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut all = data.to_vec();
    all.push(0x80);
    all.resize((all.len() + 8).next_multiple_of(64) - 8, 0);
    all.extend((data.len() as u64 * 8).to_le_bytes());
    for block in all.chunks_exact(64) {
        let words: [u32; 16] = core::array::from_fn(|at| u32::from_le_bytes([block[4 * at], block[4 * at + 1], block[4 * at + 2], block[4 * at + 3]]));
        let [mut a, mut b, mut c, mut d] = state;
        for step in 0..64 {
            let (mix, word) = match step / 16 {
                0 => (b & c | !b & d, step),
                1 => (d & b | !d & c, (5 * step + 1) % 16),
                2 => (b ^ c ^ d, (3 * step + 5) % 16),
                _ => (c ^ (b | !d), 7 * step % 16),
            };
            let sum = a.wrapping_add(mix).wrapping_add(sines[step]).wrapping_add(words[word]);
            (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(TURNS[step / 16][step % 4])));
        }
        state = [state[0].wrapping_add(a), state[1].wrapping_add(b), state[2].wrapping_add(c), state[3].wrapping_add(d)];
    }
    let mut out = [0; 16];
    out.chunks_exact_mut(4).zip(state).for_each(|(out, word)| out.copy_from_slice(&word.to_le_bytes()));
    out
}

fn rc4(key: &[u8], data: &mut [u8]) {
    let mut state: [u8; 256] = core::array::from_fn(|at| at as u8);
    let mut other = 0u8;
    for at in 0..256 {
        other = other.wrapping_add(state[at]).wrapping_add(key[at % key.len()]);
        state.swap(at, other.into());
    }
    let (mut a, mut b) = (0u8, 0u8);
    for byte in data {
        a = a.wrapping_add(1);
        b = b.wrapping_add(state[usize::from(a)]);
        state.swap(a.into(), b.into());
        *byte ^= state[usize::from(state[usize::from(a)].wrapping_add(state[usize::from(b)]))];
    }
}

/// Dobra um número no corpo de 256 do AES.
fn double(value: u8) -> u8 {
    value << 1 ^ if value & 0x80 != 0 { 0x1b } else { 0 }
}

fn times(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b > 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        (a, b) = (double(a), b >> 1);
    }
    out
}

/// AES em blocos encadeados, com chaves de 16 ou 32 bytes. O kernel tem o dele, mas só
/// serve para fechar.
struct Aes {
    rounds: Vec<[u8; 16]>,
    forth: [u8; 256],
    back: [u8; 256],
}

impl Aes {
    fn new(key: &[u8]) -> Self {
        let (mut forth, mut back) = ([0; 256], [0; 256]);
        // Anda-se pelos números todos com 3 e com o inverso dele.
        let (mut p, mut q) = (1u8, 1u8);
        loop {
            p ^= double(p);
            q ^= q << 1;
            q ^= q << 2;
            q ^= q << 4;
            q ^= if q & 0x80 != 0 { 0x09 } else { 0 };
            forth[usize::from(p)] = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
            if p == 1 {
                break;
            }
        }
        forth[0] = 0x63;
        forth.iter().enumerate().for_each(|(at, value)| back[usize::from(*value)] = at as u8);
        let count = key.len() / 4;
        let mut words: Vec<[u8; 4]> = key.chunks_exact(4).map(|word| [word[0], word[1], word[2], word[3]]).collect();
        let mut extra = 1;
        for at in count..4 * (count + 7) {
            let mut word = words[at - 1];
            if at % count == 0 {
                word.rotate_left(1);
                word = word.map(|byte| forth[usize::from(byte)]);
                word[0] ^= extra;
                extra = double(extra);
            } else if count > 6 && at % count == 4 {
                word = word.map(|byte| forth[usize::from(byte)]);
            }
            words.push(core::array::from_fn(|byte| words[at - count][byte] ^ word[byte]));
        }
        let rounds = words.chunks_exact(4).map(|part| core::array::from_fn(|at| part[at / 4][at % 4])).collect();
        Aes { rounds, forth, back }
    }

    fn seal(&self, block: &mut [u8; 16]) {
        add(block, &self.rounds[0]);
        for (at, round) in self.rounds.iter().enumerate().skip(1) {
            let old = block.map(|byte| self.forth[usize::from(byte)]);
            *block = core::array::from_fn(|place| old[(place + 4 * (place % 4)) % 16]);
            if at + 1 < self.rounds.len() {
                for column in block.chunks_exact_mut(4) {
                    let [a, b, c, d] = [column[0], column[1], column[2], column[3]];
                    let all = a ^ b ^ c ^ d;
                    column.copy_from_slice(&[a ^ all ^ double(a ^ b), b ^ all ^ double(b ^ c), c ^ all ^ double(c ^ d), d ^ all ^ double(d ^ a)]);
                }
            }
            add(block, round);
        }
    }

    fn open(&self, block: &mut [u8; 16]) {
        for (at, round) in self.rounds.iter().enumerate().skip(1).rev() {
            add(block, round);
            if at + 1 < self.rounds.len() {
                for column in block.chunks_exact_mut(4) {
                    let [a, b, c, d] = [column[0], column[1], column[2], column[3]];
                    let mix = |a, b, c, d| times(a, 14) ^ times(b, 11) ^ times(c, 13) ^ times(d, 9);
                    column.copy_from_slice(&[mix(a, b, c, d), mix(b, c, d, a), mix(c, d, a, b), mix(d, a, b, c)]);
                }
            }
            let old = *block;
            (0..16).for_each(|place| block[(place + 4 * (place % 4)) % 16] = self.back[usize::from(old[place])]);
        }
        add(block, &self.rounds[0]);
    }

    /// Fecha blocos seguidos, cada um misturado com o anterior.
    fn seal_all(&self, mut last: [u8; 16], data: &mut [u8]) {
        for part in data.chunks_exact_mut(16) {
            add(&mut last, part);
            self.seal(&mut last);
            part.copy_from_slice(&last);
        }
    }

    fn open_all(&self, mut last: [u8; 16], data: &mut [u8]) {
        for part in data.chunks_exact_mut(16) {
            let mut block: [u8; 16] = core::array::from_fn(|at| part[at]);
            let own = block;
            self.open(&mut block);
            add(&mut block, &last);
            part.copy_from_slice(&block);
            last = own;
        }
    }
}

fn add(block: &mut [u8; 16], other: &[u8]) {
    block.iter_mut().zip(other).for_each(|(byte, other)| *byte ^= other);
}

/// O primeiro bloco traz por onde se começa, e o último diz quanto sobra.
fn aes(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Some((first, rest)) = data.split_first_chunk::<16>() else { return Vec::new() };
    let mut out = rest[..rest.len() / 16 * 16].to_vec();
    Aes::new(key).open_all(*first, &mut out);
    let extra = out.last().map_or(0, |extra| usize::from(*extra));
    if (1..=16).contains(&extra) {
        out.truncate(out.len() - extra);
    }
    out
}

/// A conta da versão 6, feita para demorar a quem experimenta palavras-passe.
fn slow(password: &[u8], salt: &[u8], extra: &[u8]) -> [u8; 32] {
    let mut key = sha256(&[password, salt, extra].concat()).to_vec();
    let mut round = 0;
    loop {
        let mut data = [password, &key, extra].concat().repeat(64);
        Aes::new(&key[..16]).seal_all(core::array::from_fn(|at| key[16 + at]), &mut data);
        key = match data[..16].iter().map(|byte| u32::from(*byte)).sum::<u32>() % 3 {
            0 => sha256(&data).to_vec(),
            1 => sha384(&data).to_vec(),
            _ => sha512(&data).to_vec(),
        };
        round += 1;
        if round >= 64 && u32::from(data[data.len() - 1]) <= round - 32 {
            return core::array::from_fn(|at| key[at]);
        }
    }
}

impl Lock {
    /// `map` é o que o PDF diz da fechadura, já sem ligações, e `id` o número dele.
    pub fn new(map: &Map, id: &[u8], password: &[u8]) -> Result<Lock, Trouble> {
        let whole = |name: &str| map.raw(name).whole().unwrap_or(0);
        let (version, revision) = (whole("V"), whole("R"));
        if map.raw("Filter").name() != Some("Standard") || !(1..=6).contains(&revision) {
            return Err(Trouble::Unknown);
        }
        let way = |name: &str| {
            let kind = map.raw(name).name().unwrap_or("Identity");
            let inside = map.raw("CF").map().and_then(|all| all.raw(kind).map().cloned());
            match inside.as_ref().and_then(|inside| inside.raw("CFM").name()) {
                Some("V2") => Way::Stream,
                Some("AESV2") => Way::Mixed,
                Some("AESV3") => Way::Whole,
                _ => Way::Open,
            }
        };
        let (texts, flows) = match version {
            1..=3 => (Way::Stream, Way::Stream),
            4 | 5 => (way("StrF"), way("StmF")),
            _ => return Err(Trouble::Unknown),
        };
        let bytes = |name: &str| map.raw(name).text().unwrap_or(&[]).to_vec();
        let (owner, user) = (bytes("O"), bytes("U"));
        if revision >= 5 {
            let key = strong(map, revision, password, &owner, &user).ok_or(Trouble::Password)?;
            return Ok(Lock { key, texts, flows });
        }
        let size = if revision == 2 { 5 } else { (map.raw("Length").size().unwrap_or(if version == 4 { 128 } else { 40 }) / 8).clamp(5, 16) };
        let filled = |password: &[u8]| -> Vec<u8> { password.iter().chain(&FILLING).take(32).copied().collect() };
        let make = |password: &[u8]| {
            let mut all = filled(password);
            all.extend(owner.iter().take(32));
            all.extend((whole("P") as u32).to_le_bytes());
            all.extend(id);
            if revision >= 4 && *map.raw("EncryptMetadata") == Thing::Yes(false) {
                all.extend([0xff; 4]);
            }
            let mut key = md5(&all);
            if revision >= 3 {
                (0..50).for_each(|_| key = md5(&key[..size]));
            }
            key[..size].to_vec()
        };
        let fits = |key: &[u8]| {
            if revision == 2 {
                let mut all = FILLING;
                rc4(key, &mut all);
                return user.starts_with(&all);
            }
            let mut all = md5(&[&FILLING, id].concat());
            for step in 0..20 {
                rc4(&key.iter().map(|byte| byte ^ step).collect::<Vec<u8>>(), &mut all);
            }
            user.starts_with(&all)
        };
        let key = make(password);
        if fits(&key) {
            return Ok(Lock { key, texts, flows });
        }
        // Pode ser a de quem o fechou, que guarda lá dentro a outra.
        let mut own = md5(&filled(password));
        if revision >= 3 {
            (0..50).for_each(|_| own = md5(&own));
        }
        let mut other: Vec<u8> = owner.iter().take(32).copied().collect();
        for step in (0..if revision == 2 { 1 } else { 20 }).rev() {
            rc4(&own[..size].iter().map(|byte| byte ^ step).collect::<Vec<u8>>(), &mut other);
        }
        let key = make(&other);
        if fits(&key) { Ok(Lock { key, texts, flows }) } else { Err(Trouble::Password) }
    }

    pub fn open_text(&self, id: u32, part: u16, data: &[u8]) -> Vec<u8> {
        self.open(self.texts, id, part, data)
    }

    pub fn open_flow(&self, id: u32, part: u16, data: &[u8]) -> Vec<u8> {
        self.open(self.flows, id, part, data)
    }

    fn open(&self, way: Way, id: u32, part: u16, data: &[u8]) -> Vec<u8> {
        let mixed = |salt: &[u8]| {
            let mut all = self.key.clone();
            all.extend(&id.to_le_bytes()[..3]);
            all.extend(part.to_le_bytes());
            all.extend(salt);
            md5(&all)
        };
        let size = (self.key.len() + 5).min(16);
        match way {
            Way::Open => data.to_vec(),
            Way::Stream => {
                let mut out = data.to_vec();
                rc4(&mixed(&[])[..size], &mut out);
                out
            }
            Way::Mixed => aes(&mixed(b"sAlT"), data),
            Way::Whole => aes(&self.key, data),
        }
    }
}

/// As versões 5 e 6: a chave verdadeira vem fechada com uma feita da palavra-passe.
fn strong(map: &Map, revision: i64, password: &[u8], owner: &[u8], user: &[u8]) -> Option<Vec<u8>> {
    let password = &password[..password.len().min(127)];
    let mix = |salt: &[u8], extra: &[u8]| if revision == 5 { sha256(&[password, salt, extra].concat()) } else { slow(password, salt, extra) };
    let whole = user.get(..48)?;
    for (own, extra, name) in [(user, &[][..], "UE"), (owner, whole, "OE")] {
        let own = own.get(..48)?;
        if mix(&own[32..40], extra) == own[..32] {
            let mut key = map.raw(name).text()?.get(..32)?.to_vec();
            Aes::new(&mix(&own[40..48], extra)).open_all([0; 16], &mut key);
            return Some(key);
        }
    }
    None
}
