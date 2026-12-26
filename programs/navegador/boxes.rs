//! As caixas de uma página: junta a árvore do HTML com o aspeto de cada etiqueta e faz a
//! lista do que é preciso arrumar. Não sabe onde fica nada.

use alloc::borrow::Cow;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::Cell;

use super::css::look::{Case, Display, Look, Mark, Position, Side};
use super::css::{dots, Looks};
use super::html::Document;
use super::page::{self, Field, Sizes};
use super::selector::{Pseudo, MODAL, POPPED};

/// Mais fundo do que isto não se mostra: a pilha não é infinita.
const MAX_DEPTH: usize = 220;

/// Uma caixa, com o que tem dentro.
pub struct Shape {
    /// A etiqueta de onde veio, e a ligação onde está.
    pub node: usize,
    pub link: Option<usize>,
    pub look: Rc<Look>,
    pub content: Content,
    /// Não é a de nenhuma etiqueta: só junta texto solto.
    pub is_loose: bool,
    /// É um botão com mais do que texto lá dentro.
    pub is_button: bool,
    /// O que fica ao lado, se for um item de uma lista.
    pub mark: Option<Marker>,
    /// O mínimo e o máximo que precisa de largura, quando já se fez essa conta.
    pub sizes: Cell<Option<(i32, i32)>>,
}

pub enum Marker {
    Dot,
    Text(String),
}

pub enum Content {
    /// Umas por baixo das outras, ou como a caixa mandar.
    Blocks(Vec<Shape>),
    /// Texto e o que vai no meio dele.
    Line(Vec<Bit>),
    /// Uma imagem, com o tamanho verdadeiro se já se souber.
    Picture(Option<(i32, i32)>),
    Field(Field),
}

pub enum Bit {
    Text { text: String, look: Rc<Look>, node: usize, link: Option<usize> },
    /// Começa e acaba uma etiqueta que vai no meio do texto.
    Open { node: usize, look: Rc<Look> },
    Close { look: Rc<Look> },
    /// Uma caixa que conta como uma letra, ou que está encostada a um lado, ou fora do sítio.
    Box(Shape),
    /// Muda de linha.
    Break { node: usize, look: Rc<Look> },
    /// Aqui pode mudar-se de linha.
    Chance,
}

/// O que se encontra dentro de uma etiqueta, antes de se saber como se arruma.
enum Part {
    Bit(Bit),
    Block(Shape),
}

struct Builder<'a> {
    document: &'a Document,
    looks: &'a Looks,
    sizes: &'a Sizes,
    depth: usize,
    /// As que estão por cima da página toda, e a que se está agora a pôr lá.
    tops: Vec<usize>,
    top: Option<usize>,
    /// O aspeto dela, que não é bem o que a página lhe deu.
    shown: Option<Rc<Look>>,
}

/// As caixas da página toda.
pub fn build(document: &Document, looks: &Looks, sizes: &Sizes) -> Option<Shape> {
    let look = looks.own.first()?.clone()?;
    let mut builder = Builder { document, looks, sizes, depth: 0, tops: Vec::new(), top: None, shown: None };
    let mut parts = builder.children(0, &look, None);
    // As que se abriram por último ficam por cima, e uma pode estar dentro de outra.
    let turn = |node: &usize| document.nodes[*node].attribute(MODAL).or(document.nodes[*node].attribute(POPPED)).and_then(|turn| turn.parse::<u32>().ok());
    while let Some((at, node)) = builder.tops.iter().copied().enumerate().min_by_key(|(_, node)| turn(node)) {
        builder.tops.remove(at);
        builder.top = Some(node);
        builder.over(node, &mut parts);
    }
    Some(shape(0, None, look, parts))
}

fn shape(node: usize, link: Option<usize>, look: Rc<Look>, parts: Vec<Part>) -> Shape {
    let content = gather(node, link, &look, parts);
    Shape { node, link, look, content, is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }
}

pub fn is_blank(bit: &Bit) -> bool {
    match bit {
        Bit::Text { text, look, .. } => !look.letters.keeps_spaces && text.trim_matches(page::is_space).is_empty(),
        Bit::Open { look, .. } | Bit::Close { look } => !is_drawn(look),
        Bit::Chance => true,
        _ => false,
    }
}

