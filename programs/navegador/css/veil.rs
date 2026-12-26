//! O que se faz a uma caixa depois de pintada: os filtros, a forma por onde se recorta, a máscara
//! e a maneira como se mistura com o que está por trás.

use super::super::maths::{cos, sin};
use super::look::{degrees, quoted, shadows, Backs, Edge, Layer, Shadow};
use super::values::{function, length, parts, plain, words, Color, Length, Units};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Para cada cor que sai: quanto vem de cada uma das três, e quanto se junta (1 é a cor toda).
pub type Dye = [[f32; 4]; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Blur(f32),
    Bright(f32),
    Contrast(f32),
    Gray(f32),
    Sepia(f32),
    Saturate(f32),
    /// Em graus.
    Hue(f32),
    Invert(f32),
    Opacity(f32),
    /// Uma sombra com a forma do que está pintado.
    Drop(Shadow),
}

impl Filter {
    const NAMES: [&str; 9] = ["blur", "brightness", "contrast", "grayscale", "sepia", "saturate", "hue-rotate", "invert", "opacity"];

    fn new(kind: usize, value: f32) -> Self {
        [Filter::Blur, Filter::Bright, Filter::Contrast, Filter::Gray, Filter::Sepia, Filter::Saturate, Filter::Hue, Filter::Invert, Filter::Opacity][kind](value)
    }

    fn parts(&self) -> Option<(usize, f32)> {
        Some(match *self {
            Filter::Blur(value) => (0, value),
            Filter::Bright(value) => (1, value),
            Filter::Contrast(value) => (2, value),
            Filter::Gray(value) => (3, value),
            Filter::Sepia(value) => (4, value),
            Filter::Saturate(value) => (5, value),
            Filter::Hue(value) => (6, value),
            Filter::Invert(value) => (7, value),
            Filter::Opacity(value) => (8, value),
            Filter::Drop(_) => return None,
        })
    }

