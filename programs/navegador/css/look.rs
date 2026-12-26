//! O aspeto de uma etiqueta: tudo o que as folhas de estilo podem dizer dela e que o
//! navegador sabe fazer.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::super::faces::{Hand, Set};
use super::super::folds::Fold;
use super::super::scrolls;
pub use super::super::shapes::{Cap, Join};
use super::super::shapes::Nib;
use super::gradient::Gradient;
use super::moves::Motion;
use super::turn::{self, Matrix, Step};
use super::veil::{self, Veil};
use super::values::{self, color, function, length, parts, plain, words, Color, Length, Units, CLEAR};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Display {
    None,
    /// Não existe, mas o que está dentro sim.
    Contents,
    #[default]
    Inline,
    InlineBlock,
    Block,
    /// Um bloco que não se mistura com o que está à volta.
    Alone,
    Item,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    Rows,
    Row,
    Cell,
    Caption,
    /// As colunas de uma tabela, que não se veem.
    Column,
}

impl Display {
    pub fn is_inline(self) -> bool {
        matches!(self, Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable)
    }

    /// A mesma coisa, mas numa linha só dela.
    fn as_block(self) -> Self {
        match self {
            Display::Inline | Display::Rows | Display::Row | Display::Cell | Display::Caption | Display::Column => Display::Block,
            Display::InlineBlock => Display::Alone,
            Display::InlineFlex => Display::Flex,
            Display::InlineGrid => Display::Grid,
            Display::InlineTable => Display::Table,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Position {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Side {
    #[default]
    None,
    Left,
    Right,
    Both,
}

/// Para onde se encosta alguma coisa, ou como se reparte o espaço que sobra.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Align {
    #[default]
    Normal,
    Start,
    Center,
    End,
    Stretch,
    Baseline,
    Between,
    Around,
    Evenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
    /// Como o `<center>`: os blocos também vão para o meio.
    AllCenter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tall {
    Normal,
    Times(f32),
    Points(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Case {
    #[default]
    Same,
    Upper,
    Lower,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Mark {
    #[default]
    Dot,
    Ring,
    Square,
    Number,
    Letter,
    BigLetter,
    Roman,
    BigRoman,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Level {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
    TextTop,
    TextBottom,
    Sub,
    Super,
    Raised(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    /// O que não cabe vê-se a deslizar.
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Fit {
    #[default]
    Fill,
    Contain,
    Cover,
    None,
}

/// Quanto mede uma coluna ou uma linha de uma grelha.
#[derive(Clone, Debug, PartialEq)]
pub enum Track {
    Fixed(Length),
    /// Uma parte do que sobrar.
    Share(f32),
    Between(Length, Length),
    /// No mínimo isto, e uma parte do que sobrar.
    Least(Length, f32),
    /// Tantas quantas couberem. Verdadeiro se as vazias fecham.
    Repeat(bool, Rc<[Track]>),
}

/// Onde começa ou acaba uma coisa numa grelha.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Line {
    #[default]
    Auto,
    At(i32),
    Span(i32),
    Name(Rc<str>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Vê-se por dentro da caixa, como se ela fosse um buraco.
    pub is_inside: bool,
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

/// O traço de uma borda.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Stroke {
    #[default]
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
    /// As que fazem de conta que têm altura: um sulco, uma aresta, para dentro e para fora.
    Groove,
    Ridge,
    Inset,
    Outset,
}

impl Stroke {
    const NAMES: [(&'static str, Stroke); 10] = [
        ("none", Stroke::None), ("hidden", Stroke::None), ("solid", Stroke::Solid), ("dashed", Stroke::Dashed), ("dotted", Stroke::Dotted), ("double", Stroke::Double),
        ("groove", Stroke::Groove), ("ridge", Stroke::Ridge), ("inset", Stroke::Inset), ("outset", Stroke::Outset),
    ];

    fn read(text: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(name, _)| text.eq_ignore_ascii_case(name)).map(|(_, one)| *one)
    }

    fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, one)| *one == self).map_or("none", |(name, _)| name)
    }
}

/// Uma linha à volta da caixa, por fora, que não ocupa lugar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub width: f32,
    pub line: Stroke,
    /// Nada é a cor das letras.
    pub color: Option<Color>,
    /// A que distância fica da caixa.
    pub away: f32,
}

/// O que se pinta no fundo de uma caixa, por cima da cor.
#[derive(Clone, Debug, PartialEq)]
pub enum Art {
    /// Uma imagem: a folha de estilo que a pediu, e o que lá está escrito.
    Link { from: Rc<str>, link: Rc<str> },
    Gradient(Rc<Gradient>),
}

/// Até onde vai uma coisa numa caixa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Border,
    Padding,
    Content,
    /// Só onde estão as letras.
    Text,
}

impl Edge {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "border-box" => Edge::Border,
            "padding-box" => Edge::Padding,
            "content-box" => Edge::Content,
            "text" => Edge::Text,
            _ => return None,
        })
    }
}

/// O que faz uma imagem de fundo quando não chega para um dos lados.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repeat {
    Once,
    Again,
    /// Só cabem inteiras, com o que sobra dividido entre elas.
    Space,
    /// Muda de tamanho para caberem inteiras.
    Round,
}

/// Como uma imagem se espalha pelo fundo.
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    /// `Fill` se só valerem as medidas de `size`.
    pub fit: Fit,
    pub size: [Length; 2],
    /// Onde encosta, na largura e na altura.
    pub at: [Length; 2],
    pub repeats: [Repeat; 2],
    /// Onde começa, e até onde se vê.
    pub origin: Edge,
    pub clip: Edge,
    /// Fica no mesmo sítio da janela quando a página desliza.
    pub is_fixed: bool,
}

/// Uma das coisas que estão no fundo de uma caixa.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub art: Art,
    pub way: Spread,
}

/// Tudo o que as folhas de estilo dizem do fundo, menos a cor. Cada lista pode ter menos do que
/// as imagens, e nesse caso começa outra vez.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Backs {
    arts: Vec<Option<Art>>,
    at: Vec<[Length; 2]>,
    sizes: Vec<(Fit, [Length; 2])>,
    repeats: Vec<[Repeat; 2]>,
    origins: Vec<Edge>,
    clips: Vec<Edge>,
    fixed: Vec<bool>,
}

impl Backs {
    /// O que `background` deixa quando só diz a cor.
    fn plain() -> Self {
        let usual = Spread::USUAL;
        Backs {
            arts: [None].into(),
            at: [usual.at].into(),
            sizes: [(usual.fit, usual.size)].into(),
            repeats: [usual.repeats].into(),
            origins: [usual.origin].into(),
            clips: [usual.clip].into(),
            fixed: [false].into(),
        }
    }

    /// Por ordem: a primeira é a que fica por cima.
    pub fn layers(&self) -> Vec<Layer> {
        fn turn<T: Clone>(all: &[T], at: usize, usual: T) -> T {
            if all.is_empty() { usual } else { all[at % all.len()].clone() }
        }
        let one = |(at, art): (usize, &Option<Art>)| {
            let usual = Spread::USUAL;
            let (fit, size) = turn(&self.sizes, at, (usual.fit, usual.size));
            let way = Spread {
                fit,
                size,
                at: turn(&self.at, at, usual.at),
                repeats: turn(&self.repeats, at, usual.repeats),
                origin: turn(&self.origins, at, usual.origin),
                clip: turn(&self.clips, at, usual.clip),
                is_fixed: turn(&self.fixed, at, false),
            };
            Some(Layer { art: art.clone()?, way })
        };
        self.arts.iter().enumerate().filter_map(one).collect()
    }

    /// Até onde vai a cor do fundo: o mesmo que a imagem de baixo.
    pub fn clip(&self) -> Edge {
        match self.arts.len().max(1) {
            _ if self.clips.is_empty() => Edge::Border,
            count => self.clips[(count - 1) % self.clips.len()],
        }
    }

    /// Este, mas com os sítios e os tamanhos a `part` do caminho entre outros dois.
    pub fn moved(&self, from: &Self, to: &Self, part: f32) -> Self {
        fn mix<T: Clone>(from: &[T], to: &[T], usual: &T, mix: impl Fn(&T, &T) -> T) -> Vec<T> {
            let of = |all: &[T], at: usize| if all.is_empty() { usual.clone() } else { all[at % all.len()].clone() };
            (0..from.len().max(to.len())).map(|at| mix(&of(from, at), &of(to, at))).collect()
        }
        let usual = Spread::USUAL;
        let both = |a: &[Length; 2], b: &[Length; 2]| [0, 1].map(|side| a[side].between(&b[side], part));
        let sizes = |a: &(Fit, [Length; 2]), b: &(Fit, [Length; 2])| (if part < 0.5 { a.0 } else { b.0 }, both(&a.1, &b.1));
        Backs { at: mix(&from.at, &to.at, &usual.at, both), sizes: mix(&from.sizes, &to.sizes, &(usual.fit, usual.size), sizes), ..self.clone() }
    }

