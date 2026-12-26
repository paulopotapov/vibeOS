//! Escreve um PDF de raiz: as folhas, as formas, as imagens e as letras, que se podem escolher e
//! procurar. Não sabe nada de páginas da internet: recebe o que se pinta, coisa a coisa.
//!
//! As medidas são as da página, com o zero em cima, e é cada folha que diz de que tamanho ficam.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::css::veil::Blend;
use super::faces::{Set, Voice};
use super::page::Area;
use super::picture_writer::{zlib, Squeezer};
use super::rounds::Round;
use super::shapes::{Lines, Matrix, Step, Tracer};
use crate::font;

/// Em quantas partes se mede a altura de uma letra.
const EM: f32 = 2000.0;
/// Quanto se afastam da ponta os puxões de um quarto de círculo.
const PULL: f32 = 0.552_284_8;
/// Quantas letras diferentes cabem numa lista delas.
const MAX_CODES: usize = 256;

/// O número de uma peça do ficheiro.
type Piece = usize;

/// Umas letras: as de uma página, ou as de riscos do vibeOS, finas ou grossas.
enum Source {
    Voice(Rc<Voice>),
    Strokes(bool),
}

/// Uma lista de letras do PDF. Cada uma é um desenho, e assim servem todas: as da casa, as que o
/// site trouxe, e as que se engrossaram à mão.
struct Font {
    source: Source,
    piece: Piece,
    codes: BTreeMap<(u16, String), u8>,
    /// O desenho de cada uma, a largura, e o que se copia quando se escolhe.
    shapes: Vec<(Piece, f32, String)>,
}

/// Uma imagem já no ficheiro, e o tamanho dela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Photo {
    piece: Piece,
    pub width: i32,
    pub height: i32,
}

/// Uma imagem que chega às tiras, e ainda pode ter mais por baixo.
struct Strip {
    area: Area,
    clip: Area,
    /// O que dela se vê, até agora, sem as linhas vazias de cima nem as de baixo.
    seen: Area,
    /// Quantas linhas vazias vieram a seguir.
    blank: usize,
    /// A cor dela, se for só uma.
    first: Option<u32>,
    plate: Plate,
}

impl Strip {
    fn push(&mut self, rows: i32, pixels: &[u32]) {
        let wide = self.area.w as usize;
        for row in pixels.chunks_exact(wide).take(rows as usize) {
            let y = self.area.y + self.area.h;
            self.area.h += 1;
            if self.seen.w <= 0 || y < self.clip.y || y >= self.clip.y + self.clip.h {
                continue;
            }
            let row = &row[(self.seen.x - self.area.x) as usize..][..self.seen.w as usize];
            if row.iter().all(|dot| dot >> 24 == 0) {
                self.blank += 1;
                continue;
            }
            if self.seen.h == 0 {
                (self.seen.y, self.blank, self.first) = (y, 0, Some(row[0]));
            }
            if self.blank > 0 {
                self.first = None;
                let empty = alloc::vec![0; row.len()];
                (0..self.blank).for_each(|_| self.plate.push(&empty));
                self.seen.h += self.blank as i32;
                self.blank = 0;
            }
            self.first = self.first.filter(|first| row.iter().all(|dot| dot == first));
            self.plate.push(row);
            self.seen.h += 1;
        }
    }
}

/// Uma imagem que se vai comprimindo à medida que chega, para nunca estar toda na memória. Cada
/// linha é a diferença para a de cima, que se aperta muito melhor.
struct Plate {
    wide: usize,
    tall: usize,
    colors: Squeezer,
    /// Quanto se vê de cada ponto. Nada enquanto se virem todos por inteiro.
    covers: Option<Squeezer>,
    above: Vec<u32>,
    /// Uma soma de tudo, para se saber se já há uma igual.
    sum: u64,
}

impl Plate {
    fn new(wide: i32) -> Self {
        let wide = wide as usize;
        Plate { wide, tall: 0, colors: Squeezer::new(), covers: None, above: alloc::vec![0; wide], sum: START }
    }

