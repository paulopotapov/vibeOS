//! Tabelas de códigos (`CMap`): que letra é cada número de um texto, quando são precisos
//! mais do que um byte, e o que se lê em cada uma.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::book::orders;
use super::things::{wide, Thing};

/// Quantas letras pode dizer uma tabela.
const MOST: usize = 200_000;

#[derive(Default)]
pub struct Codes {
    /// Quantos bytes tem cada código, e de qual a qual vão os que têm esse tamanho.
    sizes: Vec<(usize, u32, u32)>,
    /// De qual a qual, e que letra é a primeira.
    ranges: Vec<(u32, u32, u32)>,
    words: BTreeMap<u32, String>,
    /// Escreve-se de cima para baixo.
    pub is_down: bool,
}

fn value(text: &[u8]) -> u32 {
    text.iter().fold(0, |value, byte| value << 8 | u32::from(*byte))
}

impl Codes {
    /// Uma das que não vêm escritas. As das línguas da Ásia não se conhecem: ficam dois
    /// bytes por letra, o que costuma chegar para as contar.
    pub fn named(name: &str) -> Codes {
        Codes { sizes: Vec::from([(2, 0, 0xffff)]), ranges: Vec::from([(0, 0xffff, 0)]), words: BTreeMap::new(), is_down: name.ends_with("-V") }
    }

    pub fn read(data: &[u8]) -> Codes {
        let mut codes = Codes::default();
        let mut count = 0;
        orders(data, |word, stack, _| {
            match word {
                b"endcodespacerange" => {
                    for pair in stack.chunks_exact(2) {
                        if let (Some(low), Some(high)) = (pair[0].text(), pair[1].text()) {
                            codes.sizes.push((low.len().clamp(1, 4), value(low), value(high)));
                        }
                    }
                }
                b"endcidrange" => {
                    for three in stack.chunks_exact(3) {
                        if let (Some(low), Some(high), Some(first)) = (three[0].text(), three[1].text(), three[2].whole()) {
                            codes.ranges.push((value(low), value(high), first as u32));
                        }
                    }
                }
                b"endcidchar" => {
                    for pair in stack.chunks_exact(2) {
                        if let (Some(code), Some(letter)) = (pair[0].text(), pair[1].whole()) {
                            codes.ranges.push((value(code), value(code), letter as u32));
                        }
                    }
                }
                b"endbfchar" => {
                    for pair in stack.chunks_exact(2) {
                        if let (Some(code), Some(text)) = (pair[0].text(), pair[1].text()) {
                            codes.words.insert(value(code), wide(text, u16::from_be_bytes));
                        }
                    }
                }
                b"endbfrange" => {
                    for three in stack.chunks_exact(3) {
                        let (Some(low), Some(high)) = (three[0].text().map(value), three[1].text().map(value)) else { continue };
                        for code in low..=high.min(low.saturating_add(0xffff)) {
                            count += 1;
                            let step = code - low;
                            let text = match &three[2] {
                                Thing::List(list) => list.get(step as usize).and_then(Thing::text).map(<[u8]>::to_vec),
                                other => other.text().map(|text| {
                                    // Só muda o último número.
                                    let mut text = text.to_vec();
                                    if let Some(last) = text.last_chunk_mut::<2>() {
                                        *last = u16::from_be_bytes(*last).wrapping_add(step as u16).to_be_bytes();
                                    }
                                    text
                                }),
                            };
                            let Some(text) = text.filter(|_| count < MOST) else { break };
                            codes.words.insert(code, wide(&text, u16::from_be_bytes));
                        }
                    }
                }
                b"def" if stack.first().and_then(Thing::name) == Some("WMode") => codes.is_down = stack.get(1).and_then(Thing::whole) == Some(1),
                b"usecmap" if stack.last().and_then(Thing::name).is_some_and(|name| name.starts_with("Identity")) => {
                    codes.ranges.push((0, 0xffff, 0));
                    codes.sizes.push((2, 0, 0xffff));
                }
                _ => {}
            }
            true
        });
        codes.ranges.sort_unstable();
        codes
    }

    /// O próximo código de um texto, e quantos bytes tem.
    pub fn next(&self, text: &[u8]) -> (u32, usize) {
        for size in 1..=text.len().min(4) {
            let code = value(&text[..size]);
            // Cada byte tem de estar entre os dos limites.
            let fits = |low: u32, high: u32| (0..size).all(|at| (low >> (8 * at) & 255..=high >> (8 * at) & 255).contains(&(code >> (8 * at) & 255)));
            if self.sizes.iter().any(|(other, low, high)| *other == size && fits(*low, *high)) {
                return (code, size);
            }
        }
        // Um código que não existe tem o tamanho do mais curto.
        let size = self.sizes.iter().map(|(size, ..)| *size).min().unwrap_or(2).clamp(1, text.len().max(1));
        (value(&text[..size.min(text.len())]), size)
    }

    pub fn letter(&self, code: u32) -> Option<u32> {
        let after = self.ranges.partition_point(|(low, ..)| *low <= code);
        // Pode haver uma grande com outras lá dentro: vale a mais próxima que sirva.
        self.ranges[..after].iter().rev().take(64).find(|(_, high, _)| code <= *high).map(|(low, _, first)| first + (code - low))
    }

    pub fn word(&self, code: u32) -> Option<&String> {
        self.words.get(&code)
    }
}
