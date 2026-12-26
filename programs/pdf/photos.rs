//! As imagens de um PDF. Abrem-se já perto do tamanho em que se vão ver: uma página
//! digitalizada inteira não caberia na memória.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::book::Book;
use super::fax;
use super::ink::{soaked, thinned};
use super::inks::{cmyk_bytes, Inks};
use super::things::{Flow, Map, Thing};
use crate::picture::jpeg;

/// Quantos pontos pode ter uma imagem no ficheiro, e quantos depois de encolhida.
const MAX_SOURCE: usize = 200 << 20;
const MAX_DOTS: usize = 12 << 20;

/// Cada ponto já com a transparência nas contas. Numa máscara só ela interessa.
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub dots: Vec<u32>,
    pub is_mask: bool,
    /// Pede para se alisar quando se aumenta.
    pub is_smooth: bool,
}

/// As linhas da imagem, com um byte por cada valor, até 8 bits.
enum Rows {
    Raw(jpeg::Raw),
    Bytes { data: Vec<u8>, line: usize, bits: usize },
}

impl Photo {
    /// `want` é o tamanho que vai ter no ecrã.
    pub fn read(book: &Book, flow: &Flow, stock: &Map, want: (f32, f32)) -> Option<Photo> {
        Self::read_in(book, flow, stock, want, 0)
    }

    fn read_in(book: &Book, flow: &Flow, stock: &Map, want: (f32, f32), depth: usize) -> Option<Photo> {
        let map = &flow.map;
        let look = |names: &[&str]| book.look_any(map, names);
        let is_mask = look(&["ImageMask", "IM"]) == Thing::Yes(true);
        let (width, height) = (look(&["Width", "W"]).size()?, look(&["Height", "H"]).size()?);
        width.checked_mul(height).filter(|count| (1..=MAX_SOURCE).contains(count))?;
        let shrink = |width: usize, height: usize| ((width as f32 / want.0.max(1.0)).min(height as f32 / want.1.max(1.0)) as usize).max(1);
        let (data, rest) = book.open_flow(flow);
        let mut bits = if is_mask { 1 } else { look(&["BitsPerComponent", "BPC"]).size().filter(|bits| matches!(bits, 1 | 2 | 4 | 8 | 16)).unwrap_or(8) };
        let space = look(&["ColorSpace", "CS"]);
        let mut inks = if is_mask || space.is_nothing() { None } else { Some(Inks::read(book, &space, stock)) };
        let mut rows = match rest.as_ref().map(|(name, options)| (&**name, options)) {
            None => Rows::Bytes { data: data.into_owned(), line: 0, bits },
            Some(("DCTDecode" | "DCT", options)) => {
                let is_light = options.raw("ColorTransform").whole().map(|kind| kind != 0);
                let own = |width: usize, height: usize| match shrink(width, height) {
                    0..=1 => 1,
                    2..=3 => 2,
                    4..=7 => 4,
                    _ => 8,
                };
                bits = 8;
                Rows::Raw(jpeg::open(&data, 40 << 20, is_light, own)?)
            }
            Some(("CCITTFaxDecode" | "CCF", options)) => {
                bits = 1;
                Rows::Bytes { data: fax::open(&data, options, height), line: options.raw("Columns").size().unwrap_or(1728).div_ceil(8), bits: 1 }
            }
            // As outras quase ninguém usa.
            Some(_) => return None,
        };
        let usual = |count: usize| match count {
            1 => Inks::Gray,
            4 => Inks::Cmyk,
            _ => Inks::Rgb,
        };
        let count = match &rows {
            Rows::Raw(raw) => raw.count(),
            _ => inks.as_ref().map_or(1, Inks::count),
        };
        // Se a imagem não tiver as cores que se dizem, vale o que lá está.
        let inks = inks.take().filter(|inks| inks.count() == count).unwrap_or_else(|| usual(count));
        let (width, height) = match &mut rows {
            Rows::Raw(raw) => (raw.width, raw.height),
            Rows::Bytes { line, data, bits } => {
                if *line == 0 {
                    *line = (width * count * *bits).div_ceil(8);
                }
                // Um ficheiro cortado deixa o resto por pintar.
                (width, height.min(data.len().div_ceil(*line)))
            }
        };
        let by = shrink(width, height);
        let (new_width, new_height) = (width.div_ceil(by), height.div_ceil(by));
        if new_width * new_height > MAX_DOTS || height == 0 {
            return None;
        }
        let decode = book.numbers(map.raw(if map.raw("Decode").is_nothing() { "D" } else { "Decode" }));
        let key = if is_mask { Vec::new() } else { book.numbers(map.raw("Mask")).iter().map(|value| *value as i32).collect() };
        let painter = Painter::new(&inks, bits, &decode, is_mask, key);
        let mut dots = Vec::new();
        dots.try_reserve_exact(new_width * new_height).ok()?;
        let (mut values, mut colors) = (Vec::new(), Vec::new());
        let mut sums: Vec<[u32; 5]> = Vec::new();
        for y in 0..height {
            rows.read(y, width * count, &mut values);
            colors.clear();
            painter.paint(&values, count, &mut colors);
            if by == 1 {
                dots.extend_from_slice(&colors);
                continue;
            }
            if y % by == 0 {
                sums.clear();
                sums.resize(new_width, [0; 5]);
            }
            for (sum, group) in sums.iter_mut().zip(colors.chunks(by)) {
                for color in group {
                    (0..4).for_each(|at| sum[at] += color >> (8 * at) & 255);
                }
                sum[4] += group.len() as u32;
            }
            if y % by == by - 1 || y + 1 == height {
                dots.extend(sums.iter().map(|sum| (0..4).fold(0, |color, at| color | (sum[at] + sum[4] / 2) / sum[4] << (8 * at))));
            }
        }
        let is_smooth = look(&["Interpolate", "I"]) == Thing::Yes(true);
        let mut photo = Photo { width: new_width, height: new_height, dots, is_mask, is_smooth };
        if depth == 0 && !is_mask {
            // A transparência pode vir noutra imagem.
            let soft = look(&["SMask"]).flow().and_then(|soft| Self::read_in(book, soft, stock, want, 1));
            let hard = if soft.is_none() { book.look(map, "Mask").flow().and_then(|hard| Self::read_in(book, hard, stock, want, 1)) } else { None };
            if let Some(mask) = soft.or(hard) {
                photo = photo.seen_through(&mask);
            }
        }
        Some(photo)
    }

