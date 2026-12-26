//! Abre um ficheiro de letras. Lá dentro há várias tabelas, cada uma com um nome de quatro
//! letras: num TTF ou OTF vêm à vista, num WOFF cada uma vem comprimida à parte, e num WOFF2
//! vão todas juntas, com os desenhos das letras escritos de outra maneira.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::brotli;
use crate::picture::inflate;

pub type Tables = BTreeMap<[u8; 4], Vec<u8>>;

/// Quanto podem ocupar as tabelas todas.
const LIMIT: usize = 12 << 20;
/// As que servem para alguma coisa aqui. As outras nem se guardam.
const USED: [&[u8; 4]; 17] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"OS/2", b"glyf", b"loca", b"CFF ", b"GPOS", b"GSUB", b"kern", b"fvar", b"avar", b"gvar", b"post", b"GDEF",
];

/// Lê números seguidos, dos que têm primeiro o byte maior.
pub struct Reader<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Reader { data, at }
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let part = self.data.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(part)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|part| part[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|part| u16::from_be_bytes([part[0], part[1]]))
    }

    pub fn i16(&mut self) -> Option<i16> {
        self.u16().map(|value| value as i16)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|part| u32::from_be_bytes([part[0], part[1], part[2], part[3]]))
    }

    fn tag(&mut self) -> Option<[u8; 4]> {
        self.take(4)?.try_into().ok()
    }

    /// Um número em bocados de sete bits.
    fn long(&mut self) -> Option<usize> {
        let mut value = 0u32;
        for step in 0..5 {
            let byte = self.u8()?;
            if step == 0 && byte == 0x80 || value >> 25 != 0 {
                return None;
            }
            value = value << 7 | u32::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Some(value as usize);
            }
        }
        None
    }

    /// Um número pequeno num byte, ou maior em dois ou três.
    fn short(&mut self) -> Option<usize> {
        Some(match self.u8()? {
            253 => self.u16()?.into(),
            254 => usize::from(self.u8()?) + 506,
            255 => usize::from(self.u8()?) + 253,
            small => small.into(),
        })
    }
}

pub fn open(data: &[u8]) -> Option<Tables> {
    match data.get(..4)? {
        b"wOF2" => second(data),
        b"wOFF" => first(data),
        [0, 1, 0, 0] | b"OTTO" | b"true" => bare(data),
        _ => None,
    }
}

fn keep(tables: &mut Tables, tag: [u8; 4], data: Vec<u8>) {
    if USED.contains(&&tag) {
        tables.insert(tag, data);
    }
}

fn bare(data: &[u8]) -> Option<Tables> {
    let mut reader = Reader::new(data, 4);
    let count = reader.u16()?;
    reader.at = 12;
    let mut tables = Tables::new();
    for _ in 0..count {
        let (tag, _, at, len) = (reader.tag()?, reader.u32()?, reader.u32()? as usize, reader.u32()? as usize);
        // Uma tabela que não faz falta pode estar estragada.
        if let Some(own) = data.get(at..at.checked_add(len)?) {
            keep(&mut tables, tag, own.to_vec());
        }
    }
    Some(tables)
}

fn first(data: &[u8]) -> Option<Tables> {
    let mut reader = Reader::new(data, 12);
    let count = reader.u16()?;
    reader.at = 44;
    let mut tables = Tables::new();
    let mut room = LIMIT;
    for _ in 0..count {
        let (tag, at, packed, len, _) = (reader.tag()?, reader.u32()? as usize, reader.u32()? as usize, reader.u32()? as usize, reader.u32()?);
        if !USED.contains(&&tag) {
            continue;
        }
        room = room.checked_sub(len)?;
        let own = data.get(at..at.checked_add(packed)?)?;
        let own = if packed < len { inflate::zlib(own, len)? } else { own.to_vec() };
        keep(&mut tables, tag, own);
    }
    Some(tables)
}

/// Os nomes mais usados vêm só com o número nesta lista.
const TAGS: &[u8; 63 * 4] = b"cmapheadhheahmtxmaxpnameOS/2postcvt fpgmglyflocaprepCFF VORGEBDTEBLCgasphdmxkernLTSHPCLTVDMXvheavmtxBASEGDEFGPOSGSUBEBSCJSTFMATHCBDTCBLCCOLRCPALSVG sbixacntavarbdatblocbslncvarfdscfeatfmtxfvargvarhstyjustlcarmortmorxopbdproptrakZapfSilfGlatGlocFeatSill";

fn second(data: &[u8]) -> Option<Tables> {
    let mut reader = Reader::new(data, 4);
    // Várias letras no mesmo ficheiro não são para a internet.
    if &reader.tag()? == b"ttcf" {
        return None;
    }
    reader.at = 12;
    let count = reader.u16()?;
    reader.at = 20;
    let packed = reader.u32()? as usize;
    reader.at = 48;
    let mut list = Vec::new();
    let mut whole = 0usize;
    for _ in 0..count {
        let flags = reader.u8()?;
        let tag = match usize::from(flags & 63) {
            63 => reader.tag()?,
            known => TAGS[4 * known..4 * known + 4].try_into().ok()?,
        };
        let len = reader.long()?;
        let is_shape = matches!(&tag, b"glyf" | b"loca");
        let is_turned = if is_shape { flags >> 6 != 3 } else { flags >> 6 != 0 };
        let stored = if is_turned { reader.long()? } else { len };
        list.push((tag, whole..whole.checked_add(stored)?, is_turned));
        whole += stored;
    }
    if whole > LIMIT {
        return None;
    }
    let all = brotli::unpack(reader.take(packed)?, whole)?;
    let mut tables = Tables::new();
    let (mut widths, mut is_rebuilt) = (None, false);
    for (tag, range, is_turned) in list {
        let own = all.get(range)?;
        match &tag {
            _ if !is_turned => keep(&mut tables, tag, own.to_vec()),
            b"glyf" => {
                let (glyphs, places) = shapes(own)?;
                tables.insert(*b"glyf", glyphs);
                tables.insert(*b"loca", places);
                is_rebuilt = true;
            }
            b"hmtx" => widths = Some(own),
            // O sítio de cada letra já se fez com as letras.
            _ => {}
        }
    }
    if let Some(own) = widths {
        // Só interessa a largura. O que falta diz onde começa a tinta, e isso vê-se no desenho.
        let count = Reader::new(tables.get(b"hhea")?, 34).u16()?;
        let mut reader = Reader::new(own, 1);
        let mut out = Vec::with_capacity(4 * usize::from(count));
        for _ in 0..count {
            out.extend_from_slice(reader.take(2)?);
            out.extend_from_slice(&[0, 0]);
        }
        tables.insert(*b"hmtx", out);
    }
    if is_rebuilt {
        // Agora os sítios das letras são números de quatro bytes.
        tables.get_mut(b"head")?.get_mut(50..52)?.copy_from_slice(&[0, 1]);
    }
    Some(tables)
}