    fn push(&mut self, pixels: &[u32]) {
        let (mut colors, mut covers) = (Vec::with_capacity(3 * self.wide + 1), Vec::with_capacity(self.wide + 1));
        for row in pixels.chunks_exact(self.wide) {
            if self.covers.is_none() && row.iter().any(|dot| dot >> 24 != 255) {
                // As linhas que já lá vão viam-se por inteiro.
                let mut before = Squeezer::new();
                for line in 0..self.tall {
                    covers.clear();
                    covers.push(2);
                    covers.resize(self.wide + 1, if line == 0 { 255 } else { 0 });
                    before.push(&covers);
                }
                self.covers = Some(before);
            }
            (colors.clear(), covers.clear());
            (colors.push(2), covers.push(2));
            // Onde não se vê nada, a cor é a do lado: assim as beiras não ficam escuras.
            let mut last = row.iter().find(|dot| *dot >> 24 != 0).map_or(0, |dot| dot & 0xff_ffff);
            for (dot, above) in row.iter().zip(&mut self.above) {
                last = if dot >> 24 != 0 { dot & 0xff_ffff } else { last };
                let here = dot & 0xff00_0000 | last;
                let less = |shift: u32| ((here >> shift) as u8).wrapping_sub((*above >> shift) as u8);
                colors.extend([less(16), less(8), less(0)]);
                covers.push(less(24));
                *above = here;
                self.sum = (self.sum ^ u64::from(here)).wrapping_mul(PRIME);
            }
            self.colors.push(&colors);
            if let Some(all) = &mut self.covers {
                all.push(&covers);
            }
            self.tall += 1;
        }
    }
}

/// Onde vai dar uma ligação.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web(String),
    /// A folha, a contar do zero, e a altura nela.
    Sheet(usize, f32),
}

struct Leaf {
    piece: Piece,
    links: Vec<(Area, Target)>,
}

/// Um capítulo: a fundura, o nome, e onde está.
pub struct Chapter {
    pub depth: usize,
    pub name: String,
    pub sheet: usize,
    pub y: f32,
}

/// O tamanho de uma folha e das margens, em pontos do papel, e quantos vale um da página.
#[derive(Clone, Copy, Debug)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
    pub margin: (f32, f32),
    pub scale: f32,
}

/// Uma coisa que se pinta à parte e só depois se junta ao resto.
struct Group {
    before: Vec<u8>,
    /// Quanto se vê dela e como se mistura. Nada se não for preciso pintá-la à parte.
    state: Option<String>,
}

pub struct Press {
    paper: Paper,
    pieces: Vec<Vec<u8>>,
    leaves: Vec<Leaf>,
    /// O que já se escreveu nesta folha.
    ink: Vec<u8>,
    groups: Vec<Group>,
    fonts: Vec<Font>,
    /// As imagens, pelo que têm: as iguais só se guardam uma vez.
    photos: BTreeMap<(u64, usize), Photo>,
    forms: Vec<Piece>,
    states: BTreeMap<String, String>,
    strip: Option<Strip>,
    /// Só se pinta aqui dentro.
    pub clip: Area,
}

/// Um número como o PDF os quer, sem zeros a mais.
fn put(out: &mut Vec<u8>, value: f32) {
    let value = if value.is_finite() { value.clamp(-1.0e7, 1.0e7) } else { 0.0 };
    let parts = (value.abs() as f64 * 1000.0 + 0.5) as i64;
    if value < 0.0 && parts > 0 {
        out.push(b'-');
    }
    let text = if parts % 1000 == 0 { format!("{}", parts / 1000) } else { format!("{}.{:03}", parts / 1000, parts % 1000) };
    let text = if text.contains('.') { text.trim_end_matches('0') } else { &text };
    out.extend(text.as_bytes());
    out.push(b' ');
}

fn order(out: &mut Vec<u8>, values: &[f32], name: &str) {
    values.iter().for_each(|value| put(out, *value));
    out.extend(name.as_bytes());
    out.push(b'\n');
}

/// Um texto fora das folhas, como um título: em UTF-16, que serve para todas as línguas.
fn words(text: &str) -> String {
    let mut out = String::from("<FEFF");
    text.encode_utf16().for_each(|unit| out += &format!("{unit:04X}"));
    out.push('>');
    out
}