    /// Esta imagem, com a transparência que a outra diz.
    fn seen_through(self, mask: &Photo) -> Photo {
        let (width, height) = (self.width.max(mask.width), self.height.max(mask.height));
        let mut dots = Vec::with_capacity(width * height);
        for y in 0..height {
            let (own, other) = (y * self.height / height * self.width, y * mask.height / height * mask.width);
            for x in 0..width {
                let dot = mask.dots[other + x * mask.width / width];
                // Nas de cinzentos vale a luz; nas outras, a tinta.
                let alpha = if mask.is_mask { dot >> 24 } else { dot & 255 };
                dots.push(thinned(self.dots[own + x * self.width / width], alpha));
            }
        }
        Photo { width, height, dots, ..self }
    }

    /// A cor neste sítio, com o zero e o tamanho nas pontas.
    pub fn at(&self, x: f32, y: f32, is_smooth: bool) -> u32 {
        let (right, low) = (self.width as i32 - 1, self.height as i32 - 1);
        let get = |x: i32, y: i32| self.dots[y.clamp(0, low) as usize * self.width + x.clamp(0, right) as usize];
        if !is_smooth {
            return get(x as i32, y as i32);
        }
        // Entre os quatro pontos mais próximos, com oito bits para dizer quão perto.
        let (x, y) = ((x * 256.0) as i32 - 128, (y * 256.0) as i32 - 128);
        let (left, top, across, down) = (x >> 8, y >> 8, (x & 255) as u32, (y & 255) as u32);
        let mix = |a: u32, b: u32, by: u32| {
            let two = |a: u32, b: u32| (a * (256 - by) + b * by) >> 8 & 0x00ff_00ff;
            two(a & 0x00ff_00ff, b & 0x00ff_00ff) | two(a >> 8 & 0x00ff_00ff, b >> 8 & 0x00ff_00ff) << 8
        };
        mix(mix(get(left, top), get(left + 1, top), across), mix(get(left, top + 1), get(left + 1, top + 1), across), down)
    }
}

impl Rows {
    /// Os valores de uma linha. Os de 16 bits ficam só com os 8 de cima.
    fn read(&self, y: usize, count: usize, out: &mut Vec<u8>) {
        let (data, line, bits) = match self {
            Rows::Raw(raw) => return raw.row(y, out),
            Rows::Bytes { data, line, bits } => (data, *line, *bits),
        };
        out.clear();
        let row = data.get(y * line..).unwrap_or(&[]);
        let row = &row[..row.len().min(line)];
        match bits {
            8 => out.extend(&row[..count.min(row.len())]),
            16 => out.extend(row.iter().step_by(2).take(count)),
            _ => {
                let most = (1u8 << bits) - 1;
                let each = 8 / bits;
                out.extend((0..count.min(row.len() * each)).map(|at| row[at / each] >> (8 - bits - at % each * bits) & most));
            }
        }
        out.resize(count, 0);
    }
}

/// Passa dos valores de uma imagem para cores.
struct Painter {
    ways: Ways,
    /// As cores que não se veem: de quanto a quanto vai cada valor.
    key: Vec<i32>,
}

