//! Lê e faz ficheiros .zip. O que está escrito num que veio da internet não é de fiar: os
//! tamanhos são confirmados, e um nome nunca pode apontar para fora da pasta.

use alloc::string::String;
use alloc::vec::Vec;

use crate::crc::crc32;
use crate::picture::inflate::inflate;
use crate::picture_writer::deflate;

/// Quanto pode ocupar cada ficheiro, e quantos pode haver.
const MAX_FILE: usize = 32 << 20;
const MAX_ENTRIES: usize = 20_000;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// O nome está em UTF-8.
const UTF8: u16 = 1 << 11;
const ENCRYPTED: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    NotZip,
    Broken,
    /// Tem palavra-passe, ou uma compressão que não se conhece.
    Unknown,
    TooBig,
}

#[derive(Debug)]
pub struct Entry {
    /// Limpo: sem `/` no princípio nem `..`.
    pub path: String,
    pub is_directory: bool,
    pub size: usize,
    method: u16,
    flags: u16,
    packed: usize,
    sum: u32,
    at: usize,
}

fn short(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn long(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// As partes do nome que servem para um caminho. `None` se tentar sair da pasta.
fn clean(name: &str) -> Option<String> {
    let mut path = String::new();
    // Alguns programas antigos do Windows escrevem as barras ao contrário.
    for part in name.split(['/', '\\']).filter(|part| !matches!(*part, "" | ".")) {
        if part == ".." || part.contains(char::is_control) {
            return None;
        }
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(part);
    }
    (!path.is_empty()).then_some(path)
}

/// O que há lá dentro, pela lista que está no fim do ficheiro.
pub fn list(data: &[u8]) -> Result<Vec<Entry>, Error> {
    // Depois do fim ainda pode haver um comentário, com 64 KiB no máximo.
    let last = data.len().checked_sub(22).ok_or(Error::NotZip)?;
    let is_end = |at: &usize| long(data, *at) == Some(END) && short(data, at + 20).is_some_and(|len| at + 22 + usize::from(len) <= data.len());
    let end = (last.saturating_sub(65_535)..=last).rev().find(is_end).ok_or(Error::NotZip)?;
    let count = usize::from(short(data, end + 10).ok_or(Error::Broken)?);
    if count > MAX_ENTRIES {
        return Err(Error::TooBig);
    }
    let mut at = long(data, end + 16).ok_or(Error::Broken)? as usize;
    let mut entries = Vec::new();
    for _ in 0..count {
        let (entry, next) = read_entry(data, at).ok_or(Error::Broken)?;
        entries.extend(entry);
        at = next;
    }
    Ok(entries)
}

/// Uma linha da lista, e onde começa a seguinte. Os Mac juntam lixo que não interessa.
fn read_entry(data: &[u8], at: usize) -> Option<(Option<Entry>, usize)> {
    if long(data, at)? != CENTRAL {
        return None;
    }
    let lengths = [28, 30, 32].map(|place| short(data, at + place).map(usize::from));
    let [name_len, extra, comment] = [lengths[0]?, lengths[1]?, lengths[2]?];
    let name = data.get(at + 46..at + 46 + name_len)?;
    let next = at + 46 + name_len + extra + comment;
    let flags = short(data, at + 8)?;
    let name = String::from_utf8_lossy(name);
    if name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") {
        return Some((None, next));
    }
    let entry = Entry {
        path: clean(&name)?,
        is_directory: name.ends_with(['/', '\\']),
        size: long(data, at + 24)? as usize,
        method: short(data, at + 10)?,
        flags,
        packed: long(data, at + 20)? as usize,
        sum: long(data, at + 16)?,
        at: long(data, at + 42)? as usize,
    };
    Some((Some(entry), next))
}

/// O conteúdo de um ficheiro, já confirmado.
pub fn extract(data: &[u8], entry: &Entry) -> Result<Vec<u8>, Error> {
    if entry.flags & ENCRYPTED != 0 {
        return Err(Error::Unknown);
    }
    if entry.size > MAX_FILE {
        return Err(Error::TooBig);
    }
    let packed = packed(data, entry).ok_or(Error::Broken)?;
    let content = match entry.method {
        STORED => Vec::from(packed),
        DEFLATED => inflate(packed, entry.size).ok_or(Error::Broken)?,
        _ => return Err(Error::Unknown),
    };
    if content.len() == entry.size && crc32(&[&content]) == entry.sum { Ok(content) } else { Err(Error::Broken) }
}

fn packed<'a>(data: &'a [u8], entry: &Entry) -> Option<&'a [u8]> {
    if long(data, entry.at)? != LOCAL {
        return None;
    }
    // O nome repete-se aqui, e o resto pode ter outro tamanho.
    let start = entry.at + 30 + usize::from(short(data, entry.at + 26)?) + usize::from(short(data, entry.at + 28)?);
    data.get(start..start.checked_add(entry.packed)?)
}

