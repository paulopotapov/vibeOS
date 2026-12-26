//! As maneiras de guardar dados num PDF: comprimidos, ou escritos só com letras. Podem vir
//! umas em cima das outras. As das fotografias ficam para `photos`.

use alloc::vec::Vec;

use super::things::{hex, is_space, Map, Thing};
use crate::picture::inflate;

/// Quanto pode ocupar um bocado de dados depois de aberto.
const LIMIT: usize = 64 << 20;

/// Desfaz esta maneira de guardar. `None` se não a conhecer: é a de uma fotografia.
pub fn undo(name: &str, data: &[u8], options: &Map) -> Option<Vec<u8>> {
    Some(match name {
        "FlateDecode" | "Fl" => guessed(unzip(data), options),
        "LZWDecode" | "LZW" => guessed(lzw(data, options.raw("EarlyChange").whole() != Some(0)), options),
        "ASCIIHexDecode" | "AHx" => {
            let digits: Vec<u8> = data.iter().take_while(|byte| **byte != b'>').filter_map(|byte| hex(*byte)).collect();
            digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0)).collect()
        }
        "ASCII85Decode" | "A85" => five(data),
        "RunLengthDecode" | "RL" => runs(data),
        _ => return None,
    })
}

/// Um programa que se enganou no princípio ou no fim não estraga o resto.
fn unzip(data: &[u8]) -> Vec<u8> {
    let start = data.iter().position(|byte| !is_space(*byte)).unwrap_or(0);
    let mut out = Vec::new();
    for start in [0, start] {
        let data = &data[start..];
        let is_marked = data.len() > 2 && data[0] & 15 == 8 && u16::from_be_bytes([data[0], data[1]]) % 31 == 0;
        out.clear();
        let _ = inflate::inflate_into(if is_marked { &data[2..] } else { data }, LIMIT, &mut out);
        if !out.is_empty() {
            break;
        }
    }
    out
}

/// Cada código é uma letra ou uma sequência que já apareceu, e vão ficando mais compridos.
fn lzw(data: &[u8], is_early: bool) -> Vec<u8> {
    const CLEAR: usize = 256;
    const END: usize = 257;
    let mut out: Vec<u8> = Vec::new();
    // Onde está cada sequência no que já se escreveu, e que tamanho tem.
    let mut known: Vec<(usize, usize)> = Vec::new();
    let (mut bits, mut count, mut size) = (0u32, 0, 9);
    let mut last: Option<(usize, usize)> = None;
    for byte in data {
        bits = bits << 8 | u32::from(*byte);
        count += 8;
        if count < size {
            continue;
        }
        count -= size;
        let code = (bits >> count) as usize & ((1 << size) - 1);
        match code {
            CLEAR => {
                known.clear();
                (size, last) = (9, None);
                continue;
            }
            END => break,
            _ => {}
        }
        let start = out.len();
        let len = if code < 256 {
            out.push(code as u8);
            1
        } else {
            let (from, len) = match (known.get(code - 258), last) {
                (Some(found), _) => *found,
                // A que se está agora a fazer: a anterior mais a primeira letra dela.
                (None, Some((from, len))) if code - 258 == known.len() => (from, len + 1),
                _ => break,
            };
            if out.len() + len > LIMIT {
                break;
            }
            for at in from..from + len {
                out.push(out[at]);
            }
            len
        };
        if let Some((from, len)) = last {
            if known.len() < 4096 - 258 {
                known.push((from, len + 1));
            }
        }
        last = Some((start, len));
        let next = known.len() + 258 + usize::from(is_early) + 1;
        size = if next > 2048 { 12 } else if next > 1024 { 11 } else if next > 512 { 10 } else { 9 };
    }
    out
}

/// Quatro bytes em cada cinco letras.
fn five(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 5 * 4);
    let (mut value, mut count) = (0u32, 0);
    for byte in data {
        match byte {
            b'z' if count == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                value = value.wrapping_mul(85).wrapping_add(u32::from(byte - b'!'));
                count += 1;
                if count == 5 {
                    out.extend(value.to_be_bytes());
                    (value, count) = (0, 0);
                }
            }
            b'~' => break,
            _ => {}
        }
    }
    if count > 1 {
        for _ in count..5 {
            value = value.wrapping_mul(85).wrapping_add(84);
        }
        out.extend(&value.to_be_bytes()[..count - 1]);
    }
    out
}