/// Quanto se anda até ao ponto seguinte, e se ele está mesmo na linha. Os passos pequenos vêm
/// em menos bytes: os sete bits de `flag` dizem como.
fn step(flag: u8, reader: &mut Reader<'_>) -> Option<(i32, i32, bool)> {
    let kind = i32::from(flag & 0x7f);
    let sign = |bits: i32, value: i32| if bits & 1 != 0 { value } else { -value };
    let mut byte = || reader.u8().map(i32::from);
    let first = byte()?;
    let (x, y) = match kind {
        0..=9 => (0, sign(kind, ((kind & 14) << 7) + first)),
        10..=19 => (sign(kind, (((kind - 10) & 14) << 7) + first), 0),
        20..=83 => {
            let base = kind - 20;
            (sign(kind, 1 + (base & 0x30) + (first >> 4)), sign(kind >> 1, 1 + ((base & 0x0c) << 2) + (first & 15)))
        }
        84..=119 => {
            let base = kind - 84;
            (sign(kind, 1 + ((base / 12) << 8) + first), sign(kind >> 1, 1 + ((base % 12 >> 2) << 8) + byte()?))
        }
        120..=123 => {
            let middle = byte()?;
            (sign(kind, (first << 4) + (middle >> 4)), sign(kind >> 1, ((middle & 15) << 8) + byte()?))
        }
        _ => (sign(kind, (first << 8) + byte()?), sign(kind >> 1, (byte()? << 8) + byte()?)),
    };
    Some((x, y, flag & 0x80 == 0))
}

/// Volta a escrever os desenhos das letras como num TTF: a tabela `glyf` e a `loca`.
fn shapes(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut head = Reader::new(data, 4);
    let count = usize::from(head.u16()?);
    head.at = 8;
    let mut at = 36;
    let mut parts = [0usize; 7];
    for part in &mut parts {
        *part = at;
        at += head.u32()? as usize;
    }
    let [mut contours, mut points, mut flags, mut glyphs, mut joined, mut boxes, _] = parts.map(|at| Reader::new(data, at));
    // Um bit por letra diz se a caixa dela vem escrita.
    let marks = boxes.take(count.div_ceil(32) * 4)?;
    let mut out: Vec<u8> = Vec::with_capacity(data.len() * 2);
    let mut places = Vec::with_capacity(4 * count + 4);
    for glyph in 0..count {
        places.extend_from_slice(&(out.len() as u32).to_be_bytes());
        let number = contours.i16()?;
        let is_boxed = marks[glyph / 8] & (0x80 >> (glyph % 8)) != 0;
        let area = if is_boxed { boxes.take(8)? } else { &[0; 8] };
        if number == 0 {
            continue;
        }
        out.extend_from_slice(&number.to_be_bytes());
        out.extend_from_slice(area);
        if number < 0 {
            // Feita de outras letras: vem como no TTF.
            let from = joined.at;
            while part(&mut joined)? {}
            out.extend_from_slice(&data[from..joined.at]);
        } else {
            let mut total = 0usize;
            for _ in 0..number {
                total += points.short()?;
                out.extend_from_slice(&(total.checked_sub(1)? as u16).to_be_bytes());
            }
            // Sem as instruções, que aqui não servem para nada.
            out.extend_from_slice(&[0, 0]);
            let mut steps = Vec::with_capacity(total.min(1 << 16));
            for _ in 0..total {
                steps.push(step(flags.u8()?, &mut glyphs)?);
            }
            out.extend(steps.iter().map(|step| u8::from(step.2)));
            steps.iter().for_each(|step| out.extend_from_slice(&(step.0 as i16).to_be_bytes()));
            steps.iter().for_each(|step| out.extend_from_slice(&(step.1 as i16).to_be_bytes()));
            glyphs.short()?;
        }
        out.resize(out.len().next_multiple_of(4), 0);
        if out.len() > LIMIT {
            return None;
        }
    }
    places.extend_from_slice(&(out.len() as u32).to_be_bytes());
    Some((out, places))
}

/// Salta um bocado de uma letra feita de outras. Diz se há mais.
fn part(reader: &mut Reader<'_>) -> Option<bool> {
    let flags = reader.u16()?;
    let size = 2 + if flags & 1 != 0 { 4 } else { 2 }
        + match flags {
            _ if flags & 0x08 != 0 => 2,
            _ if flags & 0x40 != 0 => 4,
            _ if flags & 0x80 != 0 => 8,
            _ => 0,
        };
    reader.take(size)?;
    Some(flags & 0x20 != 0)
}