    /// O mesmo filtro sem fazer nada.
    fn idle(&self) -> Self {
        match self {
            Filter::Drop(shadow) => Filter::Drop(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 0.0, color: shadow.color & 0xff_ffff, ..*shadow }),
            _ => {
                let kind = self.parts().map_or(0, |(kind, _)| kind);
                Filter::new(kind, if matches!(kind, 1 | 2 | 5 | 8) { 1.0 } else { 0.0 })
            }
        }
    }

    /// Uma lista deles. `none` é uma lista vazia.
    pub fn read(value: &str, units: &Units, current: Color) -> Option<Rc<[Filter]>> {
        if value == "none" {
            return Some(Rc::from([]));
        }
        let one = |word: &str| {
            let (name, inside) = function(word)?;
            let inside = inside.trim();
            if name == "drop-shadow" {
                // As contas são as mesmas da sombra das letras.
                return shadows(inside, units, current, true)?.first().copied().map(Filter::Drop);
            }
            let kind = Filter::NAMES.iter().position(|one| *one == name)?;
            let value = match (name, inside) {
                ("blur", "") | ("hue-rotate", "") => 0.0,
                (_, "") => 1.0,
                ("blur", _) => length(inside, units)?.of(None).filter(|size| *size >= 0.0)?,
                ("hue-rotate", _) => degrees(inside)?,
                _ => plain(inside).filter(|value| *value >= 0.0)?,
            };
            Some(Filter::new(kind, if matches!(kind, 3 | 4 | 7 | 8) { value.min(1.0) } else { value }))
        };
        // Um desenho com filtros à parte percebe-se, mas não se faz.
        let all = words(value).into_iter().filter(|word| !word.starts_with("url("));
        all.map(one).collect::<Option<Vec<_>>>().map(Rc::from)
    }

    /// A `part` do caminho entre duas listas. À mais curta juntam-se uns que não fazem nada.
    pub fn between(from: &[Filter], to: &[Filter], part: f32) -> Rc<[Filter]> {
        let mix = |from: f32, to: f32| from + (to - from) * part;
        let one = |at: usize| {
            let (from, to) = match (from.get(at), to.get(at)) {
                (Some(from), Some(to)) => (from.clone(), to.clone()),
                (Some(from), None) => (from.clone(), from.idle()),
                (None, to) => (to?.idle(), to?.clone()),
            };
            match (&from, &to) {
                (Filter::Drop(from), Filter::Drop(to)) => super::moves::cast(&[*from], &[*to], part).first().copied().map(Filter::Drop),
                _ => {
                    let ((kind, from), (other, to)) = (from.parts()?, to.parts()?);
                    let value = mix(from, to);
                    (kind == other).then(|| Filter::new(kind, if kind == 6 { value } else { value.max(0.0) }))
                }
            }
        };
        let all: Option<Vec<Filter>> = (0..from.len().max(to.len())).map(one).collect();
        all.map_or_else(|| if part < 0.5 { from.into() } else { to.into() }, Rc::from)
    }

    /// O que faz a cada cor, se for só isso que faz.
    pub fn dye(&self) -> Option<Dye> {
        let even = |own: f32, more: f32| [[own, 0.0, 0.0, more], [0.0, own, 0.0, more], [0.0, 0.0, own, more]];
        // Entre a cor como é e outra conta, de 0 a 1.
        let toward = |other: [[f32; 3]; 3], part: f32| {
            let mut out = even(1.0 - part, 0.0);
            out.iter_mut().zip(other).for_each(|(out, other)| out.iter_mut().zip(other).for_each(|(out, other)| *out += other * part));
            out
        };
        let light = [0.213, 0.715, 0.072];
        Some(match *self {
            Filter::Bright(value) => even(value, 0.0),
            Filter::Contrast(value) => even(value, 0.5 - 0.5 * value),
            Filter::Invert(value) => even(1.0 - 2.0 * value, value),
            Filter::Gray(value) => toward([[0.2126, 0.7152, 0.0722]; 3], value),
            Filter::Sepia(value) => toward([[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]], value),
            Filter::Saturate(value) => toward([light; 3], 1.0 - value),
            Filter::Hue(angle) => {
                let angle = f64::from(angle) / 180.0 * core::f64::consts::PI;
                let (sin, cos) = (sin(angle) as f32, cos(angle) as f32);
                let turned = [[-0.213, -0.715, 0.928], [0.143, 0.140, -0.283], [-0.787, 0.715, 0.072]];
                let mut out = [[0.0; 4]; 3];
                for (row, out) in out.iter_mut().enumerate() {
                    for at in 0..3 {
                        let own = if row == at { 1.0 } else { 0.0 };
                        out[at] = light[at] + cos * (own - light[at]) + sin * turned[row][at];
                    }
                }
                out
            }
            _ => return None,
        })
    }

    fn show(&self) -> String {
        match self {
            Filter::Drop(shadow) => format!("drop-shadow({} {}px {}px {}px)", super::look::show_color(shadow.color), shadow.x, shadow.y, shadow.blur),
            _ => {
                let (kind, value) = self.parts().unwrap_or_default();
                let unit = match kind { 0 => "px", 6 => "deg", _ => "" };
                format!("{}({}{unit})", Filter::NAMES[kind], super::look::values_round(value))
            }
        }
    }
}

/// Um raio de `circle()` ou de `ellipse()`.
#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
    Near,
    Far,
    Size(Length),
}

/// A forma por onde se recorta uma caixa.
#[derive(Clone, Debug, PartialEq)]
pub enum Cut {
    /// A própria caixa, com os cantos dela.
    Whole,
    /// Quanto se tira a cada lado, e os cantos.
    Inset([Length; 4], [[Length; 2]; 4]),
    Oval([Reach; 2], [Length; 2]),
    Polygon(bool, Vec<[Length; 2]>),
    Path(bool, Rc<str>),
}