/// Uma etiqueta que se vê mesmo sem nada dentro.
pub fn is_drawn(look: &Look) -> bool {
    look.fill() != 0 || !look.shadows.is_empty() || look.outline.line != super::css::look::Stroke::None || (0..4).any(|side| look.edge(side) > 0.0) || look.padding.iter().any(|side| side.or_zero(0.0) > 0.0)
}

/// Se há blocos, o texto solto entre eles também fica em blocos.
fn gather(node: usize, link: Option<usize>, look: &Rc<Look>, parts: Vec<Part>) -> Content {
    let is_strict = matches!(look.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid | Display::Table | Display::InlineTable | Display::Rows | Display::Row);
    if !is_strict && !parts.iter().any(|part| matches!(part, Part::Block(_))) {
        return Content::Line(parts.into_iter().filter_map(|part| if let Part::Bit(bit) = part { Some(bit) } else { None }).collect());
    }
    let mut blocks = Vec::new();
    let mut loose: Vec<Bit> = Vec::new();
    let flush = |loose: &mut Vec<Bit>, blocks: &mut Vec<Shape>| {
        let bits = core::mem::take(loose);
        if bits.iter().all(is_blank) {
            return;
        }
        let mut own = Look::new(&look.letters);
        own.display = Display::Block;
        blocks.push(Shape { node, link, look: Rc::new(own), content: Content::Line(bits), is_loose: true, is_button: false, mark: None, sizes: Cell::new(None) });
    };
    for part in parts {
        match part {
            // Numa fila de caixas, cada uma vale por si.
            Part::Bit(Bit::Box(shape)) if is_strict => {
                flush(&mut loose, &mut blocks);
                blocks.push(shape);
            }
            Part::Bit(bit) => loose.push(bit),
            Part::Block(shape) => {
                flush(&mut loose, &mut blocks);
                blocks.push(shape);
            }
        }
    }
    flush(&mut loose, &mut blocks);
    Content::Blocks(blocks)
}