    /// Tudo o que `background` pode dizer, e a cor.
    fn read(value: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<(Self, Color)> {
        Self::read_from(Spread::USUAL.origin, value, units, base, current)
    }

    /// O mesmo para uma máscara, que não tem cor e começa na borda.
    pub fn read_mask(value: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<Self> {
        Self::read_from(Edge::Border, value, units, base, current).filter(|(_, paper)| *paper == CLEAR).map(|(own, _)| own)
    }

    pub fn has_art(&self) -> bool {
        self.arts.iter().any(Option::is_some)
    }

    /// As camadas de uma máscara, e o número de cada uma.
    pub fn mask_layers(&self) -> Vec<(usize, Layer)> {
        let own = if self.origins.is_empty() { Backs { origins: [Edge::Border].into(), ..self.clone() } } else { self.clone() };
        let numbers = self.arts.iter().enumerate().filter(|(_, art)| art.is_some()).map(|(at, _)| at);
        numbers.zip(own.layers()).collect()
    }

    fn read_from(origin: Edge, value: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<(Self, Color)> {
        let (mut own, mut paper) = (Backs::default(), CLEAR);
        let layers = parts(value, b',');
        let count = layers.len();
        for (number, layer) in layers.into_iter().enumerate() {
            // A barra pode vir colada às medidas.
            let layer = split_bar(layer);
            let usual = Spread::USUAL;
            let (mut at, mut size, mut repeats, mut boxes) = (Vec::new(), None::<Vec<&str>>, Vec::new(), Vec::new());
            let (mut picture, mut is_fixed) = (None, false);
            for word in words(&layer) {
                if word == "/" {
                    size = Some(Vec::new());
                } else if let Some(one) = art(word, units, base, current) {
                    if picture.replace(one).is_some() {
                        return None;
                    }
                } else if let Some(edge) = Edge::read(word) {
                    boxes.push(edge);
                } else if let Some(dye) = color(word, current) {
                    if number + 1 != count {
                        return None;
                    }
                    paper = dye;
                } else if Spread::repeats(word).is_some() {
                    repeats.push(word);
                } else if matches!(word, "scroll" | "local" | "fixed") {
                    is_fixed = word == "fixed";
                } else {
                    size.as_mut().filter(|size| size.len() < 2).unwrap_or(&mut at).push(word);
                }
            }
            own.arts.push(picture.flatten());
            own.at.push(if at.is_empty() { usual.at } else { Spread::place(&at.join(" "), units)? });
            own.sizes.push(match size {
                Some(size) => Spread::sizes(&size.join(" "), units)?,
                None => (usual.fit, usual.size),
            });
            own.repeats.push(if repeats.is_empty() { usual.repeats } else { Spread::repeats(&repeats.join(" "))? });
            own.origins.push(boxes.iter().copied().find(|edge| *edge != Edge::Text).unwrap_or(origin));
            own.clips.push(boxes.last().copied().unwrap_or(usual.clip));
            own.fixed.push(is_fixed);
        }
        Some((own, paper))
    }

    /// Uma das partes de `background`, sozinha.
    pub fn set(&mut self, name: &str, value: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<()> {
        fn each<T>(value: &str, read: impl FnMut(&str) -> Option<T>) -> Option<Vec<T>> {
            parts(value, b',').into_iter().map(read).collect::<Option<Vec<_>>>().filter(|all| !all.is_empty())
        }
        match name {
            "background-image" => self.arts = each(value, |one| art(one, units, base, current))?,
            "background-position" => self.at = each(value, |one| Spread::place(one, units))?,
            "background-position-x" | "background-position-y" => {
                let axis = usize::from(name.ends_with('y'));
                let sides = ["left", "right", "top", "bottom"];
                let read = |one: &str| {
                    // Cada nome destes tem os seus dois lados.
                    let is_other = words(one).iter().any(|word| sides.iter().position(|side| side == word).is_some_and(|at| at / 2 != axis));
                    let text = if axis == 1 && !words(one).iter().any(|word| sides.contains(word)) { format!("center {one}") } else { one.to_string() };
                    Some(Spread::place(&text, units).filter(|_| !is_other)?[axis].clone())
                };
                let new = each(value, read)?;
                let old = core::mem::take(&mut self.at);
                self.at = (0..new.len().max(old.len())).map(|at| {
                    let mut one = if old.is_empty() { Spread::USUAL.at } else { old[at % old.len()].clone() };
                    one[axis] = new[at % new.len()].clone();
                    one
                }).collect();
            }
            "background-size" => self.sizes = each(value, |one| Spread::sizes(one, units))?,
            "background-repeat" => self.repeats = each(value, Spread::repeats)?,
            "background-origin" => self.origins = each(value, |one| Edge::read(one).filter(|edge| *edge != Edge::Text))?,
            "background-clip" => self.clips = each(value, Edge::read)?,
            "background-attachment" => self.fixed = each(value, |one| matches!(one, "scroll" | "local" | "fixed").then_some(one == "fixed"))?,
            _ => return None,
        }
        Some(())
    }
}

/// Uma imagem ou um degradê. `Some(None)` é `none`.
fn art(text: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<Option<Art>> {
    if text == "none" {
        return Some(None);
    }
    if let Some(link) = url(text) {
        return Some(Some(Art::Link { from: base.clone(), link: link.into() }));
    }
    match function(text)? {
        // De várias, a primeira serve.
        ("image-set" | "-webkit-image-set", inside) => {
            let first = *words(parts(inside, b',').first()?).first()?;
            match quoted(first) {
                Some(link) => Some(Some(Art::Link { from: base.clone(), link: link.as_str().into() })),
                None => art(first, units, base, current),
            }
        }
        _ => Gradient::read(text, current, units).map(|gradient| Some(Art::Gradient(Rc::new(gradient)))),
    }
}

/// Põe espaços à volta da barra que separa o sítio do tamanho, se ela estiver fora de parênteses.
fn split_bar(text: &str) -> String {
    let (mut out, mut depth, mut quote) = (String::with_capacity(text.len() + 2), 0, None);
    for letter in text.chars() {
        match letter {
            '"' | '\'' if quote.is_none() => quote = Some(letter),
            _ if quote == Some(letter) => quote = None,
            '(' if quote.is_none() => depth += 1,
            ')' if quote.is_none() => depth -= 1,
            '/' if quote.is_none() && depth == 0 => {
                out.push_str(" / ");
                continue;
            }
            _ => {}
        }
        out.push(letter);
    }
    out
}

impl Spread {
    pub const USUAL: Self = Spread {
        fit: Fit::Fill,
        size: [Length::Auto, Length::Auto],
        at: [Length::ZERO, Length::ZERO],
        repeats: [Repeat::Again; 2],
        origin: Edge::Padding,
        clip: Edge::Border,
        is_fixed: false,
    };

    /// Uma palavra de `background-position`, `background-size` ou `background-repeat`.
    pub fn place(value: &str, units: &Units) -> Option<[Length; 2]> {
        let half = Length::Sum(0.0, 0.5);
        let (mut at, mut next) = ([half.clone(), half], 0);
        let mut last = None;
        for word in words(value).into_iter().take(4) {
            let (axis, length) = match word {
                "left" => (0, Length::ZERO),
                "right" => (0, Length::Sum(0.0, 1.0)),
                "top" => (1, Length::ZERO),
                "bottom" => (1, Length::Sum(0.0, 1.0)),
                "center" => (next.min(1), Length::Sum(0.0, 0.5)),
                _ => {
                    let own = length(word, units).filter(|length| matches!(length, Length::Sum(..)))?;
                    // `right 10px` conta a partir da ponta.
                    if let (Some((axis, Length::Sum(_, side))), Length::Sum(points, part)) = (last.take(), &own) {
                        at[axis] = if side > 0.0 { Length::Sum(-points, 1.0 - part) } else { own };
                        continue;
                    }
                    (next.min(1), own)
                }
            };
            let is_word = matches!(word, "left" | "right" | "top" | "bottom");
            at[axis] = length.clone();
            last = is_word.then_some((axis, length));
            next = if axis == 0 { 1 } else { next + 1 };
        }
        Some(at)
    }

    fn sizes(value: &str, units: &Units) -> Option<(Fit, [Length; 2])> {
        match value {
            "cover" => return Some((Fit::Cover, [Length::Auto, Length::Auto])),
            "contain" => return Some((Fit::Contain, [Length::Auto, Length::Auto])),
            _ => {}
        }
        let read = |word: &str| length(word, units).filter(|_| !word.starts_with('-')).filter(|length| matches!(length, Length::Auto | Length::Sum(..) | Length::Pick(..)));
        let all = words(value).into_iter().map(read).collect::<Option<Vec<_>>>().filter(|all| all.len() < 3)?;
        Some((Fit::Fill, [all.first()?.clone(), all.get(1).cloned().unwrap_or(Length::Auto)]))
    }

    fn repeats(text: &str) -> Option<[Repeat; 2]> {
        let one = |word: &str| match word {
            "repeat" => Some(Repeat::Again),
            "space" => Some(Repeat::Space),
            "round" => Some(Repeat::Round),
            "no-repeat" => Some(Repeat::Once),
            _ => None,
        };
        match words(text)[..] {
            ["repeat-x"] => Some([Repeat::Again, Repeat::Once]),
            ["repeat-y"] => Some([Repeat::Once, Repeat::Again]),
            [both] => Some([one(both)?; 2]),
            [across, down] => Some([one(across)?, one(down)?]),
            _ => None,
        }
    }
}

pub type Names = Rc<Vars>;

/// As variáveis que valem num nó: as muitas de fora, partilhadas, e o que mudou desde então.
/// Assim um nó que diz uma não copia as centenas do tema.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vars {
    base: Rc<BTreeMap<Rc<str>, Rc<str>>>,
    /// Nada é uma que deixou de valer.
    over: BTreeMap<Rc<str>, Option<Rc<str>>>,
}

impl Vars {
    pub fn new(all: BTreeMap<Rc<str>, Rc<str>>) -> Self {
        Self { base: Rc::new(all), over: BTreeMap::new() }
    }

    pub fn get(&self, name: &str) -> Option<&Rc<str>> {
        match self.over.get(name) {
            Some(value) => value.as_ref(),
            None => self.base.get(name),
        }
    }

    pub fn set(&mut self, name: &str, value: Option<&str>) {
        self.over.insert(name.into(), value.map(Rc::from));
    }

    /// Quando as novas já são muitas, passam a ser das partilhadas.
    pub fn pack(&mut self) {
        if self.over.len() <= 64.max(self.base.len() / 4) {
            return;
        }
        let mut all = (*self.base).clone();
        for (name, value) in core::mem::take(&mut self.over) {
            match value {
                Some(value) => _ = all.insert(name, value),
                None => _ = all.remove(&name),
            }
        }
        self.base = Rc::new(all);
    }
}

/// O que passa para o que está dentro.
/// Com que se pinta uma forma de um desenho.
#[derive(Clone, Debug, PartialEq)]
pub enum Ink {
    None,
    Color(Color),
    /// A cor das letras.
    Current,
    /// Algo que está noutro sítio do desenho, e o que usar se não estiver.
    Link(Rc<str>, Option<Color>),
}

/// Como se pintam as formas de um desenho. O que ninguém disse fica por dizer, porque uma forma
/// pode ser usada noutro sítio, e aí segue o que lá está.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pen {
    pub fill: Option<Ink>,
    pub stroke: Option<Ink>,
    pub width: Option<f32>,
    pub cap: Option<Cap>,
    pub join: Option<Join>,
    pub miter: Option<f32>,
    pub is_even_odd: Option<bool>,
    pub fill_alpha: Option<f32>,
    pub stroke_alpha: Option<f32>,
    pub dashes: Option<Rc<[f32]>>,
    pub dash_start: Option<f32>,
    /// A cor de um passo de uma mudança de cor.
    pub stop: Option<Ink>,
    pub stop_alpha: Option<f32>,
}

impl Pen {
    /// A ponta com que se faz o contorno.
    pub fn nib(&self) -> Nib {
        let usual = Nib::default();
        Nib { cap: self.cap.unwrap_or(usual.cap), join: self.join.unwrap_or(usual.join), miter: self.miter.unwrap_or(usual.miter) }
    }

    /// O que esta diz, e o resto como na de fora.
    pub fn over(&self, outer: &Pen) -> Pen {
        Pen {
            fill: self.fill.clone().or_else(|| outer.fill.clone()),
            stroke: self.stroke.clone().or_else(|| outer.stroke.clone()),
            width: self.width.or(outer.width),
            cap: self.cap.or(outer.cap),
            join: self.join.or(outer.join),
            miter: self.miter.or(outer.miter),
            is_even_odd: self.is_even_odd.or(outer.is_even_odd),
            fill_alpha: self.fill_alpha.or(outer.fill_alpha),
            stroke_alpha: self.stroke_alpha.or(outer.stroke_alpha),
            dashes: self.dashes.clone().or_else(|| outer.dashes.clone()),
            dash_start: self.dash_start.or(outer.dash_start),
            stop: None,
            stop_alpha: None,
        }
    }

    /// Nada se não for daqui, ou se não se perceber.
    fn set(&mut self, name: &str, value: &str, current: Color) -> Option<()> {
        let size = || plain(value.trim_end_matches("px")).filter(|size| size.is_finite());
        let part = || plain(value).map(|part| part.clamp(0.0, 1.0));
        let ink = || {
            Some(match value {
                "none" | "transparent" | "context-fill" | "context-stroke" => Ink::None,
                _ if value.eq_ignore_ascii_case("currentcolor") => Ink::Current,
                _ if value.starts_with("url(") => {
                    let end = value.find(')')? + 1;
                    Ink::Link(url(&value[..end])?.into(), values::color(value[end..].trim(), current))
                }
                _ => Ink::Color(values::color(value, current)?),
            })
        };
        match name {
            "fill" => self.fill = Some(ink()?),
            "stroke" => self.stroke = Some(ink()?),
            "stop-color" => self.stop = Some(ink()?),
            "stroke-width" => self.width = Some(size()?.max(0.0)),
            "stroke-miterlimit" => self.miter = Some(size()?),
            "stroke-dashoffset" => self.dash_start = Some(size()?),
            "fill-opacity" => self.fill_alpha = Some(part()?),
            "stroke-opacity" => self.stroke_alpha = Some(part()?),
            "stop-opacity" => self.stop_alpha = Some(part()?),
            "fill-rule" => self.is_even_odd = Some(value == "evenodd"),
            "stroke-linecap" => {
                self.cap = Some(match value {
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => Cap::Flat,
                })
            }
            "stroke-linejoin" => {
                self.join = Some(match value {
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => Join::Miter,
                })
            }
            "stroke-dasharray" => self.dashes = Some(value.split([',', ' ']).filter_map(|part| plain(part.trim_end_matches("px"))).collect()),
            _ => return None,
        }
        Some(())
    }
}

/// Se isto diz como se pintam os desenhos.
pub fn is_pen(name: &str) -> bool {
    name == "fill" || name == "stroke" || ["fill-", "stroke-", "stop-"].iter().any(|start| name.starts_with(start))
}

/// Como se vê o rato por cima.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cursor {
    /// O traço por cima do texto, e a seta no resto.
    Auto,
    Arrow,
    Hand,
    Beam,
}

/// Um ângulo, em graus. Sem unidade só pode ser zero.
pub fn degrees(text: &str) -> Option<f32> {
    let units = [("deg", 1.0), ("grad", 0.9), ("rad", 180.0 / core::f32::consts::PI), ("turn", 360.0)];
    if plain(text) == Some(0.0) {
        return Some(0.0);
    }
    units.iter().find_map(|(unit, size)| Some(text.strip_suffix(unit)?.trim().parse::<f32>().ok()? * size))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    pub size: f32,
    pub weight: u16,
    pub is_slanted: bool,
    pub color: Color,
    /// A cor das letras, se não for a de `color`: o resto continua com a outra.
    pub ink: Option<Color>,
    /// O `color-scheme` começa por `dark`: o `light-dark()` escolhe o escuro.
    pub is_dark: bool,
    pub align: TextAlign,
    pub tall: Tall,
    /// Os espaços seguidos contam todos, as mudanças de linha também, e o texto dá a volta.
    pub keeps_spaces: bool,
    pub keeps_lines: bool,
    pub wraps: bool,
    /// As palavras partem-se em qualquer letra.
    pub breaks: bool,
    pub case: Case,
    pub mark: Mark,
    pub is_visible: bool,
    pub indent: Length,
    pub is_collapsed: bool,
    pub spacing: (f32, f32),
    pub is_under: bool,
    pub is_struck: bool,
    pub cursor: Cursor,
    pub pen: Rc<Pen>,
    pub names: Names,
    /// As famílias pedidas, tal como a página as escreveu, e as letras que isso deu.
    pub families: Rc<str>,
    pub hand: Rc<Hand>,
    /// Quanto se afastam as letras umas das outras, a mais.
    pub track: f32,
    /// As sombras delas. A primeira fica por cima.
    pub shadows: Rc<[Shadow]>,
    /// As imagens aumentadas mostram os quadrados.
    pub is_blocky: bool,
    /// A cor do que está marcado ou cheio nos campos.
    pub accent: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub letters: Letters,
    pub display: Display,
    pub position: Position,
    pub float: Side,
    pub clear: Side,
    pub margin: [Length; 4],
    pub padding: [Length; 4],
    /// A grossura das bordas, se têm traço e a cor (nada é a das letras).
    pub border: [f32; 4],
    pub lines: [Stroke; 4],
    pub edge: [Option<Color>; 4],
    /// Os cantos: em cima à esquerda, em cima à direita, em baixo à direita, em baixo à esquerda.
    pub radius: [[Length; 2]; 4],
    pub paper: Color,
    /// Nada se a página não disser nada do fundo, além da cor.
    pub backs: Option<Rc<Backs>>,
    /// A primeira fica por cima.
    pub shadows: Rc<[Shadow]>,
    pub outline: Outline,
    /// Largura e altura: a pedida, a menor e a maior.
    pub width: [Length; 3],
    pub height: [Length; 3],
    pub is_border_box: bool,
    /// Por onde se pode partir numa folha de papel.
    pub fold: Fold,
    pub overflow: (Overflow, Overflow),
    /// Como se desliza: ver `scrolls::NO_BAR` e os outros.
    pub scrolling: u8,
    pub inset: [Length; 4],
    pub level: Option<i32>,
    pub opacity: f32,
    /// O que se faz à caixa toda depois de pintada, se a página pedir alguma coisa.
    pub veil: Option<Rc<Veil>>,
    pub is_column: bool,
    pub is_reversed: bool,
    pub wraps_items: bool,
    /// O que sobra ao longo e a toda a largura, e onde fica cada um.
    pub justify: Align,
    pub spread: Align,
    pub items: Align,
    pub own: Align,
    pub justify_items: Align,
    pub justify_own: Align,
    pub grow: f32,
    pub shrink: f32,
    pub basis: Length,
    pub order: i32,
    /// Entre linhas e entre colunas.
    pub gap: [Length; 2],
    pub columns: Rc<[Track]>,
    pub rows: Rc<[Track]>,
    pub other_columns: Option<Track>,
    pub other_rows: Option<Track>,
    pub areas: Rc<[Vec<Rc<str>>]>,
    pub fills_columns: bool,
    /// Linha onde começa, coluna onde começa, linha onde acaba, coluna onde acaba.
    pub place: [Line; 4],
    pub vertical: Level,
    pub ratio: Option<f32>,
    pub content: Option<Rc<str>>,
    /// O que pedem `translate`, `rotate` e `scale`, e depois o que pede `transform`.
    pub moves: [Option<Step>; 3],
    pub turns: Vec<Step>,
    /// À volta de que sítio roda e encolhe.
    pub origin: [Length; 2],
    pub motion: Option<Rc<Motion>>,
    pub fit: Fit,
    /// Cortado até não se ver nada, para só ser lido em voz alta.
    pub is_clipped: bool,
    pub is_under: bool,
    pub is_struck: bool,
    /// Uma folha de estilo da página mexeu-lhe na caixa.
    pub is_dressed: bool,
    /// Um campo sem o aspeto que os campos têm: só o que a página lhe der.
    pub is_bare: bool,
    /// Antes de se soltar do lugar, ia no meio do texto.
    pub was_inline: bool,
}

impl Letters {
    /// A cor com que se escreve.
    pub fn ink(&self) -> Color {
        self.ink.unwrap_or(self.color)
    }

    pub fn new(size: f32, color: Color) -> Self {
        Letters {
            size,
            weight: 400,
            is_slanted: false,
            color,
            ink: None,
            is_dark: false,
            align: TextAlign::Start,
            tall: Tall::Normal,
            keeps_spaces: false,
            keeps_lines: false,
            wraps: true,
            breaks: false,
            case: Case::Same,
            mark: Mark::Dot,
            is_visible: true,
            indent: Length::ZERO,
            is_collapsed: false,
            spacing: (0.0, 0.0),
            is_under: false,
            is_struck: false,
            cursor: Cursor::Auto,
            pen: Rc::default(),
            names: Names::default(),
            families: "".into(),
            hand: Rc::default(),
            track: 0.0,
            shadows: Rc::from([]),
            is_blocky: false,
            accent: None,
        }
    }

    pub fn set(&self) -> Set {
        Set { hand: self.hand.clone(), size: self.size, track: self.track }
    }

    /// Quanto mede um texto escrito com estas letras.
    pub fn width(&self, text: &str) -> f32 {
        self.hand.line(text, self.size, self.track).width
    }

    /// Quantas letras do texto cabem neste espaço.
    pub fn fitting(&self, text: &str, room: f32) -> usize {
        let set = self.set();
        let (mut low, mut high) = (0, text.chars().count());
        while low < high {
            let middle = (low + high).div_ceil(2);
            if set.reach(text, middle) <= room { low = middle } else { high = middle - 1 }
        }
        low
    }

    /// Quanto sobem e descem as letras a partir da linha onde assentam.
    pub fn heights(&self) -> (f32, f32) {
        let (above, below, _) = self.set().heights();
        (above, below)
    }

    /// Quanto mede uma linha destas letras.
    pub fn line(&self) -> f32 {
        match self.tall {
            Tall::Normal => {
                let (above, below, gap) = self.set().heights();
                above + below + gap
            }
            Tall::Times(times) => self.size * times,
            Tall::Points(points) => points,
        }
    }
}

const NONE: Length = Length::ZERO;
const AUTO: Length = Length::Auto;

impl Look {
    /// O de uma etiqueta de que ninguém disse nada, dentro de outra com estas letras.
    pub fn new(letters: &Letters) -> Self {
        Look {
            letters: letters.clone(),
            display: Display::Inline,
            position: Position::Static,
            float: Side::None,
            clear: Side::None,
            margin: [NONE; 4],
            padding: [NONE; 4],
            border: [3.0; 4],
            lines: [Stroke::None; 4],
            edge: [None; 4],
            radius: [const { [NONE; 2] }; 4],
            paper: CLEAR,
            backs: None,
            shadows: Rc::from([]),
            outline: Outline { width: 3.0, line: Stroke::None, color: None, away: 0.0 },
            width: [AUTO; 3],
            height: [AUTO; 3],
            is_border_box: false,
            fold: Fold::default(),
            overflow: (Overflow::Visible, Overflow::Visible),
            scrolling: 0,
            inset: [AUTO; 4],
            level: None,
            opacity: 1.0,
            veil: None,
            is_column: false,
            is_reversed: false,
            wraps_items: false,
            justify: Align::Normal,
            spread: Align::Normal,
            items: Align::Normal,
            own: Align::Normal,
            justify_items: Align::Normal,
            justify_own: Align::Normal,
            grow: 0.0,
            shrink: 1.0,
            basis: Length::Auto,
            order: 0,
            gap: [AUTO; 2],
            columns: Rc::new([]),
            rows: Rc::new([]),
            other_columns: None,
            other_rows: None,
            areas: Rc::new([]),
            fills_columns: false,
            place: [Line::Auto, Line::Auto, Line::Auto, Line::Auto],
            vertical: Level::Baseline,
            ratio: None,
            content: None,
            moves: [None, None, None],
            turns: Vec::new(),
            origin: [Length::Sum(0.0, 0.5), Length::Sum(0.0, 0.5)],
            motion: None,
            fit: Fit::Fill,
            is_clipped: false,
            is_under: false,
            is_struck: false,
            is_dressed: false,
            is_bare: false,
            was_inline: false,
        }
    }

    /// Quanto sai do sítio e para onde vai cada ponto, com tudo o que a página pediu.
    fn turned(&self) -> ([Length; 2], Matrix) {
        turn::sum(self.moves.iter().flatten().chain(&self.turns))
    }

    /// Quanto sai do sítio, se medir isto.
    pub fn shift(&self, (w, h): (i32, i32)) -> (i32, i32) {
        if !self.is_turned() {
            return (0, 0);
        }
        let ([x, y], _) = self.turned();
        (super::dots(x.or_zero(w as f32)), super::dots(y.or_zero(h as f32)))
    }

    /// Para onde vai cada ponto, se rodar ou mudar de tamanho.
    pub fn bend(&self) -> Option<Matrix> {
        Some(self.turned().1).filter(|matrix| self.is_turned() && *matrix != turn::STRAIGHT)
    }

    /// Para onde vai cada ponto, se for precisa uma folha à parte: para a rodar, ou para se fazer
    /// alguma coisa a tudo o que lá está de uma vez.
    pub fn warp(&self) -> Option<Matrix> {
        self.bend().or_else(|| self.is_group().then_some(turn::STRAIGHT)).filter(|[a, b, c, d]| (a * d - b * c).abs() > 1e-4)
    }

    /// O que está lá dentro pinta-se como se fosse uma coisa só.
    pub fn is_group(&self) -> bool {
        self.opacity > 0.0 && self.opacity < 1.0 || self.veil.is_some()
    }

    /// Mudou só o que se faz à folha depois de pintada desde `old`?
    pub fn is_only_warped(&self, old: &Look) -> bool {
        let mask = |look: &Look| look.veil.as_ref().and_then(|veil| veil.mask.clone());
        self.warp().and(old.warp()).is_some() && self.opacity > 0.0 && old.opacity > 0.0 && self.is_holder() == old.is_holder() && mask(self) == mask(old)
            && self.turned().0 == old.turned().0 && *old == Look { moves: old.moves.clone(), turns: old.turns.clone(), opacity: old.opacity, veil: old.veil.clone(), ..self.clone() }
    }

    /// Segura o que lá dentro estaria preso à janela.
    pub fn is_holder(&self) -> bool {
        self.is_turned() || self.veil.as_ref().is_some_and(|veil| veil.filters.is_some() || veil.glass.is_some())
    }

    /// A página mexeu-lhe com `transform` ou parecidos.
    pub fn is_turned(&self) -> bool {
        !self.turns.is_empty() || self.moves.iter().any(Option::is_some)
    }

    /// O que se pinta por cima da cor do fundo. A primeira fica por cima.
    pub fn layers(&self) -> Vec<Layer> {
        self.backs.as_ref().map_or(Vec::new(), |backs| backs.layers())
    }

    /// As letras é que levam o fundo, ou uma parte dele.
    pub fn is_for_letters(&self) -> bool {
        self.backs.is_some() && (self.paper_edge() == Edge::Text || self.layers().iter().any(|layer| layer.way.clip == Edge::Text))
    }

    /// Até onde vai a cor do fundo.
    pub fn paper_edge(&self) -> Edge {
        self.backs.as_ref().map_or(Edge::Border, |backs| backs.clip())
    }

    /// A cor que o fundo tem mesmo.
    pub fn fill(&self) -> Color {
        // Uma sombra por dentro muito grossa enche a caixa: é uma maneira de lhe pintar o fundo.
        let tinge = self.shadows.iter().find(|shadow| shadow.is_inside && shadow.spread > 100.0).map_or(CLEAR, |shadow| shadow.color);
        match (tinge >> 24, self.paper >> 24) {
            (0, _) => self.paper,
            (255, _) | (_, 0) => tinge,
            (alpha, _) => super::values::mix(tinge | 0xff00_0000, self.paper, alpha as f32 / 255.0),
        }
    }

    /// Os cantos numa caixa deste tamanho.
    pub fn corners(&self, (width, height): (i32, i32)) -> [[f32; 2]; 4] {
        [0, 1, 2, 3].map(|corner| {
            let [across, down] = &self.radius[corner];
            [across.or_zero(width as f32).max(0.0), down.or_zero(height as f32).max(0.0)]
        })
    }

    pub fn is_round(&self) -> bool {
        self.radius.iter().flatten().any(|size| *size != Length::ZERO)
    }

    /// A grossura de uma borda que se vê.
    pub fn edge(&self, side: usize) -> f32 {
        if self.lines[side] != Stroke::None { self.border[side] } else { 0.0 }
    }

    pub fn edge_color(&self, side: usize) -> Color {
        self.edge[side].unwrap_or(self.letters.color)
    }

    pub fn is_away(&self) -> bool {
        matches!(self.position, Position::Absolute | Position::Fixed)
    }

    /// Acerta o que só se sabe depois de lidas todas as regras.
    pub fn finish(&mut self, parent: Option<&Look>) {
        if self.is_away() {
            self.float = Side::None;
        }
        let is_piece = parent.is_some_and(|parent| matches!(parent.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid));
        if is_piece {
            self.float = Side::None;
        }
        if (self.is_away() || self.float != Side::None || is_piece) && !matches!(self.display, Display::None | Display::Contents) {
            self.was_inline |= self.display.is_inline();
            self.display = self.display.as_block();
        }
        // Os riscos passam para dentro, menos para o que está à parte.
        let is_apart = self.is_away() || self.float != Side::None || !matches!(self.display, Display::Inline) && self.display.is_inline();
        let from = parent.map(|parent| &parent.letters).filter(|_| !is_apart);
        self.letters.is_under = self.is_under || from.is_some_and(|letters| letters.is_under);
        self.letters.is_struck = self.is_struck || from.is_some_and(|letters| letters.is_struck);
    }
}

/// Os quatro lados de um valor como `1px 2px`: cima, direita, baixo, esquerda.
pub fn sides<T: Clone>(all: &[T]) -> Option<[T; 4]> {
    let at = |at: usize| all[at].clone();
    Some(match all.len() {
        1 => [at(0), at(0), at(0), at(0)],
        2 => [at(0), at(1), at(0), at(1)],
        3 => [at(0), at(1), at(2), at(1)],
        4 => [at(0), at(1), at(2), at(3)],
        _ => return None,
    })
}

fn align(text: &str) -> Option<Align> {
    let word = text.trim_start_matches("safe ").trim_start_matches("unsafe ").trim_start_matches("first ").trim_start_matches("last ");
    Some(match word {
        "normal" | "auto" => Align::Normal,
        "start" | "flex-start" | "self-start" | "left" => Align::Start,
        "center" => Align::Center,
        "end" | "flex-end" | "self-end" | "right" => Align::End,
        "stretch" => Align::Stretch,
        "baseline" => Align::Baseline,
        "space-between" => Align::Between,
        "space-around" => Align::Around,
        "space-evenly" => Align::Evenly,
        _ => return None,
    })
}

/// `alinhamento de um lado / do outro`, ou um para os dois.
fn aligns(text: &str) -> Option<(Align, Align)> {
    match words(text)[..] {
        [both] => Some((align(both)?, align(both)?)),
        [one, other] => Some((align(one)?, align(other)?)),
        _ => None,
    }
}

fn thickness(text: &str, units: &Units) -> Option<f32> {
    match text {
        "thin" => Some(units.zoom),
        "medium" => Some(3.0 * units.zoom),
        "thick" => Some(5.0 * units.zoom),
        _ => length(text, units)?.of(None).filter(|width| *width >= 0.0),
    }
}

/// O que diz `border` ou `outline`: a grossura, o traço e a cor.
fn stroke(value: &str, units: &Units, current: Color) -> Option<(f32, Stroke, Option<Color>)> {
    let (mut width, mut line, mut dye) = (None, None, None);
    for word in words(value) {
        if let Some(one) = Stroke::read(word).filter(|_| line.is_none()) {
            line = Some(one);
        } else if let Some(one) = thickness(word, units).filter(|_| width.is_none()) {
            width = Some(one);
        } else if dye.is_none() {
            dye = Some(if word.eq_ignore_ascii_case("currentcolor") { None } else { Some(color(word, current)?) });
        } else {
            return None;
        }
    }
    Some((width.unwrap_or(3.0 * units.zoom), line.unwrap_or_default(), dye.flatten()))
}

/// Os quatro cantos. Depois da barra vêm as alturas, se não forem iguais às larguras.
pub fn radii(value: &str, units: &Units) -> Option<[[Length; 2]; 4]> {
    let four = |text: &str| -> Option<[Length; 4]> { sides(&words(text).into_iter().map(|word| length(word, units)).collect::<Option<Vec<_>>>()?) };
    let (across, down) = value.split_once('/').unwrap_or((value, value));
    let (across, down) = (four(across)?, four(down)?);
    Some([0, 1, 2, 3].map(|corner| [across[corner].clone(), down[corner].clone()]))
}

/// As sombras de uma caixa, ou as de um texto, que não se podem alargar nem são por dentro.
pub fn shadows(value: &str, units: &Units, current: Color, is_text: bool) -> Option<Rc<[Shadow]>> {
    if value.eq_ignore_ascii_case("none") {
        return Some(Rc::from([]));
    }
    let one = |layer: &str| {
        let (mut numbers, mut dye, mut is_inside) = (Vec::new(), None, false);
        for word in words(layer) {
            if word.eq_ignore_ascii_case("inset") && !is_text && !is_inside {
                is_inside = true;
            } else if let Some(number) = length(word, units).and_then(|length| length.of(None)) {
                numbers.push(number);
            } else if dye.replace(color(word, current)?).is_some() {
                return None;
            }
        }
        // Mais longe do que isto não se vê, e as contas deixavam de caber.
        let at = |at: usize| numbers.get(at).map_or(0.0, |number| number.clamp(-1e5, 1e5));
        let is_good = (2..=if is_text { 3 } else { 4 }).contains(&numbers.len()) && at(2) >= 0.0;
        is_good.then(|| Shadow { is_inside, x: at(0), y: at(1), blur: at(2), spread: at(3), color: dye.unwrap_or(current) })
    };
    parts(value, b',').into_iter().map(one).collect::<Option<Vec<_>>>().map(Rc::from)
}

impl Look {
    fn mark_scrolling(&mut self, what: u8, is_on: bool) {
        self.scrolling = if is_on { self.scrolling | what } else { self.scrolling & !what };
    }
}

fn overflow(text: &str) -> Option<Overflow> {
    Some(match text {
        "visible" => Overflow::Visible,
        "hidden" | "clip" => Overflow::Hidden,
        "auto" | "scroll" | "overlay" => Overflow::Scroll,
        _ => return None,
    })
}

fn line(text: &str) -> Option<Line> {
    let words = words(text);
    let number = words.iter().find_map(|word| word.parse::<i32>().ok()).map(|number| number.clamp(-1000, 1000));
    if words.contains(&"span") {
        return Some(Line::Span(number.unwrap_or(1).max(1)));
    }
    Some(match (words.first()?, number) {
        (&"auto", _) => Line::Auto,
        (_, Some(number)) => Line::At(number),
        (name, None) => Line::Name((*name).into()),
    })
}

/// As colunas de uma grelha, sem os nomes das linhas.
fn tracks(text: &str, units: &Units, depth: usize) -> Option<Vec<Track>> {
    const MOST: usize = 200;
    if matches!(text, "none" | "auto" | "subgrid" | "masonry") && depth == 0 {
        return Some(if text == "auto" { Vec::from([Track::Fixed(Length::Auto)]) } else { Vec::new() });
    }
    let mut found = Vec::new();
    for word in words(text) {
        if word.starts_with('[') {
            continue;
        }
        match function(word) {
            Some(("repeat", inside)) if depth < 2 => {
                let (count, inside) = inside.split_once(',')?;
                let all = tracks(inside.trim(), units, depth + 1)?;
                match count.trim() {
                    "auto-fill" => found.push(Track::Repeat(false, all.into())),
                    "auto-fit" => found.push(Track::Repeat(true, all.into())),
                    count => {
                        let count = plain(count)? as usize;
                        (0..count.min(MOST / all.len().max(1))).for_each(|_| found.extend(all.iter().cloned()));
                    }
                }
            }
            _ => found.push(track(word, units)?),
        }
        if found.len() > MOST {
            return None;
        }
    }
    Some(found)
}

fn track(text: &str, units: &Units) -> Option<Track> {
    let share = |text: &str| text.strip_suffix("fr").and_then(|number| number.trim().parse::<f32>().ok()).filter(|share| *share >= 0.0);
    if let Some(share) = share(text) {
        return Some(Track::Share(share));
    }
    match function(text) {
        Some(("minmax", inside)) => {
            let [least, most] = parts(inside, b',')[..] else { return None };
            let least = length(least, units)?;
            Some(match share(most) {
                Some(share) => Track::Least(least, share),
                None => Track::Between(least, length(most, units)?),
            })
        }
        Some(("fit-content", inside)) => Some(Track::Between(Length::Auto, length(inside, units)?)),
        _ => length(text, units).map(Track::Fixed),
    }
}

/// Em volta do nome de um atributo, dentro de `content`.
pub const ATTRIBUTE: char = '\u{1}';

/// O texto entre aspas de `content`, com as barras já lidas.
pub fn quoted(text: &str) -> Option<String> {
    let quote = text.chars().next().filter(|letter| matches!(letter, '"' | '\''))?;
    let inside = text.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::new();
    let mut letters = inside.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        let mut code = 0u32;
        let mut count = 0;
        while let Some(digit) = letters.peek().and_then(|letter| letter.to_digit(16)).filter(|_| count < 6) {
            code = code * 16 + digit;
            count += 1;
            letters.next();
        }
        if count == 0 {
            out.extend(letters.next().filter(|letter| *letter != '\n'));
        } else {
            out.extend(char::from_u32(code));
            letters.next_if(|letter| *letter == ' ');
        }
    }
    Some(out)
}

/// O endereço de `url(...)`.
pub fn url(text: &str) -> Option<&str> {
    let inside = text.strip_prefix("url(")?.strip_suffix(')')?.trim();
    Some(inside.trim_matches(['"', '\'']))
}

/// O número do lado de `margin-top` e companhia.
fn side_of(name: &str) -> Option<usize> {
    Some(match name {
        "top" | "block-start" => 0,
        "right" | "inline-end" => 1,
        "bottom" | "block-end" => 2,
        "left" | "inline-start" => 3,
        _ => return None,
    })
}

impl Look {
    /// Faz o que uma regra pede. Nada se não a perceber: como nos outros, é como se lá não
    /// estivesse.
    pub fn set(&mut self, name: &str, value: &str, units: &Units, base: &Rc<str>) -> Option<()> {
        let measure = |text: &str| length(text, units);
        let four = |text: &str| -> Option<[Length; 4]> { sides(&words(text).into_iter().map(measure).collect::<Option<Vec<_>>>()?) };
        let two = |text: &str| -> Option<[Length; 2]> {
            let all = words(text).into_iter().map(measure).collect::<Option<Vec<_>>>()?;
            Some([all.first()?.clone(), all.last()?.clone()])
        };
        let current = self.letters.color;
        let dye = |text: &str| color(text, current);
        match name {
            "color" => self.letters.color = color(value, current)?,
            "-webkit-text-fill-color" => self.letters.ink = if value.eq_ignore_ascii_case("currentcolor") { None } else { Some(dye(value)?) },
            "font-size" => {}
            "font-weight" => {
                self.letters.weight = match value {
                    "normal" => 400,
                    "bold" => 700,
                    "bolder" => if self.letters.weight >= 400 { 700 } else { 400 },
                    "lighter" => if self.letters.weight >= 700 { 400 } else { 100 },
                    _ => plain(value).filter(|weight| (1.0..=1000.0).contains(weight))? as u16,
                }
            }
            "font-style" => self.letters.is_slanted = value.starts_with("italic") || value.starts_with("oblique"),
            "font-family" => self.letters.families = value.into(),
            "image-rendering" => self.letters.is_blocky = matches!(value, "pixelated" | "crisp-edges" | "-webkit-crisp-edges" | "-moz-crisp-edges"),
            "text-shadow" => self.letters.shadows = shadows(value, units, current, true)?,
            "letter-spacing" => self.letters.track = if value == "normal" { 0.0 } else { measure(value)?.of(Some(units.em))? },
            "font" => {
                let words = words(value);
                self.letters.tall = Tall::Normal;
                self.letters.weight = 400;
                self.letters.is_slanted = words.contains(&"italic");
                // As famílias vêm depois do tamanho.
                let after = words.iter().position(|word| word.starts_with(|letter: char| letter.is_ascii_digit() || letter == '.' || letter == 'c') && plain(word).is_none() && length(word.split('/').next().unwrap_or(word), units).is_some());
                let after = after.and_then(|at| words.get(at + 1)).map(|next| next.as_ptr() as usize - value.as_ptr() as usize);
                self.letters.families = after.map_or("", |at| &value[at..]).into();
                for word in words {
                    // `16px/1.5`: o tamanho, que já se leu, e a altura da linha.
                    if let Some((_, tall)) = word.split_once('/') {
                        return self.set("line-height", tall, units, base);
                    }
                    if word == "bold" || plain(word).is_some_and(|weight| weight >= 100.0) {
                        self.set("font-weight", word, units, base);
                    }
                }
            }
            "line-height" => {
                self.letters.tall = match value {
                    "normal" => Tall::Normal,
                    _ => match (plain(value).filter(|_| !value.ends_with('%')), measure(value)) {
                        (Some(times), _) => Tall::Times(times.max(0.0)),
                        (None, Some(length)) => Tall::Points(length.of(Some(units.em))?.max(0.0)),
                        _ => return None,
                    },
                }
            }
            "text-align" => {
                self.letters.align = match value {
                    "left" | "start" | "justify" => TextAlign::Start,
                    "center" => TextAlign::Center,
                    "right" | "end" => TextAlign::End,
                    "-webkit-center" | "-moz-center" => TextAlign::AllCenter,
                    "-webkit-match-parent" => return Some(()),
                    _ => return None,
                }
            }
            "text-decoration" | "text-decoration-line" => {
                let words = words(value);
                self.is_under = words.contains(&"underline");
                self.is_struck = words.contains(&"line-through");
            }
            "text-transform" => {
                self.letters.case = match value {
                    "none" => Case::Same,
                    "uppercase" => Case::Upper,
                    "lowercase" => Case::Lower,
                    "capitalize" => Case::Title,
                    _ => return None,
                }
            }
            "text-indent" => self.letters.indent = measure(value)?,
            "white-space" | "white-space-collapse" | "text-wrap" | "text-wrap-mode" => {
                let letters = &mut self.letters;
                match value {
                    "normal" => (letters.keeps_spaces, letters.keeps_lines, letters.wraps) = (false, false, true),
                    "nowrap" if name == "white-space" => (letters.keeps_spaces, letters.keeps_lines, letters.wraps) = (false, false, false),
                    "nowrap" => letters.wraps = false,
                    "wrap" | "balance" | "pretty" | "stable" => letters.wraps = true,
                    "pre" => (letters.keeps_spaces, letters.keeps_lines, letters.wraps) = (true, true, false),
                    "pre-wrap" | "break-spaces" => (letters.keeps_spaces, letters.keeps_lines, letters.wraps) = (true, true, true),
                    "pre-line" => (letters.keeps_spaces, letters.keeps_lines, letters.wraps) = (false, true, true),
                    "preserve" => (letters.keeps_spaces, letters.keeps_lines) = (true, true),
                    "collapse" => (letters.keeps_spaces, letters.keeps_lines) = (false, false),
                    _ => return None,
                }
            }
            "word-break" => self.letters.breaks = value == "break-all",
            "visibility" => self.letters.is_visible = value == "visible",
            "appearance" | "-webkit-appearance" | "-moz-appearance" => self.is_bare = value == "none",
            "accent-color" => self.letters.accent = if value == "auto" { None } else { Some(dye(value)?) },
            "cursor" => {
                // Pode trazer desenhos próprios antes: vale o último nome.
                self.letters.cursor = match value.rsplit(',').next()?.trim() {
                    "auto" => Cursor::Auto,
                    "pointer" | "grab" | "-webkit-grab" => Cursor::Hand,
                    "text" | "vertical-text" => Cursor::Beam,
                    _ => Cursor::Arrow,
                }
            }
            "list-style" | "list-style-type" => {
                for word in words(value) {
                    self.letters.mark = match word {
                        "none" => Mark::None,
                        "disc" => Mark::Dot,
                        "circle" => Mark::Ring,
                        "square" => Mark::Square,
                        "decimal" | "decimal-leading-zero" => Mark::Number,
                        "lower-alpha" | "lower-latin" => Mark::Letter,
                        "upper-alpha" | "upper-latin" => Mark::BigLetter,
                        "lower-roman" => Mark::Roman,
                        "upper-roman" => Mark::BigRoman,
                        _ => continue,
                    };
                }
            }
            "border-collapse" => self.letters.is_collapsed = value == "collapse",
            "border-spacing" => {
                let [across, down] = two(value)?;
                self.letters.spacing = (across.of(None)?, down.of(None)?);
            }
            "display" => {
                self.display = match value {
                    "none" => Display::None,
                    "contents" => Display::Contents,
                    "inline" => Display::Inline,
                    "inline-block" => Display::InlineBlock,
                    "block" => Display::Block,
                    "flow-root" => Display::Alone,
                    "list-item" => Display::Item,
                    "flex" | "-webkit-box" | "-webkit-flex" | "-ms-flexbox" | "-moz-box" => Display::Flex,
                    "inline-flex" | "-webkit-inline-box" | "-webkit-inline-flex" | "-ms-inline-flexbox" => Display::InlineFlex,
                    "grid" => Display::Grid,
                    "inline-grid" => Display::InlineGrid,
                    "table" => Display::Table,
                    "inline-table" => Display::InlineTable,
                    "table-row-group" | "table-header-group" | "table-footer-group" => Display::Rows,
                    "table-row" => Display::Row,
                    "table-cell" => Display::Cell,
                    "table-caption" => Display::Caption,
                    "table-column" | "table-column-group" => Display::Column,
                    _ => return None,
                }
            }
            "position" => {
                self.position = match value {
                    "static" => Position::Static,
                    "relative" => Position::Relative,
                    "absolute" => Position::Absolute,
                    "fixed" => Position::Fixed,
                    "sticky" | "-webkit-sticky" => Position::Sticky,
                    _ => return None,
                }
            }
            "float" | "clear" => {
                let side = match value {
                    "none" => Side::None,
                    "left" | "inline-start" => Side::Left,
                    "right" | "inline-end" => Side::Right,
                    "both" => Side::Both,
                    _ => return None,
                };
                *(if name == "float" { &mut self.float } else { &mut self.clear }) = side;
            }
            "margin" => self.margin = four(value)?,
            "padding" => self.padding = four(value)?,
            "inset" => self.inset = four(value)?,
            "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline" | "inset-block" => {
                let (name, way) = name.split_once('-')?;
                let [first, last] = two(value)?;
                let all = match name {
                    "margin" => &mut self.margin,
                    "padding" => &mut self.padding,
                    _ => &mut self.inset,
                };
                if way == "inline" {
                    (all[3], all[1]) = (first, last);
                } else {
                    (all[0], all[2]) = (first, last);
                }
            }
            "top" | "right" | "bottom" | "left" => self.inset[side_of(name)?] = measure(value)?,
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-inline" | "border-block" | "border-inline-start" | "border-inline-end"
            | "border-block-start" | "border-block-end" => {
                let (width, line, edge) = stroke(value, units, current)?;
                let which: &[usize] = match name.strip_prefix("border-") {
                    None => &[0, 1, 2, 3],
                    Some("inline") => &[1, 3],
                    Some("block") => &[0, 2],
                    Some(side) => &[side_of(side)?],
                };
                for side in which {
                    (self.border[*side], self.lines[*side], self.edge[*side]) = (width, line, edge);
                }
                self.is_dressed = true;
            }
            "border-width" => self.border = sides(&words(value).into_iter().map(|word| thickness(word, units)).collect::<Option<Vec<_>>>()?)?,
            "border-style" => self.lines = sides(&words(value).into_iter().map(Stroke::read).collect::<Option<Vec<_>>>()?)?,
            "border-color" => {
                let one = |word: &str| if word.eq_ignore_ascii_case("currentcolor") { Some(None) } else { dye(word).map(Some) };
                self.edge = sides(&words(value).into_iter().map(one).collect::<Option<Vec<_>>>()?)?;
            }
            "border-radius" => {
                self.radius = radii(value, units)?;
            }
            "outline" => {
                let (width, line, color) = stroke(value, units, current)?;
                self.outline = Outline { width, line, color, ..self.outline };
            }
            "outline-width" => self.outline.width = thickness(value, units)?,
            "outline-style" => self.outline.line = Stroke::read(value)?,
            "outline-color" => self.outline.color = if value.eq_ignore_ascii_case("currentcolor") { None } else { Some(dye(value)?) },
            "outline-offset" => self.outline.away = measure(value)?.of(None)?,
            "background" => {
                let (backs, paper) = Backs::read(value, units, base, current)?;
                self.paper = paper;
                self.backs = (backs != Backs::plain()).then(|| Rc::new(backs));
                self.is_dressed = true;
            }
            "background-image" | "background-position" | "background-position-x" | "background-position-y" | "background-size" | "background-repeat"
            | "background-origin" | "background-clip" | "background-attachment" | "-webkit-background-clip" | "-webkit-background-size" | "-webkit-background-origin" => {
                let mut backs = self.backs.as_deref().cloned().unwrap_or_default();
                backs.set(name.trim_start_matches("-webkit-"), value, units, base, current)?;
                self.backs = Some(Rc::new(backs));
                self.is_dressed |= name == "background-image";
            }
            "background-color" => {
                self.paper = dye(value)?;
                self.is_dressed = true;
            }
            "box-shadow" | "-webkit-box-shadow" => self.shadows = shadows(value, units, current, false)?,
            "width" | "inline-size" => self.width[0] = measure(value)?,
            "min-width" | "min-inline-size" => self.width[1] = measure(value)?,
            "max-width" | "max-inline-size" => self.width[2] = measure(value)?,
            "height" | "block-size" => self.height[0] = measure(value)?,
            "min-height" | "min-block-size" => self.height[1] = measure(value)?,
            "max-height" | "max-block-size" => self.height[2] = measure(value)?,
            "break-before" | "page-break-before" | "break-after" | "page-break-after" => {
                let is_forced = matches!(value, "always" | "page" | "left" | "right" | "recto" | "verso" | "all");
                *(if name.ends_with("before") { &mut self.fold.before } else { &mut self.fold.after }) = is_forced;
            }
            "break-inside" | "page-break-inside" => self.fold.is_whole = matches!(value, "avoid" | "avoid-page"),
            "box-sizing" | "-webkit-box-sizing" | "-moz-box-sizing" => self.is_border_box = value == "border-box",
            "overflow" => {
                let words = words(value);
                self.overflow = (overflow(words.first()?)?, overflow(words.last()?)?);
            }
            "overflow-x" => self.overflow.0 = overflow(value)?,
            "overflow-y" => self.overflow.1 = overflow(value)?,
            "overscroll-behavior" => {
                let words = words(value);
                self.mark_scrolling(scrolls::CONTAIN_X, *words.first()? != "auto");
                self.mark_scrolling(scrolls::CONTAIN_Y, *words.last()? != "auto");
            }
            "overscroll-behavior-x" => self.mark_scrolling(scrolls::CONTAIN_X, value != "auto"),
            "overscroll-behavior-y" => self.mark_scrolling(scrolls::CONTAIN_Y, value != "auto"),
            "scrollbar-width" => self.mark_scrolling(scrolls::NO_BAR, value == "none"),
            "z-index" => self.level = if value == "auto" { None } else { Some(plain(value)? as i32) },
            "opacity" => self.opacity = plain(value)?.clamp(0.0, 1.0),
            _ if is_pen(name) => {
                let color = self.letters.color;
                return Rc::make_mut(&mut self.letters.pen).set(name, value, color);
            }
            "flex-direction" | "-webkit-flex-direction" | "-ms-flex-direction" => {
                (self.is_column, self.is_reversed) = match value {
                    "row" => (false, false),
                    "row-reverse" => (false, true),
                    "column" => (true, false),
                    "column-reverse" => (true, true),
                    _ => return None,
                }
            }
            "-webkit-box-orient" => self.is_column = value == "vertical",
            "flex-wrap" | "-webkit-flex-wrap" | "-ms-flex-wrap" => self.wraps_items = value.starts_with("wrap"),
            "flex-flow" => {
                for word in words(value) {
                    self.set("flex-direction", word, units, base).or_else(|| self.set("flex-wrap", word, units, base));
                }
            }
            "flex" | "-webkit-flex" | "-ms-flex" => {
                let words = words(value);
                (self.grow, self.shrink, self.basis) = match value {
                    "none" => (0.0, 0.0, Length::Auto),
                    "auto" => (1.0, 1.0, Length::Auto),
                    _ => (1.0, 1.0, Length::ZERO),
                };
                if matches!(value, "none" | "auto") {
                    return Some(());
                }
                let mut numbers = 0;
                for word in words {
                    match (plain(word).filter(|_| !word.ends_with('%')), numbers) {
                        (Some(number), 0) => self.grow = number.max(0.0),
                        (Some(number), 1) => self.shrink = number.max(0.0),
                        _ => {
                            self.basis = measure(word)?;
                            continue;
                        }
                    }
                    numbers += 1;
                }
            }
            "flex-grow" => self.grow = plain(value)?.max(0.0),
            "flex-shrink" => self.shrink = plain(value)?.max(0.0),
            "flex-basis" => self.basis = if value == "content" { Length::Most } else { measure(value)? },
            "order" => self.order = plain(value)? as i32,
            "justify-content" | "-webkit-justify-content" => self.justify = align(value)?,
            "align-content" => self.spread = align(value)?,
            "place-content" => (self.spread, self.justify) = aligns(value)?,
            "align-items" | "-webkit-align-items" => self.items = align(value)?,
            "justify-items" => self.justify_items = align(value.trim_start_matches("legacy "))?,
            "place-items" => (self.items, self.justify_items) = aligns(value)?,
            "align-self" => self.own = align(value)?,
            "justify-self" => self.justify_own = align(value)?,
            "place-self" => (self.own, self.justify_own) = aligns(value)?,
            "gap" | "grid-gap" => self.gap = two(value)?,
            "row-gap" | "grid-row-gap" => self.gap[0] = measure(value)?,
            "column-gap" | "grid-column-gap" => self.gap[1] = measure(value)?,
            "grid-template-columns" => self.columns = tracks(value, units, 0)?.into(),
            "grid-template-rows" => self.rows = tracks(value, units, 0)?.into(),
            "grid-auto-columns" => self.other_columns = tracks(value, units, 0)?.into_iter().next(),
            "grid-auto-rows" => self.other_rows = tracks(value, units, 0)?.into_iter().next(),
            "grid-auto-flow" => self.fills_columns = value.contains("column"),
            "grid-template-areas" => self.areas = areas(value),
            "grid-template" | "grid" => {
                (self.columns, self.rows, self.areas) = (Rc::new([]), Rc::new([]), Rc::new([]));
                if value == "none" {
                    return Some(());
                }
                let mut halves = parts(value, b'/').into_iter();
                let (rows, columns) = (halves.next()?, halves.next());
                if let Some(columns) = columns {
                    if let Some(rest) = columns.strip_prefix("auto-flow") {
                        self.fills_columns = true;
                        self.other_columns = tracks(rest.trim(), units, 0)?.into_iter().next();
                    } else {
                        self.columns = tracks(columns, units, 0)?.into();
                    }
                }
                self.areas = areas(rows);
                let sizes: Vec<&str> = words(rows).into_iter().filter(|word| !word.starts_with(['"', '\'']) && *word != "auto-flow").collect();
                self.rows = tracks(&sizes.join(" "), units, 0).unwrap_or_default().into();
            }
            "grid-row" | "grid-column" => {
                let mut ends = parts(value, b'/').into_iter();
                let (first, last) = (line(ends.next()?)?, ends.next().and_then(line));
                let at = usize::from(name == "grid-column");
                // Um nome sozinho vale para os dois lados.
                self.place[at + 2] = last.unwrap_or(if let Line::Name(name) = &first { Line::Name(name.clone()) } else { Line::Auto });
                self.place[at] = first;
            }
            "grid-area" => {
                let all: Vec<Line> = parts(value, b'/').into_iter().filter_map(line).collect();
                let usual = |from: usize| match all.get(from) {
                    Some(Line::Name(name)) => Line::Name(name.clone()),
                    _ => Line::Auto,
                };
                let row = all.first()?.clone();
                let column = all.get(1).cloned().unwrap_or_else(|| usual(0));
                let row_end = all.get(2).cloned().unwrap_or_else(|| usual(0));
                let column_end = all.get(3).cloned().unwrap_or_else(|| if all.len() > 1 { usual(1) } else { usual(0) });
                self.place = [row, column, row_end, column_end];
            }
            "grid-row-start" => self.place[0] = line(value)?,
            "grid-column-start" => self.place[1] = line(value)?,
            "grid-row-end" => self.place[2] = line(value)?,
            "grid-column-end" => self.place[3] = line(value)?,
            "vertical-align" => {
                self.vertical = match value {
                    "baseline" => Level::Baseline,
                    "top" => Level::Top,
                    "text-top" => Level::TextTop,
                    "text-bottom" => Level::TextBottom,
                    "middle" => Level::Middle,
                    "bottom" => Level::Bottom,
                    "sub" => Level::Sub,
                    "super" => Level::Super,
                    _ => Level::Raised(measure(value)?.of(Some(self.letters.line()))?),
                }
            }
            "aspect-ratio" => {
                let numbers: Vec<f32> = value.split([' ', '/']).filter_map(plain).collect();
                self.ratio = numbers.first().map(|width| width / numbers.get(1).copied().unwrap_or(1.0)).filter(|ratio| ratio.is_finite() && *ratio > 0.0);
            }
            "object-fit" => {
                self.fit = match value {
                    "fill" => Fit::Fill,
                    "contain" | "scale-down" => Fit::Contain,
                    "cover" => Fit::Cover,
                    "none" => Fit::None,
                    _ => return None,
                }
            }
            "content" => {
                self.content = match value {
                    "none" | "normal" => None,
                    _ => {
                        let mut out = String::new();
                        for word in words(value.split(" / ").next()?) {
                            match (quoted(word), word) {
                                (Some(text), _) => out.push_str(&text),
                                (None, "open-quote") => out.push('“'),
                                (None, "close-quote") => out.push('”'),
                                // O atributo só se sabe quando se fazem as caixas: fica o nome entre marcas.
                                (None, word) => {
                                    if let Some(inside) = word.strip_prefix("attr(").and_then(|rest| rest.strip_suffix(')')) {
                                        out.push(ATTRIBUTE);
                                        out.push_str(inside.split([',', ' ']).next().unwrap_or(""));
                                        out.push(ATTRIBUTE);
                                    }
                                }
                            }
                        }
                        Some(out.into())
                    }
                }
            }
            "transform" | "-webkit-transform" | "-ms-transform" => self.turns = turn::read(value, units)?,
            "translate" => {
                let all = if value == "none" { Vec::new() } else { words(value).into_iter().map(measure).collect::<Option<Vec<_>>>()? };
                self.moves[0] = (!all.is_empty()).then(|| Step::Move([0, 1].map(|at| all.get(at).cloned().unwrap_or(NONE))));
            }
            "rotate" => self.moves[1] = if value == "none" { None } else { Some(Step::Rotate(degrees(words(value).last()?)?)) },
            "scale" => {
                let all = if value == "none" { Vec::new() } else { words(value).into_iter().map(plain).collect::<Option<Vec<_>>>()? };
                self.moves[2] = all.first().map(|first| Step::Scale([*first, *all.get(1).unwrap_or(first)]));
            }
            "transform-origin" | "-webkit-transform-origin" => self.origin = Spread::place(value, units)?,
            _ if ["transition", "animation"].iter().any(|start| name.trim_start_matches("-webkit-").starts_with(start)) => {
                Rc::make_mut(self.motion.get_or_insert_with(Rc::default)).set(name.trim_start_matches("-webkit-"), value)?;
            }
            "clip" => self.is_clipped = function(value).is_some_and(|(_, inside)| split_numbers(&inside.replace(' ', ","), b',').iter().all(|side| matches!(measure(side), Some(Length::Sum(points, _)) if points.abs() <= 1.0))),
            _ => match veil::known(name) {
                Some(name) => {
                    let mut veil = self.veil.as_deref().cloned().unwrap_or_default();
                    veil.set(name, value, units, base, current)?;
                    self.veil = (!veil.is_idle()).then(|| Rc::new(veil));
                    if name == "clip-path" {
                        self.is_clipped = matches!(&value.replace(' ', "")[..], "inset(50%)" | "inset(100%)");
                    }
                }
                None => return self.set_side(name, value, units),
            },
        }
        Some(())
    }