impl Cut {
    /// `None` se não se perceber, `Some(None)` se não cortar nada.
    pub fn read(value: &str, units: &Units) -> Option<Option<(Rc<Cut>, Edge)>> {
        if value == "none" || value.starts_with("url(") {
            return Some(None);
        }
        let (mut cut, mut edge) = (None, None);
        for word in words(value) {
            let is_new = match word {
                "border-box" | "margin-box" | "stroke-box" | "view-box" => edge.replace(Edge::Border).is_none(),
                "padding-box" => edge.replace(Edge::Padding).is_none(),
                "content-box" | "fill-box" => edge.replace(Edge::Content).is_none(),
                _ => cut.replace(Rc::new(Cut::shape(word, units)?)).is_none(),
            };
            if !is_new {
                return None;
            }
        }
        // Só o nome de uma caixa corta por ela.
        (cut.is_some() || edge.is_some()).then(|| Some((cut.unwrap_or_else(|| Rc::new(Cut::Whole)), edge.unwrap_or(Edge::Border))))
    }

    fn shape(text: &str, units: &Units) -> Option<Self> {
        let (name, inside) = function(text)?;
        let measure = |word: &str| length(word, units).filter(|size| *size != Length::Auto);
        let radius = |word: &str| measure(word).filter(|size| !matches!(size, Length::Sum(points, part) if *points < 0.0 && *part <= 0.0 || *part < 0.0));
        // Uma medida contada do outro lado.
        let other = |size: Length| match size {
            Length::Sum(points, part) => Some(Length::Sum(-points, 1.0 - part)),
            _ => None,
        };
        let corners = |text: Option<&str>| match text {
            Some(text) => super::look::radii(text, units),
            None => Some([const { [Length::ZERO; 2] }; 4]),
        };
        let place = |text: Option<&str>| match text {
            Some(text) => super::look::Spread::place(text.trim(), units),
            None => Some([Length::Sum(0.0, 0.5), Length::Sum(0.0, 0.5)]),
        };
        // O que está antes e depois de uma palavra.
        let split = |mark: &str| match words(inside).iter().position(|word| *word == mark) {
            Some(at) => {
                let words = words(inside);
                (words[..at].join(" "), Some(words[at + 1..].join(" ")))
            }
            None => (inside.trim().to_string(), None),
        };
        let is_even_odd = |parts: &mut Vec<&str>| match parts.first() {
            Some(&"evenodd") => {
                parts.remove(0);
                true
            }
            Some(&"nonzero") => {
                parts.remove(0);
                false
            }
            _ => false,
        };
        Some(match name {
            "inset" => {
                let (sides, round) = split("round");
                let sides = words(&sides).into_iter().map(measure).collect::<Option<Vec<_>>>()?;
                Cut::Inset(super::look::sides(&sides)?, corners(round.as_deref())?)
            }
            "xywh" => {
                let (sides, round) = split("round");
                let [x, y, w, h] = <[Length; 4]>::try_from(words(&sides).into_iter().map(measure).collect::<Option<Vec<_>>>()?).ok()?;
                let end = |from: &Length, size: Length| match (from, size) {
                    (Length::Sum(a, b), Length::Sum(c, d)) => other(Length::Sum(a + c, b + d)),
                    _ => None,
                };
                let (right, bottom) = (end(&x, w)?, end(&y, h)?);
                Cut::Inset([y, right, bottom, x], corners(round.as_deref())?)
            }
            "rect" => {
                let (sides, round) = split("round");
                let [top, right, bottom, left] = <[Length; 4]>::try_from(words(&sides).into_iter().map(|word| length(word, units)).collect::<Option<Vec<_>>>()?).ok()?;
                let near = |size: Length| if size == Length::Auto { Length::ZERO } else { size };
                let far = |size: Length| if size == Length::Auto { Some(Length::ZERO) } else { other(size) };
                Cut::Inset([near(top), far(right)?, far(bottom)?, near(left)], corners(round.as_deref())?)
            }
            "circle" | "ellipse" => {
                let (sizes, at) = split("at");
                let reach = |word: &str| match word {
                    "closest-side" => Some(Reach::Near),
                    "farthest-side" => Some(Reach::Far),
                    _ => radius(word).map(Reach::Size),
                };
                let sizes = words(&sizes).into_iter().map(reach).collect::<Option<Vec<_>>>()?;
                let sizes = match (name, &sizes[..]) {
                    (_, []) => [Reach::Near, Reach::Near],
                    ("circle", [one]) => [one.clone(), one.clone()],
                    ("ellipse", [across, down]) => [across.clone(), down.clone()],
                    _ => return None,
                };
                // Num círculo os dois lados são o mesmo, e é isso que o distingue.
                let is_circle = name == "circle";
                let at = place(at.as_deref())?;
                if is_circle { Cut::Oval([sizes[0].clone(), Reach::Size(Length::Auto)], at) } else { Cut::Oval(sizes, at) }
            }
            "polygon" => {
                let mut all = parts(inside, b',');
                let is_even_odd = is_even_odd(&mut all);
                let point = |text: &str| <[Length; 2]>::try_from(words(text).into_iter().map(measure).collect::<Option<Vec<_>>>()?).ok();
                let points = all.into_iter().map(point).collect::<Option<Vec<_>>>().filter(|points| !points.is_empty())?;
                Cut::Polygon(is_even_odd, points)
            }
            "path" => {
                let mut all = parts(inside, b',');
                let is_even_odd = is_even_odd(&mut all);
                Cut::Path(is_even_odd, Rc::from(quoted(all.first()?)?))
            }
            _ => return None,
        })
    }