impl Builder<'_> {
    /// Uma janela da página, por cima de tudo o resto, e o que tapa o que está por trás dela.
    fn over(&mut self, node: usize, parts: &mut Vec<Part>) {
        let raised = |look: &Rc<Look>| {
            let mut look = (**look).clone();
            look.level = Some(i32::MAX);
            Rc::new(look)
        };
        let Some(Some(look)) = self.looks.own.get(node) else { return };
        let trims = self.looks.trims.get(&node).into_iter().flatten();
        if let Some((_, back)) = trims.into_iter().find(|(pseudo, look)| *pseudo == Pseudo::Backdrop && look.display != Display::None) {
            let mut own = shape(node, None, raised(back), Vec::new());
            own.is_loose = true;
            parts.push(place(own));
        }
        let mut inside = Vec::new();
        let inner = raised(look);
        self.shown = Some(inner.clone());
        self.part(node, &inner, None, &mut 1, &mut inside);
        parts.append(&mut inside);
    }

    fn children(&mut self, node: usize, look: &Rc<Look>, link: Option<usize>) -> Vec<Part> {
        let mut parts = Vec::new();
        self.extra(node, link, true, &mut parts);
        if self.depth < MAX_DEPTH {
            self.depth += 1;
            let mut number = self.document.nodes[node].attribute("start").and_then(|start| start.trim().parse().ok()).unwrap_or(1i32);
            // Um `<details>` fechado só mostra o título.
            let own = &self.document.nodes[node];
            let is_closed = own.name == "details" && own.attribute("open").is_none();
            for child in own.children.iter().filter(|child| !is_closed || self.document.nodes[**child].name == "summary") {
                self.part(*child, look, link, &mut number, &mut parts);
            }
            self.depth -= 1;
        }
        self.extra(node, link, false, &mut parts);
        parts
    }

    /// O que a folha de estilo inventa antes ou depois.
    fn extra(&mut self, node: usize, link: Option<usize>, is_before: bool, parts: &mut Vec<Part>) {
        let Some(look) = (if is_before { &self.looks.before } else { &self.looks.after }).get(&node) else { return };
        // Os bocados ímpares são nomes de atributos (`attr()`).
        let pieces = look.content.as_deref().unwrap_or("").split(super::css::look::ATTRIBUTE).enumerate();
        let element = &self.document.nodes[node];
        let text: String = pieces.map(|(at, piece)| if at % 2 == 1 { element.attribute(piece).unwrap_or("") } else { piece }).collect();
        let mut inside = Vec::new();
        words(&text, look, node, link, &mut inside);
        if look.display == Display::Inline && look.float == Side::None {
            parts.push(Part::Bit(Bit::Open { node, look: look.clone() }));
            parts.extend(inside);
            parts.push(Part::Bit(Bit::Close { look: look.clone() }));
            return;
        }
        let mut own = shape(node, link, look.clone(), inside);
        own.is_loose = true;
        parts.push(place(own));
    }

    fn part(&mut self, node: usize, parent: &Rc<Look>, link: Option<usize>, number: &mut i32, parts: &mut Vec<Part>) {
        let document = self.document;
        let element = &document.nodes[node];
        if element.name.is_empty() {
            let look = parent.clone();
            let node = element.parent.unwrap_or(node);
            words(&element.text, &look, node, link, parts);
            return;
        }
        let Some(look) = self.shown.take().or_else(|| self.looks.own[node].clone()) else { return };
        if look.display == Display::None {
            return;
        }
        let link = if element.name == "a" && element.attribute("href").is_some() { Some(node) } else { link };
        match &element.name[..] {
            "br" => return parts.push(Part::Bit(Bit::Break { node, look })),
            "wbr" => return parts.push(Part::Bit(Bit::Chance)),
            _ => {}
        }
        if element.attribute(MODAL).or(element.attribute(POPPED)).is_some() && self.top != Some(node) {
            self.tops.push(node);
            return;
        }
        // Uma caixa de marcar sem o aspeto do costume é uma caixa como as outras.
        let is_bare = look.is_bare && matches!(page::field(document, node), Some(Field::Check | Field::Radio));
        if is_bare || element.name == "button" && self.is_rich(node, &look) {
            let inside = self.children(node, &look, Some(node));
            let mut own = shape(node, Some(node), look, inside);
            own.is_button = true;
            return parts.push(place(own));
        }
        if let Some(field) = page::field(document, node) {
            let is_empty = matches!(field, Field::Submit | Field::Button) && page::drawn_label(document, node).is_empty() && !is_drawn_by_page(&look);
            if field != Field::Hidden && !is_empty {
                parts.push(place(Shape { node, link, look, content: Content::Field(field), is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
            }
            return;
        }
        if element.name == "img" {
            return self.picture(node, look, link, parts);
        }
        if element.name == "svg" {
            return self.drawing(node, look, link, parts);
        }
        if element.name == "canvas" {
            let (w, h) = super::brush::natural(element.attribute("width"), element.attribute("height"));
            let content = Content::Picture(Some(self.grown((w as i32, h as i32))));
            return parts.push(place(Shape { node, link, look, content, is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
        }
        // O que está dentro é outra página (`framed.rs`): aqui só se lhe guarda o lugar.
        if element.name == "iframe" {
            let side = |name: &str, usual: i32| element.attribute(name).and_then(|side| side.trim().trim_end_matches("px").parse::<i32>().ok()).map_or(usual, |side| side.clamp(0, 4096));
            let content = Content::Picture(Some(self.grown((side("width", 300), side("height", 150)))));
            return parts.push(place(Shape { node, link, look, content, is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
        }
        // O leitor desenha-o o `audio.js`, como um programa da página faria.
        if element.name == "audio" {
            let content = Content::Picture(Some(self.grown((300, 54))));
            return parts.push(place(Shape { node, link, look, content, is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
        }
        let mut inside = self.children(node, &look, link);
        let is_empty = |parts: &[Part]| parts.iter().all(|part| matches!(part, Part::Bit(bit) if is_blank(bit)));
        // Uma ligação que só tem um desenho que aqui não se vê: fica o nome dela.
        if link == Some(node) && look.position != Position::Absolute && is_empty(&inside) {
            if let Some(name) = element.attribute("aria-label").or(element.attribute("title")) {
                inside.push(Part::Bit(Bit::Text { text: name.to_string(), look: look.clone(), node, link }));
            }
        }
        if look.display == Display::Contents {
            return parts.extend(inside);
        }
        if look.display == Display::Inline && look.float == Side::None {
            return inline(node, look, inside, parts);
        }
        let mut own = shape(node, link, look, inside);
        if own.look.display == Display::Item {
            if let Some(wanted) = element.attribute("value").and_then(|value| value.trim().parse().ok()) {
                *number = wanted;
            }
            own.mark = marker(own.look.letters.mark, *number);
            *number = number.saturating_add(1);
        }
        parts.push(place(own));
    }

    /// Um botão que tem lá dentro um desenho, ou texto que a página arrumou à maneira dela.
    fn is_rich(&self, node: usize, look: &Look) -> bool {
        let is_seen = |inner: &usize| self.looks.own.get(*inner).and_then(Option::as_ref).is_some_and(|look| look.display != Display::None);
        let inside = self.document.inside(node);
        let is_drawing = |inner: &usize| matches!(&self.document.nodes[*inner].name[..], "svg" | "img" | "canvas") && is_seen(inner);
        let has_extra = [&self.looks.before, &self.looks.after].iter().any(|all| inside.iter().any(|inner| all.contains_key(inner)));
        inside.iter().any(is_drawing) || look.is_dressed && (has_extra || inside.iter().skip(1).any(is_seen))
    }

    /// O tamanho de uma imagem, com a página aumentada ou diminuída.
    fn grown(&self, (w, h): (i32, i32)) -> (i32, i32) {
        let grow = |side: i32| (side as f32 * self.looks.zoom + 0.5) as i32;
        (grow(w), grow(h))
    }

    fn drawing(&mut self, node: usize, look: Rc<Look>, link: Option<usize>, parts: &mut Vec<Part>) {
        use super::css::values::Length;
        let (w, h, shape) = super::svg::natural(self.document, node);
        let mut look = look;
        let real = match shape {
            // Só se sabe a forma: a largura é a que houver.
            Some(shape) => {
                if w.is_none() && matches!((&look.width[0], &look.height[0]), (Length::Auto, Length::Auto)) {
                    Rc::make_mut(&mut look).width[0] = Length::Sum(0.0, 1.0);
                }
                let tall = 1000.0 / shape.max(1.0);
                ((tall * shape + 0.5) as i32, (tall + 0.5) as i32)
            }
            None => self.grown((w.map_or(300, |w| (w + 0.5) as i32), h.map_or(150, |h| (h + 0.5) as i32))),
        };
        parts.push(place(Shape { node, link, look, content: Content::Picture(Some(real)), is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
    }

    fn picture(&mut self, node: usize, look: Rc<Look>, link: Option<usize>, parts: &mut Vec<Part>) {
        let element = &self.document.nodes[node];
        let real = self.sizes.get(&node).map(|size| self.grown(*size));
        let has_side = |lengths: &[super::css::values::Length; 3]| lengths[0].of(Some(100.0)).is_some();
        let known = [has_side(&look.width), has_side(&look.height), look.ratio.is_some()].iter().filter(|side| **side).count();
        // Sem imagem, fica o que dizem que ela é.
        if real == Some((0, 0)) || real.is_none() && known < 2 {
            let text = element.attribute("alt").unwrap_or("").trim();
            if !text.is_empty() {
                let mut own = Look::new(&look.letters);
                own.letters.color = if link.is_some() { own.letters.color } else { 0xff00_0000 | page::colors::DIM };
                parts.push(Part::Bit(Bit::Text { text: format!("[{text}]"), look: Rc::new(own), node, link }));
            }
            return;
        }
        // Os atributos dizem a forma dela antes de ela chegar.
        let asked = |name: &str| element.attribute(name).and_then(|size| size.trim().trim_end_matches("px").parse::<i32>().ok()).filter(|size| (1..10_000).contains(size));
        let shown = real.or_else(|| Some(self.grown((asked("width")?, asked("height")?))));
        parts.push(place(Shape { node, link, look, content: Content::Picture(shown), is_loose: false, is_button: false, mark: None, sizes: Cell::new(None) }));
    }
}

/// Junta um texto. Os sinais que não se veem saem; o que tem largura zero deixa a linha mudar ali.
fn words(text: &str, look: &Rc<Look>, node: usize, link: Option<usize>, parts: &mut Vec<Part>) {
    let is_hidden = |letter: char| matches!(letter, '\u{ad}' | '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}');
    for (at, text) in text.split('\u{200b}').enumerate() {
        if at > 0 {
            parts.push(Part::Bit(Bit::Chance));
        }
        let text = if text.contains(is_hidden) { text.replace(is_hidden, "") } else { text.to_string() };
        if !text.is_empty() {
            parts.push(Part::Bit(Bit::Text { text, look: look.clone(), node, link }));
        }
    }
}

/// A página deu-lhe um aspeto que não depende do nome que tem.
fn is_drawn_by_page(look: &Look) -> bool {
    !look.layers().is_empty() || look.width[0].of(Some(100.0)).is_some()
}

/// Uma caixa vai no meio do texto ou numa linha só dela.
fn place(shape: Shape) -> Part {
    let look = &shape.look;
    if look.display.is_inline() || look.float != Side::None || look.is_away() {
        Part::Bit(Bit::Box(shape))
    } else {
        Part::Block(shape)
    }
}

/// Uma etiqueta no meio do texto. Se tiver blocos dentro, abre-se para eles passarem.
fn inline(node: usize, look: Rc<Look>, inside: Vec<Part>, parts: &mut Vec<Part>) {
    let open = || Part::Bit(Bit::Open { node, look: look.clone() });
    let close = || Part::Bit(Bit::Close { look: look.clone() });
    parts.push(open());
    for part in inside {
        if let Part::Block(_) = part {
            parts.extend([close(), part, open()]);
        } else {
            parts.push(part);
        }
    }
    parts.push(close());
}

fn marker(mark: Mark, number: i32) -> Option<Marker> {
    let letters = |first: u8| {
        let mut left = number;
        let mut text = Vec::new();
        while left > 0 {
            text.push(char::from(first + ((left - 1) % 26) as u8));
            left = (left - 1) / 26;
        }
        text.iter().rev().collect::<String>()
    };
    Some(match mark {
        Mark::None => return None,
        Mark::Dot | Mark::Ring | Mark::Square => Marker::Dot,
        Mark::Letter if number > 0 => Marker::Text(format!("{}.", letters(b'a'))),
        Mark::BigLetter if number > 0 => Marker::Text(format!("{}.", letters(b'A'))),
        Mark::Roman if (1..4000).contains(&number) => Marker::Text(format!("{}.", roman(number).to_lowercase())),
        Mark::BigRoman if (1..4000).contains(&number) => Marker::Text(format!("{}.", roman(number))),
        _ => Marker::Text(format!("{number}.")),
    })
}

fn roman(number: i32) -> String {
    const PARTS: [(i32, &str); 13] =
        [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut left = number;
    let mut out = String::new();
    for (value, text) in PARTS {
        while left >= value {
            out.push_str(text);
            left -= value;
        }
    }
    out
}

/// O texto com as maiúsculas que a página quer.
pub fn cased(text: &str, case: Case) -> Cow<'_, str> {
    match case {
        Case::Same => Cow::Borrowed(text),
        Case::Upper => Cow::Owned(text.to_uppercase()),
        Case::Lower => Cow::Owned(text.to_lowercase()),
        Case::Title => {
            let mut is_first = true;
            Cow::Owned(
                text.chars()
                    .map(|letter| {
                        let is_start = core::mem::replace(&mut is_first, !letter.is_alphanumeric() && letter != '\'');
                        if is_start { letter.to_uppercase().next().unwrap_or(letter) } else { letter }
                    })
                    .collect(),
            )
        }
    }
}

/// O tamanho com que as letras se desenham.
pub fn letter_size(look: &Look) -> i32 {
    dots(look.letters.size).clamp(0, 200)
}