/// Um endereço, só com o que lá pode estar.
fn address(text: &str) -> String {
    let mut out = String::from("(");
    for byte in text.bytes() {
        match byte {
            b'(' | b')' | b'\\' => out += &format!("\\{}", byte as char),
            33..=126 => out.push(byte as char),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out.push(')');
    out
}

const START: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x100_0000_01b3;

fn sum(data: &[u8]) -> u64 {
    data.iter().fold(START, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(PRIME))
}

fn has(outer: Area, inner: Area) -> bool {
    outer.meet(inner) == inner
}

/// O caminho à volta de uma caixa.
fn outline(out: &mut Vec<u8>, round: &Round) {
    let Round { left, top, right, bottom, corners: [a, b, c, d] } = *round;
    if round.is_square() {
        return order(out, &[left, top, right - left, bottom - top], "re");
    }
    let rest = 1.0 - PULL;
    order(out, &[left + a[0], top], "m");
    order(out, &[right - b[0], top], "l");
    order(out, &[right - b[0] * rest, top, right, top + b[1] * rest, right, top + b[1]], "c");
    order(out, &[right, bottom - c[1]], "l");
    order(out, &[right, bottom - c[1] * rest, right - c[0] * rest, bottom, right - c[0], bottom], "c");
    order(out, &[left + d[0], bottom], "l");
    order(out, &[left + d[0] * rest, bottom, left, bottom - d[1] * rest, left, bottom - d[1]], "c");
    order(out, &[left, top + a[1]], "l");
    order(out, &[left, top + a[1] * rest, left + a[0] * rest, top, left + a[0], top], "c");
    order(out, &[], "h");
}

fn trail(out: &mut Vec<u8>, lines: &Lines) {
    for (points, _) in &lines.0 {
        for (at, point) in points.iter().enumerate() {
            order(out, &[point.0, point.1], if at == 0 { "m" } else { "l" });
        }
        order(out, &[], "h");
    }
}

fn blend_name(blend: Blend) -> &'static str {
    match blend {
        Blend::Normal => "Normal",
        Blend::Multiply => "Multiply",
        Blend::Screen => "Screen",
        Blend::Overlay => "Overlay",
        Blend::Darken => "Darken",
        Blend::Lighten => "Lighten",
        Blend::Dodge => "ColorDodge",
        Blend::Burn => "ColorBurn",
        Blend::Hard => "HardLight",
        Blend::Soft => "SoftLight",
        Blend::Difference => "Difference",
        Blend::Exclusion => "Exclusion",
        Blend::Hue => "Hue",
        Blend::Saturation => "Saturation",
        Blend::Color => "Color",
        Blend::Luminosity => "Luminosity",
        // Somar as cores não existe num PDF: isto é o mais parecido.
        Blend::Plus => "Screen",
    }
}

/// Por onde se recorta uma coisa.
pub enum Cut<'a> {
    Round(Round),
    /// As linhas, e se os buracos se contam aos pares.
    Lines(&'a Lines, bool),
}

impl Press {
    pub fn new(paper: Paper) -> Self {
        // As duas primeiras peças são o princípio do ficheiro e a lista das folhas, e a terceira
        // diz que letras e imagens há. Só no fim se sabe o que têm.
        Press { paper, pieces: alloc::vec![Vec::new(); 3], leaves: Vec::new(), ink: Vec::new(), groups: Vec::new(), fonts: Vec::new(), photos: BTreeMap::new(), forms: Vec::new(), states: BTreeMap::new(), strip: None, clip: Area::default() }
    }

    fn keep(&mut self, body: Vec<u8>) -> Piece {
        self.pieces.push(body);
        self.pieces.len()
    }

    /// Uma peça com muitos bytes, apertados se valer a pena.
    fn stream(&mut self, head: &str, data: &[u8]) -> Piece {
        let small = if data.len() > 60 { zlib(data) } else { Vec::new() };
        let (filter, data) = if small.is_empty() || small.len() >= data.len() { ("", data) } else { ("/Filter/FlateDecode", &small[..]) };
        self.packed(&format!("{head}{filter}"), data)
    }

    fn packed(&mut self, head: &str, data: &[u8]) -> Piece {
        let mut body = format!("<<{head}/Length {}>>\nstream\n", data.len()).into_bytes();
        body.extend(data);
        body.extend(b"\nendstream");
        self.keep(body)
    }

    // As folhas.

    /// Começa uma folha desta cor. `tall` é quanto dela se usa, e `rise` quanto se pode passar
    /// para cima, para a margem.
    pub fn start(&mut self, color: u32, (width, tall): (i32, i32), rise: i32) {
        let Paper { width: wide, height, margin, scale } = self.paper;
        self.ink.clear();
        if color & 0xff_ffff != 0xff_ffff {
            self.dye(color);
            order(&mut self.ink, &[0.0, 0.0, wide, height], "re f");
        }
        order(&mut self.ink, &[scale, 0.0, 0.0, -scale, margin.0, height - margin.1], "cm");
        order(&mut self.ink, &[0.0, -rise as f32, width as f32, (tall + rise) as f32], "re W n");
        self.clip = Area { x: 0, y: -rise, w: width, h: tall + rise };
    }

    pub fn end(&mut self, links: Vec<(Area, Target)>) {
        self.flush();
        while !self.groups.is_empty() {
            self.close();
        }
        let ink = core::mem::take(&mut self.ink);
        let piece = self.stream("", &ink);
        self.leaves.push(Leaf { piece, links });
    }

    // As formas.

    fn dye(&mut self, color: u32) {
        let [red, green, blue] = [16, 8, 0].map(|shift| (color >> shift & 255) as f32 / 255.0);
        if red == green && green == blue { order(&mut self.ink, &[red], "g") } else { order(&mut self.ink, &[red, green, blue], "rg") }
    }

    /// O nome de uma transparência e de uma maneira de misturar, para as usar numa folha.
    fn state(&mut self, alpha: f32, blend: &str) -> String {
        let part = (alpha.clamp(0.0, 1.0) * 1000.0 + 0.5) as u32;
        let name = format!("S{part}{blend}");
        let body = format!("<</ca {0}.{1:03}/CA {0}.{1:03}/BM/{blend}>>", part / 1000, part % 1000);
        self.states.insert(name.clone(), body);
        name
    }

    /// Pinta uma coisa que ocupa esta área, cortada pelo que houver a cortar, e com esta
    /// transparência.
    fn draw(&mut self, area: Area, alpha: u32, body: impl FnOnce(&mut Self)) {
        self.flush();
        if area.meet(self.clip).w <= 0 || area.meet(self.clip).h <= 0 || alpha == 0 {
            return;
        }
        let is_cut = !has(self.clip, area);
        if is_cut || alpha < 255 {
            order(&mut self.ink, &[], "q");
        }
        if is_cut {
            let Area { x, y, w, h } = self.clip;
            order(&mut self.ink, &[x as f32, y as f32, w as f32, h as f32], "re W n");
        }
        if alpha < 255 {
            let name = self.state(alpha as f32 / 255.0, "Normal");
            self.ink.extend(format!("/{name} gs\n").as_bytes());
        }
        body(self);
        if is_cut || alpha < 255 {
            order(&mut self.ink, &[], "Q");
        }
    }

    /// Uma caixa cheia de uma cor, 0xAARRGGBB.
    pub fn fill(&mut self, round: &Round, color: u32) {
        self.draw(round.area(), color >> 24, |press| {
            press.dye(color);
            outline(&mut press.ink, round);
            order(&mut press.ink, &[], "f");
        });
    }

    /// Só o que está entre uma caixa e outra lá dentro.
    pub fn ring(&mut self, outer: &Round, inner: &Round, color: u32) {
        self.draw(outer.area(), color >> 24, |press| {
            press.dye(color);
            outline(&mut press.ink, outer);
            if !inner.is_empty() {
                outline(&mut press.ink, inner);
            }
            order(&mut press.ink, &[], "f*");
        });
    }

    // O que vai junto.

    /// Daqui até `close` vai tudo junto: recortado por estas formas, torto por esta conta, e com
    /// esta transparência e mistura.
    pub fn open(&mut self, cuts: &[Cut], matrix: Matrix, alpha: f32, blend: Blend) {
        self.flush();
        let is_apart = alpha < 0.999 || blend != Blend::Normal;
        let state = is_apart.then(|| self.state(alpha, blend_name(blend)));
        order(&mut self.ink, &[], "q");
        for cut in cuts {
            match cut {
                Cut::Round(round) => {
                    outline(&mut self.ink, round);
                    order(&mut self.ink, &[], "W n");
                }
                Cut::Lines(lines, is_even_odd) => {
                    trail(&mut self.ink, lines);
                    order(&mut self.ink, &[], if *is_even_odd { "W* n" } else { "W n" });
                }
            }
        }
        if matrix.0 != [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            for value in matrix.0 {
                // Estes não se podem arredondar tanto.
                self.ink.extend(format!("{value:.6} ").as_bytes());
            }
            self.ink.extend(b"cm\n");
        }
        let before = if is_apart { core::mem::take(&mut self.ink) } else { Vec::new() };
        self.groups.push(Group { before, state });
    }

    pub fn close(&mut self) {
        self.flush();
        let Some(group) = self.groups.pop() else { return };
        if let Some(state) = group.state {
            let ink = core::mem::replace(&mut self.ink, group.before);
            let head = "/Type/XObject/Subtype/Form/BBox[-100000 -100000 100000 100000]/Resources 3 0 R/Group<</S/Transparency/I true>>";
            let piece = self.stream(head, &ink);
            self.forms.push(piece);
            self.ink.extend(format!("/{state} gs /X{piece} Do\n").as_bytes());
        }
        order(&mut self.ink, &[], "Q");
    }

    // As imagens.

    /// Põe estes pontos, 0xAARRGGBB, com o canto aqui. As que se seguem por baixo juntam-se-lhe.
    pub fn pixels(&mut self, area: Area, pixels: &[u32]) {
        if area.w <= 0 || area.h <= 0 || pixels.len() < (area.w * area.h) as usize {
            return;
        }
        let is_next = |strip: &Strip| strip.clip == self.clip && (strip.area.x, strip.area.w, strip.area.y + strip.area.h) == (area.x, area.w, area.y);
        if !self.strip.as_ref().is_some_and(is_next) {
            self.flush();
            let seen = area.meet(self.clip);
            self.strip = Some(Strip { area: Area { h: 0, ..area }, clip: self.clip, seen: Area { y: area.y, h: 0, ..seen }, blank: 0, first: None, plate: Plate::new(seen.w.max(1)) });
        }
        if let Some(strip) = &mut self.strip {
            strip.push(area.h, pixels);
        }
    }

    fn flush(&mut self) {
        let Some(Strip { clip, seen, first, plate, .. }) = self.strip.take() else { return };
        if seen.h <= 0 || seen.w <= 0 {
            return;
        }
        let old = core::mem::replace(&mut self.clip, clip);
        match first {
            // É tudo da mesma cor.
            Some(color) => self.fill(&Round::new(seen, [[0.0; 2]; 4]), color),
            None => {
                let photo = self.plate(plate);
                self.show(photo, [seen.x as f32, seen.y as f32, seen.w as f32, seen.h as f32]);
            }
        }
        self.clip = old;
    }

    /// Guarda uma imagem no ficheiro.
    pub fn photo(&mut self, width: i32, pixels: &[u32]) -> Photo {
        let mut plate = Plate::new(width.max(1));
        plate.push(pixels);
        self.plate(plate)
    }

    fn plate(&mut self, plate: Plate) -> Photo {
        let Plate { wide, tall, colors, covers, sum, .. } = plate;
        if let Some(photo) = self.photos.get(&(sum, wide * tall)).filter(|photo| photo.width == wide as i32) {
            return *photo;
        }
        let head = |space: &str, colors: u32| format!("/Type/XObject/Subtype/Image/Width {wide}/Height {tall}/ColorSpace/{space}/BitsPerComponent 8/Filter/FlateDecode/DecodeParms<</Predictor 15/Colors {colors}/Columns {wide}>>");
        let mask = covers.map_or(String::new(), |covers| format!("/SMask {} 0 R", self.packed(&head("DeviceGray", 1), &covers.end())));
        let piece = self.packed(&(head("DeviceRGB", 3) + &mask), &colors.end());
        let photo = Photo { piece, width: wide as i32, height: tall as i32 };
        self.photos.insert((sum, wide * tall), photo);
        photo
    }

    /// Uma fotografia JPEG vai tal como veio. Nada se for de uma espécie que os leitores não têm
    /// de saber mostrar.
    pub fn jpeg(&mut self, data: &[u8]) -> Option<Photo> {
        let key = (sum(data), data.len());
        if let Some(photo) = self.photos.get(&key) {
            return Some(*photo);
        }
        let (width, height, colors) = jpeg_size(data)?;
        let space = match colors {
            1 => "DeviceGray",
            3 => "DeviceRGB",
            _ => return None,
        };
        let piece = self.packed(&format!("/Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace/{space}/BitsPerComponent 8/Filter/DCTDecode"), data);
        let photo = Photo { piece, width, height };
        self.photos.insert(key, photo);
        Some(photo)
    }

    /// Mostra uma imagem neste sítio: o canto e o tamanho.
    pub fn show(&mut self, photo: Photo, [x, y, w, h]: [f32; 4]) {
        let area = Round::between((x, y), (x + w, y + h), [[0.0; 2]; 4]).area();
        self.draw(area, 255, |press| {
            order(&mut press.ink, &[], "q");
            order(&mut press.ink, &[w, 0.0, 0.0, -h, x, y + h], "cm");
            press.ink.extend(format!("/X{} Do Q\n", photo.piece).as_bytes());
        });
    }

    // As letras.

    /// Em que lista está uma letra, e com que número. Se for nova, desenha-se.
    fn code(&mut self, source: &Source, glyph: u16, letters: &str) -> (usize, u8, f32) {
        let is_same = |other: &Source| match (source, other) {
            (Source::Voice(one), Source::Voice(other)) => Rc::ptr_eq(one, other),
            (Source::Strokes(one), Source::Strokes(other)) => one == other,
            _ => false,
        };
        let key = (glyph, String::from(letters));
        let mut room = None;
        for (at, font) in self.fonts.iter().enumerate().filter(|(_, font)| is_same(&font.source)) {
            if let Some(code) = font.codes.get(&key) {
                return (at, *code, font.shapes[usize::from(*code)].1);
            }
            if font.shapes.len() < MAX_CODES {
                room = Some(at);
            }
        }
        let at = room.unwrap_or_else(|| {
            let piece = self.keep(Vec::new());
            let source = match source {
                Source::Voice(voice) => Source::Voice(voice.clone()),
                Source::Strokes(is_bold) => Source::Strokes(*is_bold),
            };
            self.fonts.push(Font { source, piece, codes: BTreeMap::new(), shapes: Vec::new() });
            self.fonts.len() - 1
        });
        let (drawing, width) = shape(source, glyph, letters);
        let piece = self.stream("", &drawing);
        let font = &mut self.fonts[at];
        let code = font.shapes.len() as u8;
        font.codes.insert(key, code);
        font.shapes.push((piece, width, String::from(letters)));
        (at, code, width)
    }

    /// Escreve um texto, com a linha em `y`. O que `is_seen` diz que não se vê pode na mesma
    /// procurar-se e copiar-se: serve para o que já vai numa imagem.
    pub fn text(&mut self, set: &Set, (x, y): (f32, f32), color: u32, is_bold: bool, text: &str, is_seen: bool) {
        let spots: Vec<(Source, u16, String, f32)> = set.spots(text).into_iter().map(|(voice, glyph, letters, x)| (voice.map_or(Source::Strokes(is_bold), Source::Voice), glyph, letters, x)).collect();
        self.write(&spots, set.size, (x, y), set.width(text), color, is_seen);
    }

    /// O mesmo com as letras de riscos do vibeOS, que medem todas metade da altura.
    pub fn strokes(&mut self, (x, y): (i32, i32), size: i32, color: u32, is_bold: bool, text: &str) {
        let step = (size / 2) as f32;
        let spots: Vec<(Source, u16, String, f32)> = text.chars().enumerate().map(|(at, letter)| (Source::Strokes(is_bold), 0, String::from(letter), at as f32 * step)).collect();
        self.write(&spots, size as f32, (x as f32, (y + size * 3 / 4) as f32), step * spots.len() as f32, color, true);
    }

    fn write(&mut self, spots: &[(Source, u16, String, f32)], size: f32, (x, y): (f32, f32), width: f32, color: u32, is_seen: bool) {
        if size < 0.5 || spots.is_empty() {
            return;
        }
        let codes: Vec<(usize, u8, f32, f32)> = spots.iter().map(|(source, glyph, letters, x)| {
            let (font, code, width) = self.code(source, *glyph, letters);
            (font, code, width, *x)
        }).collect();
        // As letras podem sair um bocadinho do lugar delas.
        let more = size / 3.0;
        let area = Round::between((x - more, y - size * 1.1), (x + width + more, y + size * 0.45), [[0.0; 2]; 4]).area();
        let area = if self.clip.w > 0 && has(self.clip, Area { x: area.x + more as i32 + 1, y: area.y, w: area.w - 2 * more as i32 - 2, h: area.h }) { area.meet(self.clip) } else { area };
        self.draw(area, 255, |press| {
            press.dye(color);
            let ink = &mut press.ink;
            ink.extend(if is_seen { &b"BT\n"[..] } else { b"BT 3 Tr\n" });
            for run in codes.chunk_by(|one, other| one.0 == other.0) {
                ink.extend(format!("/F{} ", run[0].0).as_bytes());
                order(ink, &[size], "Tf");
                let start = run[0].3;
                order(ink, &[1.0, 0.0, 0.0, -1.0, x + start, y], "Tm");
                ink.extend(b"[<");
                let mut at = 0.0;
                for (_, code, width, place) in run {
                    // Quanto falta para onde ela tem de ficar, em milésimos da altura.
                    let gap = ((place - start) / size * 1000.0 - at) as i32;
                    if gap != 0 {
                        ink.extend(format!(">{}<", -gap).as_bytes());
                        at += gap as f32;
                    }
                    ink.extend(format!("{code:02X}").as_bytes());
                    at += width * 1000.0 / EM;
                }
                ink.extend(b">]TJ\n");
            }
            ink.extend(if is_seen { &b"ET\n"[..] } else { b"0 Tr ET\n" });
        });
    }

    // O fim.

    fn finish_fonts(&mut self) {
        for font in core::mem::take(&mut self.fonts) {
            let mut map = String::from("/CIDInit/ProcSet findresource begin 12 dict begin begincmap/CMapType 2 def/CMapName/V def\n1 begincodespacerange<00><FF>endcodespacerange\n");
            let all: Vec<(usize, &str)> = font.shapes.iter().enumerate().map(|(code, (_, _, letters))| (code, &letters[..])).filter(|(_, letters)| !letters.is_empty()).collect();
            for some in all.chunks(100) {
                map += &format!("{} beginbfchar\n", some.len());
                for (code, letters) in some {
                    map += &format!("<{code:02X}><");
                    letters.encode_utf16().for_each(|unit| map += &format!("{unit:04X}"));
                    map += ">\n";
                }
                map += "endbfchar\n";
            }
            map += "endcmap CMapName currentdict/CMap defineresource pop end end";
            let map = self.stream("", map.as_bytes());
            let (mut names, mut shapes, mut widths) = (String::new(), String::new(), Vec::new());
            for (code, (piece, width, _)) in font.shapes.iter().enumerate() {
                names += &format!("/g{code}");
                shapes += &format!("/g{code} {piece} 0 R");
                put(&mut widths, *width);
            }
            let widths = String::from_utf8(widths).unwrap_or_default();
            let part = 1.0 / EM;
            let last = font.shapes.len().max(1) - 1;
            self.pieces[font.piece - 1] = format!("<</Type/Font/Subtype/Type3/FontBBox[{0} {0} {1} {1}]/FontMatrix[{part} 0 0 {part} 0 0]/FirstChar 0/LastChar {last}/Widths[{widths}]/Encoding<</Type/Encoding/Differences[0{names}]>>/CharProcs<<{shapes}>>/Resources<<>>/ToUnicode {map} 0 R>>", -EM, 2.0 * EM).into_bytes();
        }
    }

    /// Os capítulos, uns dentro dos outros. Devolve a peça que os junta.
    fn finish_chapters(&mut self, chapters: &[Chapter], sheet_piece: &dyn Fn(usize) -> Piece) -> Option<Piece> {
        if chapters.is_empty() {
            return None;
        }
        let root = self.keep(Vec::new());
        let first = root + 1;
        self.pieces.resize(root + chapters.len(), Vec::new());
        // De quem é cada um: o mais perto para trás que esteja menos fundo.
        let parent = |at: usize| (0..at).rev().find(|other| chapters[*other].depth < chapters[at].depth);
        let parents: Vec<Option<usize>> = (0..chapters.len()).map(parent).collect();
        let kids = |of: Option<usize>| (0..chapters.len()).filter(|at| parents[*at] == of).collect::<Vec<usize>>();
        let edges = |kids: &[usize]| match (kids.first(), kids.last()) {
            (Some(one), Some(last)) => format!("/First {} 0 R/Last {} 0 R/Count {}", first + one, first + last, kids.len()),
            _ => String::new(),
        };
        self.pieces[root - 1] = format!("<</Type/Outlines{}>>", edges(&kids(None))).into_bytes();
        let mut families: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
        parents.iter().enumerate().for_each(|(at, parent)| families.entry(*parent).or_default().push(at));
        for (at, chapter) in chapters.iter().enumerate() {
            let family = &families[&parents[at]];
            let place = family.binary_search(&at).unwrap_or(0);
            let mut body = format!("<</Title {}/Parent {} 0 R/Dest[{} 0 R/XYZ null {} null]", words(&chapter.name), parents[at].map_or(root, |parent| first + parent), sheet_piece(chapter.sheet), self.height_of(chapter.y));
            if place > 0 {
                body += &format!("/Prev {} 0 R", first + family[place - 1]);
            }
            if let Some(next) = family.get(place + 1) {
                body += &format!("/Next {} 0 R", first + next);
            }
            body += &families.get(&Some(at)).map_or(String::new(), |kids| edges(kids));
            self.pieces[first + at - 1] = (body + ">>").into_bytes();
        }
        Some(root)
    }

    /// Uma altura da folha como o PDF a conta, de baixo para cima.
    fn height_of(&self, y: f32) -> i32 {
        (self.paper.height - self.paper.margin.1 - y * self.paper.scale) as i32
    }

    /// O ficheiro inteiro.
    pub fn finish(mut self, title: &str, chapters: &[Chapter]) -> Vec<u8> {
        let font_names: String = self.fonts.iter().enumerate().map(|(at, font)| format!("/F{at} {} 0 R", font.piece)).collect();
        self.finish_fonts();
        let pictures = self.photos.values().map(|photo| photo.piece).chain(self.forms.iter().copied());
        let picture_names: String = pictures.map(|piece| format!("/X{piece} {piece} 0 R")).collect();
        let states: String = self.states.iter().map(|(name, body)| format!("/{name}{body}")).collect();
        self.pieces[2] = format!("<</Font<<{font_names}>>/XObject<<{picture_names}>>/ExtGState<<{states}>>>>").into_bytes();
        // As folhas vêm todas a seguir umas às outras.
        let (first, count) = (self.pieces.len() + 1, self.leaves.len());
        let sheet_piece = |sheet: usize| first + sheet.min(count.max(1) - 1);
        let Paper { width, height, margin, scale } = self.paper;
        for leaf in core::mem::take(&mut self.leaves) {
            let mut links = String::new();
            for (area, target) in &leaf.links {
                let (left, right) = (margin.0 + area.x as f32 * scale, margin.0 + (area.x + area.w) as f32 * scale);
                let (top, bottom) = (height - margin.1 - area.y as f32 * scale, height - margin.1 - (area.y + area.h) as f32 * scale);
                links += &format!("<</Type/Annot/Subtype/Link/F 4/Border[0 0 0]/Rect[{left:.2} {bottom:.2} {right:.2} {top:.2}]");
                links += &match target {
                    Target::Web(link) => format!("/A<</S/URI/URI{}>>>>", address(link)),
                    Target::Sheet(sheet, y) => format!("/Dest[{} 0 R/XYZ null {} null]>>", sheet_piece(*sheet), self.height_of(*y)),
                };
            }
            let links = if links.is_empty() { links } else { format!("/Annots[{links}]") };
            self.keep(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {width:.2} {height:.2}]/Resources 3 0 R/Contents {} 0 R{links}/Group<</S/Transparency/CS/DeviceRGB>>>>", leaf.piece).into_bytes());
        }
        let kids: String = (0..count).map(|at| format!("{} 0 R ", first + at)).collect();
        self.pieces[1] = format!("<</Type/Pages/Count {count}/Kids[{kids}]>>").into_bytes();
        let outline = self.finish_chapters(chapters, &sheet_piece).map_or(String::new(), |piece| format!("/Outlines {piece} 0 R/PageMode/UseOutlines"));
        self.pieces[0] = format!("<</Type/Catalog/Pages 2 0 R{outline}/ViewerPreferences<</DisplayDocTitle true>>>>").into_bytes();
        let about = self.keep(format!("<</Title {}/Producer(vibeOS)>>", words(title)).into_bytes());
        let mut out = Vec::from(*b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n");
        let mut places = Vec::with_capacity(self.pieces.len());
        for (at, body) in core::mem::take(&mut self.pieces).into_iter().enumerate() {
            places.push(out.len());
            out.extend(format!("{} 0 obj\n", at + 1).as_bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let table = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1).as_bytes());
        places.iter().for_each(|place| out.extend(format!("{place:010} 00000 n \n").as_bytes()));
        out.extend(format!("trailer\n<</Size {}/Root 1 0 R/Info {about} 0 R>>\nstartxref\n{table}\n%%EOF\n", places.len() + 1).as_bytes());
        out
    }
}

/// O desenho de uma letra, com a linha no zero e o cimo para cima, e a largura dela.
fn shape(source: &Source, glyph: u16, letters: &str) -> (Vec<u8>, f32) {
    let mut out = Vec::new();
    match source {
        Source::Voice(voice) => {
            let width = voice.width(glyph) * EM;
            order(&mut out, &[width, 0.0], "d0");
            let mut tracer = Tracer { steps: Some(Vec::new()), ..Tracer::new(voice.upright(EM)) };
            voice.trace(glyph, &mut tracer);
            let mut is_empty = true;
            for step in tracer.steps.unwrap_or_default() {
                let whole = |(x, y): (f32, f32)| [round(x), round(y)];
                match step {
                    Step::Go(to) => {
                        if !is_empty {
                            order(&mut out, &[], "h");
                        }
                        order(&mut out, &whole(to), "m");
                    }
                    Step::Line(to) => order(&mut out, &whole(to), "l"),
                    Step::Curve(a, b, to) => {
                        let ([a, b], [c, d], [e, f]) = (whole(a), whole(b), whole(to));
                        order(&mut out, &[a, b, c, d, e, f], "c");
                    }
                    Step::Close => {}
                }
                is_empty = false;
            }
            if !is_empty && voice.is_fat() {
                // O contorno também conta: fica mais grossa por igual.
                order(&mut out, &[EM / 24.0], "w 1 j h B");
            } else if !is_empty {
                order(&mut out, &[], "h f");
            }
            (out, width)
        }
        Source::Strokes(is_bold) => {
            order(&mut out, &[EM / 2.0, 0.0], "d0");
            let letter = letters.chars().next().unwrap_or(' ');
            let grid = EM / 20.0;
            let lines = if letter.is_whitespace() { Vec::new() } else { font::lines(letter) };
            if !lines.is_empty() {
                order(&mut out, &[font::pen(EM, *is_bold)], "w 1 J 1 j");
            }
            for ((x, y), (to_x, to_y)) in &lines {
                order(&mut out, &[x * grid, (15.0 - y) * grid], "m");
                order(&mut out, &[to_x * grid, (15.0 - to_y) * grid], "l");
            }
            if !lines.is_empty() {
                order(&mut out, &[], "S");
            }
            (out, EM / 2.0)
        }
    }
}

fn round(value: f32) -> f32 {
    super::maths::floor32(value + 0.5)
}

/// A largura, a altura e quantas cores tem um JPEG. Nada se não for dos que todos sabem abrir.
fn jpeg_size(data: &[u8]) -> Option<(i32, i32, u8)> {
    let word = |at: usize| Some(usize::from(*data.get(at)?) << 8 | usize::from(*data.get(at + 1)?));
    let mut at = 2;
    if data.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    loop {
        if *data.get(at)? != 0xff {
            return None;
        }
        let kind = *data.get(at + 1)?;
        if kind == 0xff {
            at += 1;
            continue;
        }
        let long = word(at + 2)?;
        match kind {
            0xc0..=0xc2 => {
                let is_usual = *data.get(at + 4)? == 8;
                return is_usual.then_some((word(at + 7)? as i32, word(at + 5)? as i32, *data.get(at + 9)?)).filter(|(width, height, _)| *width > 0 && *height > 0);
            }
            0xda | 0xd9 => return None,
            _ => at += 2 + long,
        }
    }
}