    /// A `part` do caminho entre duas formas do mesmo género. Nada se não houver caminho.
    fn between(&self, other: &Self, part: f32) -> Option<Self> {
        let two = |a: &[Length; 2], b: &[Length; 2]| [0, 1].map(|at| a[at].between(&b[at], part));
        let reach = |a: &Reach, b: &Reach| match (a, b) {
            (Reach::Size(a), Reach::Size(b)) => Some(Reach::Size(a.between(b, part))),
            _ => (a == b).then(|| a.clone()),
        };
        Some(match (self, other) {
            (Cut::Inset(a, b), Cut::Inset(c, d)) => Cut::Inset([0, 1, 2, 3].map(|at| a[at].between(&c[at], part)), [0, 1, 2, 3].map(|at| two(&b[at], &d[at]))),
            (Cut::Oval([a, b], at), Cut::Oval([c, d], to)) if (b == &Reach::Size(Length::Auto)) == (d == &Reach::Size(Length::Auto)) => Cut::Oval([reach(a, c)?, reach(b, d)?], two(at, to)),
            (Cut::Polygon(way, a), Cut::Polygon(other, b)) if way == other && a.len() == b.len() => Cut::Polygon(*way, a.iter().zip(b).map(|(a, b)| two(a, b)).collect()),
            _ => return None,
        })
    }

    fn show(&self) -> String {
        let one = |size: &Length| super::look::show_length(size, "auto");
        let two = |[a, b]: &[Length; 2]| format!("{} {}", one(a), one(b));
        let reach = |size: &Reach| match size {
            Reach::Near => "closest-side".to_string(),
            Reach::Far => "farthest-side".to_string(),
            Reach::Size(size) => one(size),
        };
        let rule = |is_even_odd: &bool| if *is_even_odd { "evenodd, " } else { "" };
        match self {
            Cut::Whole => "border-box".to_string(),
            Cut::Inset(sides, corners) => {
                // Sem repetir os que são iguais ao do lado de lá.
                let four = |all: [&Length; 4]| {
                    let count = if all[1] != all[3] { 4 } else if all[0] != all[2] { 3 } else if all[0] != all[1] { 2 } else { 1 };
                    all[..count].iter().map(|size| one(size)).collect::<Vec<_>>().join(" ")
                };
                let [across, down] = [0, 1].map(|axis| four([0, 1, 2, 3].map(|at| &corners[at][axis])));
                let round = match corners.iter().flatten().all(|size| *size == Length::ZERO) {
                    true => String::new(),
                    false if across == down => format!(" round {across}"),
                    false => format!(" round {across} / {down}"),
                };
                format!("inset({}{round})", four([0, 1, 2, 3].map(|side| &sides[side])))
            }
            Cut::Oval([across, down], at) => {
                // O que é o costume não se diz.
                let half = Length::Sum(0.0, 0.5);
                let place = (*at != [half.clone(), half]).then(|| format!("at {}", two(at)));
                let (name, size) = match down {
                    Reach::Size(Length::Auto) => ("circle", (*across != Reach::Near).then(|| reach(across))),
                    _ => ("ellipse", ([across, down] != [&Reach::Near; 2]).then(|| format!("{} {}", reach(across), reach(down)))),
                };
                format!("{name}({})", size.into_iter().chain(place).collect::<Vec<_>>().join(" "))
            }
            Cut::Polygon(way, points) => format!("polygon({}{})", rule(way), points.iter().map(two).collect::<Vec<_>>().join(", ")),
            Cut::Path(way, path) => format!("path({}\"{path}\")", rule(way)),
        }
    }
}