enum Ways {
    /// Só há um valor por ponto: já se sabe a cor de todos.
    One(Vec<u32>),
    Rgb(Vec<[u8; 256]>),
    Cmyk(Vec<[u8; 256]>),
    Other(Inks, Vec<[f32; 256]>),
}

impl Painter {
    fn new(inks: &Inks, bits: usize, decode: &[f32], is_mask: bool, key: Vec<i32>) -> Painter {
        // Os de 16 bits já só têm 8.
        let shown = bits.min(8);
        let most = ((1u32 << shown) - 1) as f32;
        let count = inks.count();
        let span = if decode.len() >= 2 * count { decode[..2 * count].to_vec() } else { inks.span(shown) };
        let value = |ink: usize, raw: usize| span[2 * ink] + (raw as f32).min(most) / most * (span[2 * ink + 1] - span[2 * ink]);
        let bytes = || (0..count).map(|ink| core::array::from_fn(|raw| (value(ink, raw).clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        let ways = match inks {
            // Numa máscara, o zero é onde há tinta.
            _ if is_mask => Ways::One((0..256).map(|raw| if value(0, raw) < 0.5 { 0xff00_0000 } else { 0 }).collect()),
            _ if count == 1 => Ways::One((0..256).map(|raw| soaked(inks.color(&[value(0, raw)]))).collect()),
            Inks::Rgb => Ways::Rgb(bytes()),
            Inks::Cmyk => Ways::Cmyk(bytes()),
            other => Ways::Other(other.clone(), (0..count).map(|ink| core::array::from_fn(|raw| value(ink, raw))).collect()),
        };
        Painter { ways, key }
    }

    fn paint(&self, values: &[u8], count: usize, out: &mut Vec<u32>) {
        let all = values.chunks_exact(count);
        match &self.ways {
            Ways::One(colors) => out.extend(values.iter().map(|value| colors[usize::from(*value)])),
            Ways::Rgb(tables) => {
                let get = |dot: &[u8], at: usize| u32::from(tables[at][usize::from(dot[at])]);
                out.extend(all.map(|dot| 0xff00_0000 | get(dot, 0) << 16 | get(dot, 1) << 8 | get(dot, 2)));
            }
            Ways::Cmyk(tables) => {
                let get = |dot: &[u8], at: usize| tables[at][usize::from(dot[at])];
                out.extend(all.map(|dot| cmyk_bytes(get(dot, 0), get(dot, 1), get(dot, 2), get(dot, 3))));
            }
            Ways::Other(inks, tables) => {
                // Pontos seguidos têm muitas vezes a mesma cor.
                let mut last: (&[u8], u32) = (&[], 0);
                out.extend(all.map(|dot| {
                    if dot != last.0 {
                        let values: Vec<f32> = dot.iter().zip(tables).map(|(value, table)| table[usize::from(*value)]).collect();
                        last = (dot, soaked(inks.color(&values)));
                    }
                    last.1
                }));
            }
        }
        if self.key.len() == 2 * count {
            for (dot, values) in out.iter_mut().zip(values.chunks_exact(count)) {
                if values.iter().zip(self.key.chunks_exact(2)).all(|(value, span)| (span[0]..=span[1]).contains(&i32::from(*value))) {
                    *dot = 0;
                }
            }
        }
    }
}

/// As imagens já abertas, para não as abrir outra vez ao andar com a página.
#[derive(Default)]
pub struct Album {
    kept: Vec<((u32, u32, u32), Rc<Photo>)>,
}

impl Album {
    /// Quantos pontos se guardam ao todo.
    const ROOM: usize = 5 << 20;

    pub fn get(&mut self, book: &Book, flow: &Flow, stock: &Map, want: (f32, f32)) -> Option<Rc<Photo>> {
        let key = (flow.id, want.0 as u32, want.1 as u32);
        if let Some(at) = self.kept.iter().position(|(other, _)| *other == key && flow.id > 0) {
            // A última usada é a última a sair.
            let found = self.kept.remove(at);
            self.kept.push(found);
            return self.kept.last().map(|(_, photo)| photo.clone());
        }
        // Dá-se lugar antes de abrir, que é quando a memória mais falta faz.
        while self.kept.iter().map(|(_, photo)| photo.dots.len()).sum::<usize>() > Self::ROOM {
            self.kept.remove(0);
        }
        let photo = Rc::new(Photo::read(book, flow, stock, want)?);
        if flow.id > 0 {
            self.kept.push((key, photo.clone()));
        }
        Some(photo)
    }
}

/// Uma máscara pintada com uma cor.
pub fn tinted(mask: u32, color: u32) -> u32 {
    if mask >> 24 == 255 { color } else { thinned(color, mask >> 24) }
}
