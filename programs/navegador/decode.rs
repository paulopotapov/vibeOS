//! O corpo que vem comprimido (`Content-Encoding`), aberto à medida que chega.

use alloc::vec::Vec;

use super::faces::brotli::Unpacker;
use super::picture::inflate::Inflater;

/// Quanto pode dar um só bloco depois de aberto.
const BLOCK: usize = 32 << 20;

/// O que se diz aos servidores que se sabe abrir.
pub const ACCEPTED: &str = "gzip, deflate, br";

pub enum Decoder {
    /// O `head` junta o princípio até se saber onde começam os dados.
    Gzip { head: Vec<u8>, inner: Inflater, is_past_head: bool },
    Zlib { head: Vec<u8>, inner: Inflater, is_past_head: bool },
    Brotli(Unpacker),
}

impl Decoder {
    /// Nada, se o corpo vier como está.
    pub fn for_encoding(name: &str) -> Option<Self> {
        match &name.trim().to_ascii_lowercase()[..] {
            "gzip" | "x-gzip" => Some(Self::Gzip { head: Vec::new(), inner: Inflater::default(), is_past_head: false }),
            "deflate" => Some(Self::Zlib { head: Vec::new(), inner: Inflater::default(), is_past_head: false }),
            "br" => Some(Self::Brotli(Unpacker::default())),
            _ => None,
        }
    }

    pub fn push(&mut self, data: &[u8]) {
        match self {
            Self::Brotli(inner) => inner.push(data),
            Self::Gzip { head, inner, is_past_head } => match *is_past_head {
                true => inner.push(data),
                false => {
                    head.extend_from_slice(data);
                    if let Some(at) = gzip_start(head) {
                        *is_past_head = true;
                        inner.push(&head[at..]);
                    }
                }
            },
            Self::Zlib { head, inner, is_past_head } => match *is_past_head {
                true => inner.push(data),
                false => {
                    head.extend_from_slice(data);
                    if head.len() >= 2 {
                        *is_past_head = true;
                        // Há quem mande sem o cabeçalho que a norma pede.
                        let has_head = head[0] & 15 == 8 && u16::from_be_bytes([head[0], head[1]]) % 31 == 0;
                        inner.push(&head[if has_head { 2 } else { 0 }..]);
                    }
                }
            },
        }
    }

    /// Junta a `out` o que já se consegue ler. `None` se vier estragado.
    pub fn pull(&mut self, out: &mut Vec<u8>) -> Option<()> {
        match self {
            Self::Brotli(inner) => inner.pull(out, BLOCK),
            Self::Gzip { inner, is_past_head, .. } | Self::Zlib { inner, is_past_head, .. } => match *is_past_head {
                true => inner.pull(out, BLOCK),
                false => Some(()),
            },
        }
    }

    /// Um corpo que já cá está todo.
    pub fn whole(mut self, data: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        self.push(data);
        self.pull(&mut out)?;
        Some(out)
    }
}

/// Onde acaba o cabeçalho de um gzip (RFC 1952), se já cá estiver todo.
fn gzip_start(data: &[u8]) -> Option<usize> {
    let flags = *data.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + usize::from(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
    }
    // O nome e o comentário acabam num zero.
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += data.get(at..)?.iter().position(|byte| *byte == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    (at <= data.len()).then_some(at)
}
