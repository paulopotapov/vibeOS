//! Lê um programa em formato ELF: que partes tem e onde quer cada uma. O ficheiro
//! pode vir de qualquer lado, por isso não se confia em nada do que ele diz.

use alloc::vec::Vec;

/// Uma parte do programa, para pôr em memória.
#[derive(Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub address: usize,
    /// O que vem do ficheiro; o resto, até `size`, fica a zeros.
    pub data: &'a [u8],
    pub size: usize,
    pub writable: bool,
    pub executable: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Program<'a> {
    pub entry: usize,
    pub segments: Vec<Segment<'a>>,
}

const LOAD: u32 = 1;
const EXECUTABLE: u32 = 1;
const WRITABLE: u32 = 2;
/// Tamanho de cada descrição de uma parte, e quantas se aceitam.
const HEADER: usize = 56;
const MAX_SEGMENTS: usize = 16;

fn number(data: &[u8], at: usize, size: usize) -> Option<u64> {
    let bytes = data.get(at..at.checked_add(size)?)?;
    Some(bytes.iter().rev().fold(0, |value, byte| value << 8 | u64::from(*byte)))
}

pub fn parse(data: &[u8]) -> Option<Program<'_>> {
    let word = |at| Some(number(data, at, 4)? as u32);
    let long = |at| usize::try_from(number(data, at, 8)?).ok();
    // 64 bits, little-endian, executável, para ARM64.
    if !data.starts_with(b"\x7fELF\x02\x01\x01") || number(data, 16, 4)? != 2 | 183 << 16 {
        return None;
    }
    let (table, size, count) = (long(32)?, number(data, 54, 2)? as usize, number(data, 56, 2)? as usize);
    if size != HEADER || count > MAX_SEGMENTS {
        return None;
    }
    let mut segments = Vec::new();
    for index in 0..count {
        let at = table.checked_add(index * HEADER)?;
        if word(at)? != LOAD {
            continue;
        }
        let flags = word(at.checked_add(4)?)?;
        let (offset, address) = (long(at + 8)?, long(at + 16)?);
        let (in_file, size) = (long(at + 32)?, long(at + 40)?);
        if in_file > size {
            return None;
        }
        if size == 0 {
            continue;
        }
        address.checked_add(size)?;
        segments.push(Segment {
            address,
            data: data.get(offset..offset.checked_add(in_file)?)?,
            size,
            writable: flags & WRITABLE != 0,
            executable: flags & EXECUTABLE != 0,
        });
    }
    Some(Program { entry: long(24)?, segments })
}