/// Como uma camada da máscara se junta às de baixo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Add,
    Subtract,
    Intersect,
    Exclude,
}

impl Join {
    fn read(text: &str) -> Option<Self> {
        Some(match text {
            "add" | "source-over" => Join::Add,
            "subtract" | "source-out" => Join::Subtract,
            "intersect" | "source-in" => Join::Intersect,
            "exclude" | "xor" => Join::Exclude,
            _ => return None,
        })
    }

    /// `top` é a camada, `under` o que já há por baixo.
    pub fn mix(self, top: u8, under: u8) -> u8 {
        let (a, b) = (u32::from(top), u32::from(under));
        let part = |a: u32, b: u32| (a * b + 127) / 255;
        (match self {
            Join::Add => a + b - part(a, b),
            Join::Subtract => part(a, 255 - b),
            Join::Intersect => part(a, b),
            Join::Exclude => part(a, 255 - b) + part(b, 255 - a),
        }).min(255) as u8
    }
}

/// O que se vê de uma caixa em cada ponto, como as camadas de um fundo.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mask {
    pub backs: Backs,
    joins: Vec<Join>,
}

impl Mask {
    /// As camadas, a de cima primeiro, e como cada uma se junta às que estão por baixo.
    pub fn layers(&self) -> Vec<(Layer, Join)> {
        self.backs.mask_layers().into_iter().map(|(at, layer)| (layer, if self.joins.is_empty() { Join::Add } else { self.joins[at % self.joins.len()] })).collect()
    }
}

/// Como as cores se misturam com as que estão por trás.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    Hard,
    Soft,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Plus,
}

impl Blend {
    const NAMES: [(&str, Blend); 17] = [
        ("normal", Blend::Normal),
        ("multiply", Blend::Multiply),
        ("screen", Blend::Screen),
        ("overlay", Blend::Overlay),
        ("darken", Blend::Darken),
        ("lighten", Blend::Lighten),
        ("color-dodge", Blend::Dodge),
        ("color-burn", Blend::Burn),
        ("hard-light", Blend::Hard),
        ("soft-light", Blend::Soft),
        ("difference", Blend::Difference),
        ("exclusion", Blend::Exclusion),
        ("hue", Blend::Hue),
        ("saturation", Blend::Saturation),
        ("color", Blend::Color),
        ("luminosity", Blend::Luminosity),
        ("plus-lighter", Blend::Plus),
    ];
}

/// Tudo isso junto. Quem não tem nada disto não tem um destes.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Veil {
    pub filters: Option<Rc<[Filter]>>,
    /// O que se faz ao que está por trás da caixa.
    pub glass: Option<Rc<[Filter]>>,
    /// E a caixa de que contam as medidas.
    pub cut: Option<(Rc<Cut>, Edge)>,
    pub mask: Option<Rc<Mask>>,
    pub blend: Blend,
    /// O que está lá dentro só se mistura entre si.
    pub is_apart: bool,
}

/// Os nomes daqui a que corresponde uma propriedade, sem o que os navegadores punham antes.
pub fn known(name: &str) -> Option<&str> {
    let name = name.strip_prefix("-webkit-").unwrap_or(name);
    (matches!(name, "filter" | "backdrop-filter" | "clip-path" | "mix-blend-mode" | "isolation") || name == "mask" || name.starts_with("mask-")).then_some(name)
}