    /// As que dizem um lado só, como `padding-left` ou `border-top-color`.
    fn set_side(&mut self, name: &str, value: &str, units: &Units) -> Option<()> {
        if let Some(side) = name.strip_prefix("margin-").and_then(side_of) {
            self.margin[side] = length(value, units)?;
        } else if let Some(side) = name.strip_prefix("padding-").and_then(side_of) {
            self.padding[side] = length(value, units)?;
        } else if let Some(side) = name.strip_prefix("inset-").and_then(side_of) {
            self.inset[side] = length(value, units)?;
        } else if let Some((side, what)) = name.strip_prefix("border-").and_then(|rest| rest.rsplit_once('-')) {
            let which: &[usize] = match side {
                "inline" => &[1, 3],
                "block" => &[0, 2],
                side => match side_of(side) {
                    Some(side) => &[side],
                    // `border-top-left-radius` e os outros cantos.
                    None if what == "radius" => {
                        let corner = match side {
                            "top-left" | "start-start" => 0,
                            "top-right" | "start-end" => 1,
                            "bottom-right" | "end-end" => 2,
                            _ => 3,
                        };
                        let all = words(value);
                        self.radius[corner] = [length(all.first()?, units)?, length(all.last()?, units)?];
                        return Some(());
                    }
                    None => return None,
                },
            };
            for side in which {
                match what {
                    "width" => self.border[*side] = thickness(value, units)?,
                    "style" => self.lines[*side] = Stroke::read(value)?,
                    "color" => self.edge[*side] = if value.eq_ignore_ascii_case("currentcolor") { None } else { Some(color(value, self.letters.color)?) },
                    _ => return None,
                }
            }
        } else {
            return None;
        }
        Some(())
    }

