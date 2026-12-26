//! As maneiras de dizer uma cor num PDF: em vermelho, verde e azul, nas quatro tintas das
//! gráficas, pelo número numa lista, ou numa tinta com nome próprio.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::book::Book;
use super::sums::Sum;
use super::things::{Map, Thing};
use crate::maths::pow;

#[derive(Clone)]
pub enum Inks {
    Gray,
    Rgb,
    Cmyk,
    /// Entre que valores andam o verde-vermelho e o azul-amarelo.
    Lab([f32; 4]),
    Listed(Rc<Inks>, Rc<[u8]>),
    /// Tintas com nome: quantas são, em que se transformam, e a conta. Sem conta não se veem.
    Named(usize, Rc<Inks>, Option<Rc<Sum>>),
    /// Um padrão, talvez com uma cor por baixo.
    Pattern(Option<Rc<Inks>>),
}

/// Que cor dão as misturas todas das quatro tintas no papel: sem nenhuma, só ciano, só
/// magenta, as duas...
const MIXED: [[f32; 3]; 16] = [
    [255.0, 255.0, 255.0], [0.0, 174.0, 239.0], [236.0, 0.0, 140.0], [46.0, 49.0, 146.0],
    [255.0, 242.0, 0.0], [0.0, 166.0, 81.0], [237.0, 28.0, 36.0], [54.0, 54.0, 57.0],
    [35.0, 31.0, 32.0], [0.0, 18.0, 28.0], [30.0, 0.0, 8.0], [6.0, 2.0, 14.0],
    [28.0, 26.0, 0.0], [0.0, 20.0, 8.0], [30.0, 2.0, 2.0], [0.0, 0.0, 0.0],
];

pub fn rgb(red: f32, green: f32, blue: f32) -> u32 {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    0xff00_0000 | byte(red) << 16 | byte(green) << 8 | byte(blue)
}

pub fn cmyk(inks: [f32; 4]) -> u32 {
    let mut out = [0.0; 3];
    for (at, color) in MIXED.iter().enumerate() {
        let weight = inks.iter().enumerate().fold(1.0, |weight, (ink, amount)| weight * if at >> ink & 1 != 0 { *amount } else { 1.0 - amount });
        if weight > 0.0 {
            out.iter_mut().zip(color).for_each(|(out, color)| *out += weight * color / 255.0);
        }
    }
    rgb(out[0], out[1], out[2])
}

/// As misturas de magenta e ciano para um amarelo e um preto, para fotografias: assim só
/// falta juntar duas a duas.
pub fn cmyk_bytes(c: u8, m: u8, y: u8, k: u8) -> u32 {
    let [c, m, y, k] = [c, m, y, k].map(|value| u32::from(value) + u32::from(value >> 7));
    let mut out = 0xff00_0000;
    for (channel, shift) in [16, 8, 0].into_iter().enumerate() {
        let get = |at: usize| MIXED[at][channel] as u32;
        let mix = |a: u32, b: u32, part: u32| (a * (256 - part) + b * part) >> 8;
        // Com mais oito bits a meio das contas, para não se perder nada.
        let side = |at: usize| mix(mix(get(at) << 8, get(at + 1) << 8, c), mix(get(at + 2) << 8, get(at + 3) << 8, c), m);
        out |= (mix(mix(side(0), side(4), y), mix(side(8), side(12), y), k) + 128 >> 8).min(255) << shift;
    }
    out
}

impl Inks {
    pub fn read(book: &Book, thing: &Thing, stock: &Map) -> Inks {
        Self::read_in(book, thing, stock, 0).unwrap_or(Inks::Gray)
    }

    fn read_in(book: &Book, thing: &Thing, stock: &Map, depth: usize) -> Option<Inks> {
        let thing = book.get(thing);
        if depth > 6 {
            return None;
        }
        let inner = |thing: &Thing| Self::read_in(book, thing, stock, depth + 1);
        let list = match &thing {
            Thing::Name(name) => {
                return match &**name {
                    "DeviceGray" | "G" | "CalGray" => Some(Inks::Gray),
                    "DeviceRGB" | "RGB" | "CalRGB" => Some(Inks::Rgb),
                    "DeviceCMYK" | "CMYK" => Some(Inks::Cmyk),
                    "Pattern" => Some(Inks::Pattern(None)),
                    other => inner(book.look(stock, "ColorSpace").map()?.raw(other)),
                };
            }
            Thing::List(list) => list,
            _ => return None,
        };
        let get = |at: usize| list.get(at).map_or(Thing::Nothing, |thing| book.get(thing));
        Some(match get(0).name()? {
            "ICCBased" => {
                let profile = get(1);
                let map = profile.map()?;
                // O perfil diz a cor ao certo, mas a parecida chega.
                match book.look(map, "N").whole() {
                    Some(1) => Inks::Gray,
                    Some(4) => Inks::Cmyk,
                    _ => match inner(map.raw("Alternate")) {
                        Some(lab @ Inks::Lab(..)) => lab,
                        _ => Inks::Rgb,
                    },
                }
            }
            "Lab" => {
                let range = get(1).map().map(|map| book.numbers(map.raw("Range"))).unwrap_or_default();
                Inks::Lab(range.try_into().unwrap_or([-100.0, 100.0, -100.0, 100.0]))
            }
            "Indexed" | "I" => {
                let table: Rc<[u8]> = match get(3) {
                    Thing::Text(text) => text,
                    Thing::Flow(flow) => book.unpack(&flow).into(),
                    _ => return None,
                };
                Inks::Listed(Rc::new(inner(list.get(1)?)?), table)
            }
            "Separation" => {
                let sum = if get(1).name() == Some("None") { None } else { Some(Rc::new(Sum::read(book, list.get(3)?)?)) };
                Inks::Named(1, Rc::new(inner(list.get(2)?)?), sum)
            }
            "DeviceN" => Inks::Named(get(1).list()?.len().clamp(1, 32), Rc::new(inner(list.get(2)?)?), Some(Rc::new(Sum::read(book, list.get(3)?)?))),
            "Pattern" => Inks::Pattern(list.get(1).and_then(inner).map(Rc::new)),
            _ => return inner(&get(0)),
        })
    }