impl Veil {
    pub fn set(&mut self, name: &str, value: &str, units: &Units, base: &Rc<str>, current: Color) -> Option<()> {
        let some = |all: Rc<[Filter]>| Some(all).filter(|all| !all.is_empty());
        match name {
            "filter" => self.filters = some(Filter::read(value, units, current)?),
            "backdrop-filter" => self.glass = some(Filter::read(value, units, current)?),
            "clip-path" => self.cut = Cut::read(value, units)?,
            "mix-blend-mode" => self.blend = Blend::NAMES.iter().find(|(name, _)| *name == value)?.1,
            "isolation" => self.is_apart = match value {
                "isolate" => true,
                "auto" => false,
                _ => return None,
            },
            "mask" => {
                // O que só há nas máscaras tira-se, e o resto lê-se como um fundo.
                let mut joins = Vec::new();
                let layer = |layer: &str| {
                    let mut join = Join::Add;
                    let words = words(layer).into_iter().filter(|word| match Join::read(word) {
                        Some(one) => {
                            join = one;
                            false
                        }
                        None => !matches!(*word, "alpha" | "luminance" | "match-source" | "no-clip"),
                    });
                    let text = words.collect::<Vec<_>>().join(" ");
                    joins.push(join);
                    text
                };
                let text = parts(value, b',').into_iter().map(layer).collect::<Vec<_>>().join(", ");
                let backs = Backs::read_mask(&text, units, base, current)?;
                self.mask = (backs.has_art()).then(|| Rc::new(Mask { backs, joins }));
            }
            "mask-composite" => self.mask_mut().joins = parts(value, b',').into_iter().map(Join::read).collect::<Option<Vec<_>>>()?,
            "mask-mode" | "mask-type" => {}
            _ => {
                let name = name.strip_prefix("mask-")?;
                let mut mask = self.mask.as_deref().cloned().unwrap_or_default();
                mask.backs.set(&format!("background-{name}"), value, units, base, current)?;
                self.mask = Some(Rc::new(mask));
            }
        }
        Some(())
    }

    fn mask_mut(&mut self) -> &mut Mask {
        Rc::make_mut(self.mask.get_or_insert_default())
    }

    pub fn copy(&mut self, name: &str, other: &Veil) {
        match name {
            "filter" => self.filters = other.filters.clone(),
            "backdrop-filter" => self.glass = other.glass.clone(),
            "clip-path" => self.cut = other.cut.clone(),
            "mix-blend-mode" => self.blend = other.blend,
            "isolation" => self.is_apart = other.is_apart,
            _ => self.mask = other.mask.clone(),
        }
    }

    pub fn show(&self, name: &str) -> Option<String> {
        let list = |all: &Option<Rc<[Filter]>>| all.as_ref().map_or("none".to_string(), |all| all.iter().map(Filter::show).collect::<Vec<_>>().join(" "));
        Some(match name {
            "filter" => list(&self.filters),
            "backdrop-filter" => list(&self.glass),
            "clip-path" => self.cut.as_ref().map_or("none".to_string(), |(cut, _)| cut.show()),
            "mix-blend-mode" => Blend::NAMES.iter().find(|(_, blend)| *blend == self.blend)?.0.to_string(),
            "isolation" => if self.is_apart { "isolate" } else { "auto" }.to_string(),
            _ => return None,
        })
    }

    /// Põe isto a `part` do caminho entre dois.
    pub fn blend(&mut self, name: &str, from: &Veil, to: &Veil, part: f32) {
        let list = |from: &Option<Rc<[Filter]>>, to: &Option<Rc<[Filter]>>| Some(Filter::between(from.as_deref().unwrap_or(&[]), to.as_deref().unwrap_or(&[]), part)).filter(|all| !all.is_empty());
        match name {
            "filter" => self.filters = list(&from.filters, &to.filters),
            "backdrop-filter" => self.glass = list(&from.glass, &to.glass),
            "clip-path" => {
                let both = from.cut.as_ref().zip(to.cut.as_ref()).filter(|((_, from), (_, to))| from == to);
                match both.and_then(|((from, edge), (to, _))| Some((Rc::new(from.between(to, part)?), *edge))) {
                    Some(cut) => self.cut = Some(cut),
                    None => self.copy(name, if part < 0.5 { from } else { to }),
                }
            }
            _ => self.copy(name, if part < 0.5 { from } else { to }),
        }
    }

    /// Não faz nada à caixa.
    pub fn is_idle(&self) -> bool {
        *self == Veil::default()
    }
}