/// Um .zip a ser feito.
#[derive(Default)]
pub struct Writer {
    out: Vec<u8>,
    list: Vec<u8>,
    count: u16,
}

impl Writer {
    /// Junta um ficheiro, ou uma pasta se o nome acabar em `/`. `time` é a data como os .zip
    /// a escrevem. Falso se já não couber.
    pub fn add(&mut self, name: &str, content: &[u8], time: u32) -> bool {
        let (Ok(size), Ok(name_len), Ok(at)) = (u32::try_from(content.len()), u16::try_from(name.len()), u32::try_from(self.out.len())) else {
            return false;
        };
        if usize::from(self.count) == MAX_ENTRIES || content.len() > MAX_FILE {
            return false;
        }
        let small = deflate(content);
        // Uma fotografia já vem apertada: só ficava maior.
        let (method, packed) = if small.len() < content.len() { (DEFLATED, &small[..]) } else { (STORED, content) };
        let mut shared = Vec::new();
        [20, UTF8, method].iter().for_each(|value| shared.extend(value.to_le_bytes()));
        [time, crc32(&[content]), packed.len() as u32, size].iter().for_each(|value| shared.extend(value.to_le_bytes()));
        shared.extend(name_len.to_le_bytes());
        shared.extend([0; 2]);
        self.out.extend(LOCAL.to_le_bytes());
        self.out.extend(&shared);
        self.out.extend(name.as_bytes());
        self.out.extend(packed);
        self.list.extend(CENTRAL.to_le_bytes());
        self.list.extend(20u16.to_le_bytes());
        self.list.extend(&shared);
        // Sem comentário nem mais discos; o que é uma pasta diz-se à moda do Windows.
        self.list.extend([0; 6]);
        self.list.extend((u32::from(name.ends_with('/')) << 4).to_le_bytes());
        self.list.extend(at.to_le_bytes());
        self.list.extend(name.as_bytes());
        self.count += 1;
        true
    }

    pub fn finish(mut self) -> Vec<u8> {
        let at = self.out.len() as u32;
        self.out.extend(&self.list);
        self.out.extend(END.to_le_bytes());
        self.out.extend([0; 4]);
        [self.count; 2].iter().for_each(|value| self.out.extend(value.to_le_bytes()));
        [self.list.len() as u32, at].iter().for_each(|value| self.out.extend(value.to_le_bytes()));
        self.out.extend([0; 2]);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut zip = Writer::default();
        assert!(zip.add("pasta/", b"", 0));
        assert!(zip.add("pasta/olá.txt", &b"abc ".repeat(500), 0));
        assert!(zip.add("curto", b"x", 0));
        zip.finish()
    }

    #[test]
    fn what_goes_in_comes_out() {
        let data = sample();
        assert!(data.len() < 500);
        let entries = list(&data).unwrap();
        assert_eq!(entries.iter().map(|entry| (entry.path.as_str(), entry.is_directory)).collect::<Vec<_>>(), [("pasta", true), ("pasta/olá.txt", false), ("curto", false)]);
        assert_eq!(extract(&data, &entries[1]).unwrap(), b"abc ".repeat(500));
        assert_eq!(extract(&data, &entries[2]).unwrap(), b"x");
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xcbf4_3926);
        assert_eq!(list(b"nada disto e um zip, nem de perto").unwrap_err(), Error::NotZip);
    }

    #[test]
    fn names_stay_inside() {
        assert_eq!(clean("/a//./b\\c").as_deref(), Some("a/b/c"));
        assert_eq!((clean("a/../../b"), clean("/"), clean("a\nb")), (None, None, None));
        let mut zip = Writer::default();
        zip.add("../fora", b"x", 0);
        assert_eq!(list(&zip.finish()).unwrap_err(), Error::Broken);
    }

    #[test]
    fn broken_ones_are_harmless() {
        let good = sample();
        for at in 0..good.len() {
            for value in [0, 0xff, good[at] ^ 1] {
                let mut data = good.clone();
                data[at] = value;
                for entry in list(&data).into_iter().flatten() {
                    let _ = extract(&data, &entry);
                }
            }
            assert!(list(&good[..at]).is_err());
        }
    }
}