    /// Quantos números são precisos para dizer uma cor.
    pub fn count(&self) -> usize {
        match self {
            Inks::Gray | Inks::Listed(..) => 1,
            Inks::Rgb | Inks::Lab(..) => 3,
            Inks::Cmyk => 4,
            Inks::Named(count, ..) => *count,
            Inks::Pattern(under) => under.as_ref().map_or(0, |under| under.count()),
        }
    }

    /// A cor com que se começa.
    pub fn first(&self) -> Vec<f32> {
        match self {
            Inks::Cmyk => Vec::from([0.0, 0.0, 0.0, 1.0]),
            Inks::Named(count, ..) => alloc::vec![1.0; *count],
            other => alloc::vec![0.0; other.count()],
        }
    }

    /// De quanto a quanto vai cada número, numa imagem que não o diga.
    pub fn span(&self, bits: usize) -> Vec<f32> {
        match self {
            Inks::Lab(range) => Vec::from([0.0, 100.0, range[0], range[1], range[2], range[3]]),
            Inks::Listed(..) => Vec::from([0.0, ((1u32 << bits) - 1) as f32]),
            other => [0.0, 1.0].repeat(other.count()),
        }
    }

    /// Em 0xAARRGGBB. O que não se vê tem o A a zero.
    pub fn color(&self, values: &[f32]) -> u32 {
        let get = |at: usize| values.get(at).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        match self {
            Inks::Gray => rgb(get(0), get(0), get(0)),
            Inks::Rgb => rgb(get(0), get(1), get(2)),
            Inks::Cmyk => cmyk([get(0), get(1), get(2), get(3)]),
            Inks::Lab(range) => {
                let raw = |at: usize| values.get(at).copied().unwrap_or(0.0);
                lab(raw(0).clamp(0.0, 100.0), raw(1).clamp(range[0], range[1]), raw(2).clamp(range[2], range[3]))
            }
            Inks::Listed(inner, table) => {
                let count = inner.count();
                let at = values.first().copied().unwrap_or(0.0).max(0.0) as usize * count;
                let span = inner.span(8);
                let own = table.get(at..at + count).or_else(|| table.last_chunk::<4>().map(|last| &last[4 - count.min(4)..])).unwrap_or(&[]);
                let values: Vec<f32> = own.iter().zip(span.chunks_exact(2)).map(|(byte, span)| span[0] + f32::from(*byte) / 255.0 * (span[1] - span[0])).collect();
                inner.color(&values)
            }
            Inks::Named(_, inner, Some(sum)) => inner.color(&sum.at(values)),
            Inks::Named(_, _, None) => 0,
            Inks::Pattern(Some(under)) => under.color(values),
            Inks::Pattern(None) => 0,
        }
    }
}

fn lab(light: f32, a: f32, b: f32) -> u32 {
    let middle = (light + 16.0) / 116.0;
    let open = |value: f32| if value >= 6.0 / 29.0 { value * value * value } else { 108.0 / 841.0 * (value - 4.0 / 29.0) };
    // Para o branco dos ecrãs, que é mais azul do que o do papel.
    let screen = [0.9505, 1.0, 1.089];
    let [x, y, z] = [open(middle + a / 500.0) * screen[0], open(middle) * screen[1], open(middle - b / 200.0) * screen[2]];
    let close = |value: f32| if value <= 0.003_130_8 { 12.92 * value } else { 1.055 * pow(value.into(), 1.0 / 2.4) as f32 - 0.055 };
    rgb(
        close(3.2406 * x - 1.5372 * y - 0.4986 * z),
        close(-0.9689 * x + 1.8758 * y + 0.0415 * z),
        close(0.0557 * x - 0.2040 * y + 1.0570 * z),
    )
}