    /// Põe uma coisa como estava em `other`: no pai, com `inherit`, ou no princípio.
    pub fn copy(&mut self, name: &str, other: &Look) {
        let (to, from) = (&mut self.letters, &other.letters);
        match name {
            "color" => to.color = from.color,
            "-webkit-text-fill-color" => to.ink = from.ink,
            "font-size" => to.size = from.size,
            "font-weight" => to.weight = from.weight,
            "font-style" => to.is_slanted = from.is_slanted,
            "font" => (to.size, to.weight, to.is_slanted, to.tall, to.families) = (from.size, from.weight, from.is_slanted, from.tall, from.families.clone()),
            "font-family" => to.families = from.families.clone(),
            "letter-spacing" => to.track = from.track,
            "text-shadow" => to.shadows = from.shadows.clone(),
            "image-rendering" => to.is_blocky = from.is_blocky,
            "line-height" => to.tall = from.tall,
            "text-align" => to.align = from.align,
            "text-transform" => to.case = from.case,
            "text-indent" => to.indent = from.indent.clone(),
            "white-space" => (to.keeps_spaces, to.keeps_lines, to.wraps) = (from.keeps_spaces, from.keeps_lines, from.wraps),
            "word-break" => to.breaks = from.breaks,
            "visibility" => to.is_visible = from.is_visible,
            "appearance" | "-webkit-appearance" | "-moz-appearance" => self.is_bare = other.is_bare,
            "accent-color" => to.accent = from.accent,
            "cursor" => to.cursor = from.cursor,
            _ if is_pen(name) || name == "pen" => to.pen = from.pen.clone(),
            "list-style" | "list-style-type" => to.mark = from.mark,
            "border-collapse" => to.is_collapsed = from.is_collapsed,
            "border-spacing" => to.spacing = from.spacing,
            "text-decoration" | "text-decoration-line" => (self.is_under, self.is_struck) = (other.is_under, other.is_struck),
            "display" => self.display = other.display,
            "position" => self.position = other.position,
            "float" => self.float = other.float,
            "clear" => self.clear = other.clear,
            "margin" => self.margin = other.margin.clone(),
            "padding" => self.padding = other.padding.clone(),
            "inset" => self.inset = other.inset.clone(),
            "top" | "right" | "bottom" | "left" => {
                let side = side_of(name).unwrap_or(0);
                self.inset[side] = other.inset[side].clone();
            }
            "border" => (self.border, self.lines, self.edge) = (other.border, other.lines, other.edge),
            "border-width" => self.border = other.border,
            "border-style" => self.lines = other.lines,
            "outline" => self.outline = other.outline,
            "border-color" => self.edge = other.edge,
            "border-radius" => self.radius = other.radius.clone(),
            "background" => (self.paper, self.backs) = (other.paper, other.backs.clone()),
            "background-size" | "background-position" | "background-repeat" | "background-origin" | "background-clip" | "-webkit-background-clip" | "background-attachment" | "background-image" => {
                let mut backs = self.backs.as_deref().cloned().unwrap_or_default();
                let from = other.backs.as_deref().cloned().unwrap_or_default();
                match name.trim_start_matches("-webkit-background-").trim_start_matches("background-") {
                    "size" => backs.sizes = from.sizes,
                    "position" => backs.at = from.at,
                    "repeat" => backs.repeats = from.repeats,
                    "origin" => backs.origins = from.origins,
                    "clip" => backs.clips = from.clips,
                    "attachment" => backs.fixed = from.fixed,
                    _ => backs.arts = from.arts,
                }
                self.backs = (backs != Backs::default()).then(|| Rc::new(backs));
            }
            "background-color" => self.paper = other.paper,
            "box-shadow" => self.shadows = other.shadows.clone(),
            "width" => self.width[0] = other.width[0].clone(),
            "min-width" => self.width[1] = other.width[1].clone(),
            "max-width" => self.width[2] = other.width[2].clone(),
            "height" => self.height[0] = other.height[0].clone(),
            "min-height" => self.height[1] = other.height[1].clone(),
            "max-height" => self.height[2] = other.height[2].clone(),
            "box-sizing" => self.is_border_box = other.is_border_box,
            "overflow" => self.overflow = other.overflow,
            "overscroll-behavior" | "scrollbar-width" => self.scrolling = other.scrolling,
            "z-index" => self.level = other.level,
            "opacity" => self.opacity = other.opacity,
            "vertical-align" => self.vertical = other.vertical,
            "content" => self.content = other.content.clone(),
            "transform" => self.turns = other.turns.clone(),
            "translate" => self.moves[0] = other.moves[0].clone(),
            "rotate" => self.moves[1] = other.moves[1].clone(),
            "scale" => self.moves[2] = other.moves[2].clone(),
            "transform-origin" => self.origin = other.origin.clone(),
            "clip" => self.is_clipped = other.is_clipped,
            _ if veil::known(name).is_some() => {
                let mut veil = self.veil.as_deref().cloned().unwrap_or_default();
                veil.copy(veil::known(name).unwrap_or(name), &other.veil.as_deref().cloned().unwrap_or_default());
                self.veil = (!veil.is_idle()).then(|| Rc::new(veil));
                if name.ends_with("clip-path") {
                    self.is_clipped = other.is_clipped;
                }
            }
            "flex" => (self.grow, self.shrink, self.basis) = (other.grow, other.shrink, other.basis.clone()),
            "justify-content" => self.justify = other.justify,
            "align-items" => self.items = other.items,
            "align-self" => self.own = other.own,
            "gap" => self.gap = other.gap.clone(),
            "grid-template-columns" => self.columns = other.columns.clone(),
            "grid-template-rows" => self.rows = other.rows.clone(),
            _ => {
                if let Some(side) = name.strip_prefix("margin-").and_then(side_of) {
                    self.margin[side] = other.margin[side].clone();
                } else if let Some(side) = name.strip_prefix("padding-").and_then(side_of) {
                    self.padding[side] = other.padding[side].clone();
                } else if let Some((side, what)) = name.strip_prefix("border-").and_then(|rest| rest.split_once('-').map_or(Some((side_of(rest)?, "")), |(side, what)| Some((side_of(side)?, what)))) {
                    if matches!(what, "" | "width") {
                        self.border[side] = other.border[side];
                    }
                    if matches!(what, "" | "style") {
                        self.lines[side] = other.lines[side];
                    }
                    if matches!(what, "" | "color") {
                        self.edge[side] = other.edge[side];
                    }
                }
            }
        }
    }