fn runs(data: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(len) = data.get(at).map(|len| usize::from(*len)) {
        at += 1;
        match len {
            0..=127 => {
                let end = (at + len + 1).min(data.len());
                out.extend(&data[at..end]);
                at = end;
            }
            128 => break,
            _ => {
                let Some(byte) = data.get(at).filter(|_| out.len() < LIMIT) else { break };
                out.resize(out.len() + 257 - len, *byte);
                at += 1;
            }
        }
    }
    out
}

/// Antes de comprimir, cada byte pode ter sido trocado pela diferença para os vizinhos.
fn guessed(mut data: Vec<u8>, options: &Map) -> Vec<u8> {
    let get = |name: &str, usual: usize| options.raw(name).size().unwrap_or(usual);
    let kind = get("Predictor", 1);
    let (colors, bits, columns) = (get("Colors", 1).clamp(1, 64), get("BitsPerComponent", 8).clamp(1, 16), get("Columns", 1).clamp(1, 1 << 20));
    let step = (colors * bits).div_ceil(8);
    let line = (colors * bits * columns).div_ceil(8);
    if kind == 2 {
        for row in data.chunks_mut(line) {
            match bits {
                8 => (step..row.len()).for_each(|at| row[at] = row[at].wrapping_add(row[at - step])),
                16 => {
                    for at in (step..row.len().saturating_sub(1)).step_by(2) {
                        let sum = u16::from_be_bytes([row[at], row[at + 1]]).wrapping_add(u16::from_be_bytes([row[at - step], row[at - step + 1]]));
                        row[at..at + 2].copy_from_slice(&sum.to_be_bytes());
                    }
                }
                _ => {}
            }
        }
        return data;
    }
    if kind < 10 {
        return data;
    }
    // Cada linha começa por um byte que diz com que vizinho se fez a conta.
    let rows = data.len().div_ceil(line + 1);
    let mut out = alloc::vec![0; rows * line];
    let mut end = 0;
    for (index, row) in data.chunks(line + 1).enumerate() {
        let (before, here) = out.split_at_mut(index * line);
        let here = &mut here[..row.len() - 1];
        end += here.len();
        here.copy_from_slice(&row[1..]);
        let up = |at: usize| if index > 0 { before[(index - 1) * line + at] } else { 0 };
        for at in 0..here.len() {
            let left = if at >= step { here[at - step] } else { 0 };
            let guess = match row[0] {
                1 => left,
                2 => up(at),
                3 => ((u16::from(left) + u16::from(up(at))) / 2) as u8,
                4 => nearest(left, up(at), if at >= step { up(at - step) } else { 0 }),
                _ => break,
            };
            here[at] = here[at].wrapping_add(guess);
        }
    }
    out.truncate(end);
    out
}

/// Dos três vizinhos, o mais parecido com o que se espera.
fn nearest(left: u8, up: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, up, corner].map(i32::from);
    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    if pa <= pb && pa <= pc { left } else if pb <= pc { up } else { corner }
}

/// O nome de cada maneira usada, por ordem, e o que se disse dela.
pub fn chain(filter: &Thing, options: &Thing) -> Vec<(alloc::rc::Rc<str>, alloc::rc::Rc<Map>)> {
    let options = |at: usize| match options {
        Thing::List(list) => list.get(at).and_then(Thing::map).cloned(),
        other => other.map().filter(|_| at == 0).cloned(),
    };
    let names = match filter {
        Thing::List(list) => list.to_vec(),
        other => Vec::from([other.clone()]),
    };
    let named = names.into_iter().enumerate().filter_map(|(at, name)| if let Thing::Name(name) = name { Some((at, name)) } else { None });
    named.map(|(at, name)| (name, options(at).unwrap_or_default())).collect()
}