    /// O que `getComputedStyle` diz desta propriedade. Nada se for uma que não se segue.
    pub fn show(&self, name: &str) -> Option<String> {
        let letters = &self.letters;
        let (dye, measure) = (show_color, show_length);
        let points = |points: f32| format!("{}px", values_round(points));
        let four = |all: [String; 4]| {
            let [top, right, bottom, left] = all;
            if left != right {
                format!("{top} {right} {bottom} {left}")
            } else if top != bottom {
                format!("{top} {right} {bottom}")
            } else if top != right {
                format!("{top} {right}")
            } else {
                top
            }
        };
        let cast = |shadows: &[Shadow], is_text: bool| {
            let one = |shadow: &Shadow| {
                let mut out = format!("{} {} {} {}", dye(shadow.color), points(shadow.x), points(shadow.y), points(shadow.blur));
                if !is_text {
                    out += &format!(" {}", points(shadow.spread));
                }
                out + if shadow.is_inside { " inset" } else { "" }
            };
            if shadows.is_empty() { String::from("none") } else { shadows.iter().map(one).collect::<Vec<_>>().join(", ") }
        };
        let word = |align: Align, usual: &str| {
            let word = match align {
                Align::Normal => usual,
                Align::Start => "flex-start",
                Align::Center => "center",
                Align::End => "flex-end",
                Align::Stretch => "stretch",
                Align::Baseline => "baseline",
                Align::Between => "space-between",
                Align::Around => "space-around",
                Align::Evenly => "space-evenly",
            };
            word.to_string()
        };
        let overflow = |overflow: Overflow| match overflow {
            Overflow::Visible => "visible",
            Overflow::Hidden => "hidden",
            Overflow::Scroll => "auto",
        };
        let text = |text: &str| text.to_string();
        Some(match name {
            "display" => text(match self.display {
                Display::None => "none",
                Display::Contents => "contents",
                Display::Inline => "inline",
                Display::InlineBlock => "inline-block",
                Display::Block => "block",
                Display::Alone => "flow-root",
                Display::Item => "list-item",
                Display::Flex => "flex",
                Display::InlineFlex => "inline-flex",
                Display::Grid => "grid",
                Display::InlineGrid => "inline-grid",
                Display::Table => "table",
                Display::InlineTable => "inline-table",
                Display::Rows => "table-row-group",
                Display::Row => "table-row",
                Display::Cell => "table-cell",
                Display::Caption => "table-caption",
                Display::Column => "table-column",
            }),
            "color" => dye(letters.color),
            "background-color" => dye(self.paper),
            "font-size" => points(letters.size),
            "font-weight" => letters.weight.to_string(),
            "font-style" => text(if letters.is_slanted { "italic" } else { "normal" }),
            "font-family" => text(if letters.families.is_empty() { "sans-serif" } else { &letters.families }),
            "text-shadow" => cast(&letters.shadows, true),
            "box-shadow" => cast(&self.shadows, false),
            "outline-width" => points(if self.outline.line == Stroke::None { 0.0 } else { self.outline.width }),
            "outline-style" => text(self.outline.line.name()),
            "outline-color" => dye(self.outline.color.unwrap_or(letters.color)),
            "outline-offset" => points(self.outline.away),
            "letter-spacing" => if letters.track == 0.0 { text("normal") } else { points(letters.track) },
            "line-height" => match letters.tall {
                Tall::Normal => text("normal"),
                _ => points(letters.line()),
            },
            "text-align" => text(match letters.align {
                TextAlign::Start => "start",
                TextAlign::Center => "center",
                TextAlign::End => "right",
                TextAlign::AllCenter => "-webkit-center",
            }),
            "text-transform" => text(match letters.case {
                Case::Same => "none",
                Case::Upper => "uppercase",
                Case::Lower => "lowercase",
                Case::Title => "capitalize",
            }),
            "text-decoration-line" => text(match (self.is_under, self.is_struck) {
                (true, true) => "underline line-through",
                (true, false) => "underline",
                (false, true) => "line-through",
                _ => "none",
            }),
            "white-space" => text(match (letters.keeps_spaces, letters.keeps_lines, letters.wraps) {
                (false, false, true) => "normal",
                (false, false, false) => "nowrap",
                (true, _, false) => "pre",
                (true, _, true) => "pre-wrap",
                _ => "pre-line",
            }),
            "cursor" => text(match letters.cursor {
                Cursor::Auto => "auto",
                Cursor::Arrow => "default",
                Cursor::Hand => "pointer",
                Cursor::Beam => "text",
            }),
            "appearance" | "-webkit-appearance" => text(if self.is_bare { "none" } else { "auto" }),
            "accent-color" => letters.accent.map_or_else(|| text("auto"), dye),
            "visibility" => text(if letters.is_visible { "visible" } else { "hidden" }),
            "position" => text(match self.position {
                Position::Static => "static",
                Position::Relative => "relative",
                Position::Absolute => "absolute",
                Position::Fixed => "fixed",
                Position::Sticky => "sticky",
            }),
            "float" => text(match self.float {
                Side::Left => "left",
                Side::Right => "right",
                _ => "none",
            }),
            "margin" => four([0, 1, 2, 3].map(|side| measure(&self.margin[side], "0px"))),
            "padding" => four([0, 1, 2, 3].map(|side| measure(&self.padding[side], "0px"))),
            "border-width" => four([0, 1, 2, 3].map(|side| points(self.edge(side)))),
            "border-color" => four([0, 1, 2, 3].map(|side| dye(self.edge_color(side)))),
            "border-style" => four([0, 1, 2, 3].map(|side| text(self.lines[side].name()))),
            "border-radius" => {
                let [across, down] = [0, 1].map(|axis| four([0, 1, 2, 3].map(|corner| measure(&self.radius[corner][axis], "0px"))));
                if across == down { across } else { format!("{across} / {down}") }
            }
            "border-top-left-radius" | "border-top-right-radius" | "border-bottom-left-radius" | "border-bottom-right-radius" => {
                let corner = match name { "border-top-left-radius" => 0, "border-top-right-radius" => 1, "border-bottom-right-radius" => 2, _ => 3 };
                let [across, down] = self.radius[corner].each_ref().map(|size| measure(size, "0px"));
                if across == down { across } else { format!("{across} {down}") }
            }
            "min-width" => measure(&self.width[1], "auto"),
            "max-width" => measure(&self.width[2], "none"),
            "min-height" => measure(&self.height[1], "auto"),
            "max-height" => measure(&self.height[2], "none"),
            "top" | "right" | "bottom" | "left" => measure(&self.inset[side_of(name)?], "auto"),
            "box-sizing" => text(if self.is_border_box { "border-box" } else { "content-box" }),
            "overflow-x" => text(overflow(self.overflow.0)),
            "overflow-y" => text(overflow(self.overflow.1)),
            "overflow" => match (overflow(self.overflow.0), overflow(self.overflow.1)) {
                (across, down) if across == down => text(across),
                (across, down) => format!("{across} {down}"),
            },
            "z-index" => self.level.map_or(text("auto"), |level| level.to_string()),
            "opacity" => values_round(self.opacity).to_string(),
            _ if veil::known(name).is_some() => self.veil.as_deref().unwrap_or(&Veil::default()).show(veil::known(name)?)?,
            "flex-direction" => text(match (self.is_column, self.is_reversed) {
                (false, false) => "row",
                (false, true) => "row-reverse",
                (true, false) => "column",
                (true, true) => "column-reverse",
            }),
            "flex-wrap" => text(if self.wraps_items { "wrap" } else { "nowrap" }),
            "flex-grow" => values_round(self.grow).to_string(),
            "flex-shrink" => values_round(self.shrink).to_string(),
            "flex-basis" => measure(&self.basis, "auto"),
            "order" => self.order.to_string(),
            "justify-content" => word(self.justify, "normal"),
            "align-items" => word(self.items, "normal"),
            "align-self" => word(self.own, "auto"),
            "row-gap" => measure(&self.gap[0], "normal"),
            "column-gap" => measure(&self.gap[1], "normal"),
            _ if name.starts_with("transition") || name.starts_with("animation") => self.motion.as_deref().unwrap_or(&Motion::default()).show(name)?,
            "transform" if self.turns.is_empty() => text("none"),
            "transform" => {
                let (shift, [a, b, c, d]) = turn::sum(self.turns.iter());
                let [x, y] = shift.map(|one| values_round(one.or_zero(0.0)));
                format!("matrix({}, {}, {}, {}, {x}, {y})", values_round(a), values_round(b), values_round(c), values_round(d))
            }
            "content" => self.content.as_ref().map_or(text("normal"), |content| format!("\"{content}\"")),
            _ => {
                if let Some(side) = name.strip_prefix("margin-").and_then(side_of) {
                    measure(&self.margin[side], "0px")
                } else if let Some(side) = name.strip_prefix("padding-").and_then(side_of) {
                    measure(&self.padding[side], "0px")
                } else {
                    let (side, what) = name.strip_prefix("border-")?.split_once('-')?;
                    let side = side_of(side)?;
                    match what {
                        "width" => points(self.edge(side)),
                        "style" => text(self.lines[side].name()),
                        "color" => dye(self.edge_color(side)),
                        _ => return None,
                    }
                }
            }
        })
    }
}

/// Com três casas, no máximo.
/// Uma cor, como o JavaScript a lê.
pub fn show_color(color: Color) -> String {
    match (color >> 24, color >> 16 & 255, color >> 8 & 255, color & 255) {
        (255, red, green, blue) => format!("rgb({red}, {green}, {blue})"),
        (alpha, red, green, blue) => {
            // Duas casas, se chegarem para voltar à mesma cor.
            let part = f64::from(alpha) / 255.0;
            let short = super::super::maths::round(part * 100.0) / 100.0;
            let share = if super::super::maths::round(short * 255.0) as u32 == alpha { short as f32 } else { values_round(part as f32) };
            format!("rgba({red}, {green}, {blue}, {share})")
        }
    }
}

/// E uma medida.
pub fn show_length(length: &Length, usual: &str) -> String {
    let points = |points: f32| format!("{}px", values_round(points));
    match length {
        Length::Sum(all, 0.0) => points(*all),
        Length::Sum(0.0, part) => format!("{}%", values_round(part * 100.0)),
        Length::Sum(all, part) => format!("calc({}% {} {})", values_round(part * 100.0), if *all < 0.0 { '-' } else { '+' }, points(all.abs())),
        Length::Least => String::from("min-content"),
        Length::Most => String::from("max-content"),
        Length::Fit => String::from("fit-content"),
        _ => usual.to_string(),
    }
}

pub fn values_round(value: f32) -> f32 {
    super::super::maths::round(f64::from(value) * 1000.0) as f32 / 1000.0
}

fn split_numbers(text: &str, sign: u8) -> Vec<&str> {
    if sign == b' ' { words(text) } else { parts(text, sign) }
}

/// `"a b" "c c"`: o nome de cada casa de uma grelha.
fn areas(text: &str) -> Rc<[Vec<Rc<str>>]> {
    let rows = words(text).into_iter().filter(|word| word.starts_with(['"', '\'']));
    rows.map(|row| row.trim_matches(['"', '\'']).split_whitespace().map(Rc::from).collect()).collect::<Vec<_>>().into()
}
