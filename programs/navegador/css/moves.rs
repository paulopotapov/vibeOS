//! O que se mexe numa página: as mudanças suaves (`transition`) e as animações com passos
//! escritos (`@keyframes`). Aqui sabe-se como está cada coisa numa certa altura; quem olha para
//! o relógio é o navegador.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::look::{is_pen, Backs, Ink, Look, Outline, Shadow, Stroke};
use super::turn::{self, Step};
use super::values::{mix, parts, words, Color, Length};
use super::veil::Veil;

/// A que velocidade se vai do princípio ao fim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Curve([f32; 4]),
    /// Aos saltos. Verdadeiro se o primeiro é logo no princípio.
    Steps(u32, bool),
}

impl Ease {
    const LINEAR: Self = Ease::Curve([0.0, 0.0, 1.0, 1.0]);
    const USUAL: Self = Ease::Curve([0.25, 0.1, 0.25, 1.0]);

    pub fn read(text: &str) -> Option<Self> {
        Some(match text {
            "linear" => Ease::LINEAR,
            "ease" => Ease::USUAL,
            "ease-in" => Ease::Curve([0.42, 0.0, 1.0, 1.0]),
            "ease-out" => Ease::Curve([0.0, 0.0, 0.58, 1.0]),
            "ease-in-out" => Ease::Curve([0.42, 0.0, 0.58, 1.0]),
            "step-start" => Ease::Steps(1, true),
            "step-end" => Ease::Steps(1, false),
            _ => match super::values::function(text)? {
                ("cubic-bezier", inside) => {
                    let all: Vec<f32> = parts(inside, b',').into_iter().filter_map(|part| part.trim().parse().ok()).collect();
                    let [x1, y1, x2, y2] = <[f32; 4]>::try_from(all).ok()?;
                    Ease::Curve([x1.clamp(0.0, 1.0), y1, x2.clamp(0.0, 1.0), y2])
                }
                ("steps", inside) => {
                    let (count, way) = inside.split_once(',').unwrap_or((inside, "end"));
                    Ease::Steps(count.trim().parse().ok().filter(|count| *count > 0)?, matches!(way.trim(), "start" | "jump-start" | "jump-both"))
                }
                // Uma lista de sítios por onde passa: vai a direito.
                ("linear", _) => Ease::LINEAR,
                _ => return None,
            },
        })
    }

    /// Quanto já se andou, se já passou esta parte do tempo.
    pub fn at(self, part: f32) -> f32 {
        let [x1, y1, x2, y2] = match self {
            Ease::Curve(points) => points,
            Ease::Steps(count, is_early) => {
                let step = (part * count as f32) as u32 + u32::from(is_early);
                return step.min(count) as f32 / count as f32;
            }
        };
        if (x1, x2) == (y1, y2) || part <= 0.0 || part >= 1.0 {
            return part.clamp(0.0, 1.0);
        }
        let curve = |a: f32, b: f32, t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
        // A curva sobe sempre: procura-se ao meio o sítio que dá este tempo.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..16 {
            let middle = (low + high) / 2.0;
            if curve(x1, x2, middle) < part { low = middle } else { high = middle }
        }
        curve(y1, y2, (low + high) / 2.0)
    }
}

/// O que uma etiqueta diz sobre como se mexe. As listas dão a volta quando são mais curtas do
/// que a dos nomes.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// O que muda devagar.
    what: Vec<Rc<str>>,
    /// As animações.
    names: Vec<Rc<str>>,
    /// Quanto dura, quanto espera (em milésimos) e a que velocidade: das mudanças e das animações.
    times: [Vec<f32>; 2],
    waits: [Vec<f32>; 2],
    eases: [Vec<Ease>; 2],
    counts: Vec<f32>,
    /// Se a primeira vez vai ao contrário, e se as vezes seguintes trocam.
    ways: Vec<(bool, bool)>,
    /// Se o aspeto já conta antes de começar, e se fica depois de acabar.
    fills: Vec<(bool, bool)>,
    is_paused: Vec<bool>,
}

impl Default for Motion {
    fn default() -> Self {
        let still = || Vec::from([0.0]);
        Motion {
            what: Vec::from(["all".into()]),
            names: Vec::new(),
            times: [still(), still()],
            waits: [still(), still()],
            eases: [Vec::from([Ease::USUAL]), Vec::from([Ease::USUAL])],
            counts: Vec::from([1.0]),
            ways: Vec::from([(false, false)]),
            fills: Vec::from([(false, false)]),
            is_paused: Vec::from([false]),
        }
    }
}

fn round<T: Copy>(all: &[T], at: usize) -> T {
    all[at % all.len()]
}

/// Um tempo, em milésimos.
fn time(text: &str) -> Option<f32> {
    let (number, unit) = if let Some(number) = text.strip_suffix("ms") { (number, 1.0) } else { (text.strip_suffix('s')?, 1000.0) };
    number.parse::<f32>().ok().map(|number| number * unit).filter(|time| time.is_finite())
}

fn way(text: &str) -> Option<(bool, bool)> {
    Some(match text {
        "normal" => (false, false),
        "reverse" => (true, false),
        "alternate" => (false, true),
        "alternate-reverse" => (true, true),
        _ => return None,
    })
}

fn fill(text: &str) -> Option<(bool, bool)> {
    Some(match text {
        "none" => (false, false),
        "backwards" => (true, false),
        "forwards" => (false, true),
        "both" => (true, true),
        _ => return None,
    })
}

fn count(text: &str) -> Option<f32> {
    if text == "infinite" { Some(f32::INFINITY) } else { text.parse().ok().filter(|count: &f32| *count >= 0.0 && count.is_finite()) }
}

impl Motion {
    pub fn set(&mut self, name: &str, value: &str) -> Option<()> {
        let all = parts(value, b',').into_iter().map(str::trim);
        fn list<'a, T>(all: impl Iterator<Item = &'a str>, read: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
            all.map(read).collect::<Option<Vec<T>>>().filter(|all| !all.is_empty())
        }
        let which = usize::from(name.starts_with("animation"));
        match name {
            "transition" => {
                let mut new = Motion { what: Vec::new(), ..Motion::default() };
                [&mut new.times[0], &mut new.waits[0]].into_iter().for_each(Vec::clear);
                new.eases[0].clear();
                for one in all {
                    let (mut what, mut times, mut ease) = ("all", Vec::new(), Ease::USUAL);
                    for word in words(one) {
                        if let Some(time) = time(word) {
                            times.push(time);
                        } else if let Some(own) = Ease::read(word) {
                            ease = own;
                        } else if word != "allow-discrete" && word != "normal" {
                            what = word;
                        }
                    }
                    new.what.push(what.into());
                    new.times[0].push(times.first().copied().unwrap_or(0.0));
                    new.waits[0].push(times.get(1).copied().unwrap_or(0.0));
                    new.eases[0].push(ease);
                }
                self.what = new.what;
                core::mem::swap(&mut self.times[0], &mut new.times[0]);
                core::mem::swap(&mut self.waits[0], &mut new.waits[0]);
                core::mem::swap(&mut self.eases[0], &mut new.eases[0]);
            }
            "animation" => {
                let own = Motion::default();
                (self.names, self.counts, self.ways, self.fills, self.is_paused) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
                (self.times[1], self.waits[1], self.eases[1]) = (Vec::new(), Vec::new(), Vec::new());
                for one in all {
                    let (mut name, mut times, mut ease, mut many, mut ways, mut fills, mut paused) = (None, Vec::new(), None, None, None, None, false);
                    for word in words(one) {
                        if let Some(time) = time(word) {
                            times.push(time);
                        } else if let Some(one) = Ease::read(word).filter(|_| ease.is_none()) {
                            ease = Some(one);
                        } else if let Some(one) = count(word).filter(|_| many.is_none()) {
                            many = Some(one);
                        } else if let Some(one) = way(word).filter(|_| ways.is_none()) {
                            ways = Some(one);
                        } else if let Some(one) = fill(word).filter(|_| fills.is_none()) {
                            fills = Some(one);
                        } else if matches!(word, "running" | "paused") {
                            paused = word == "paused";
                        } else {
                            name = Some(word);
                        }
                    }
                    self.names.push(name.unwrap_or("none").trim_matches(['"', '\'']).into());
                    self.times[1].push(times.first().copied().unwrap_or(0.0));
                    self.waits[1].push(times.get(1).copied().unwrap_or(0.0));
                    self.eases[1].push(ease.unwrap_or(own.eases[1][0]));
                    self.counts.push(many.unwrap_or(1.0));
                    self.ways.push(ways.unwrap_or_default());
                    self.fills.push(fills.unwrap_or_default());
                    self.is_paused.push(paused);
                }
            }
            "transition-property" => self.what = all.map(Rc::from).collect(),
            "animation-name" => self.names = all.map(|name| name.trim_matches(['"', '\'']).into()).collect(),
            "transition-duration" | "animation-duration" => self.times[which] = list(all, |text| if text == "auto" { Some(0.0) } else { time(text) })?,
            "transition-delay" | "animation-delay" => self.waits[which] = list(all, time)?,
            "transition-timing-function" | "animation-timing-function" => self.eases[which] = list(all, Ease::read)?,
            "animation-iteration-count" => self.counts = list(all, count)?,
            "animation-direction" => self.ways = list(all, way)?,
            "animation-fill-mode" => self.fills = list(all, fill)?,
            "animation-play-state" => self.is_paused = list(all, |text| Some(text == "paused"))?,
            _ => return None,
        }
        Some(())
    }

    /// O que `getComputedStyle` diz disto.
    pub fn show(&self, name: &str) -> Option<String> {
        let which = usize::from(name.starts_with("animation"));
        let seconds = |all: &[f32]| all.iter().map(|time| alloc::format!("{}s", time / 1000.0)).collect::<Vec<_>>().join(", ");
        Some(match name {
            "transition-property" => self.what.join(", "),
            "animation-name" if self.names.is_empty() => String::from("none"),
            "animation-name" => self.names.join(", "),
            "transition-duration" | "animation-duration" => seconds(&self.times[which]),
            "transition-delay" | "animation-delay" => seconds(&self.waits[which]),
            _ => return None,
        })
    }

    /// O que muda devagar: o quê, quanto tempo, quanto espera e a que velocidade.
    fn changes(&self) -> Vec<(&'static str, f32, f32, Ease)> {
        let mut found: Vec<(&'static str, f32, f32, Ease)> = Vec::new();
        for (at, name) in self.what.iter().enumerate() {
            let own = (round(&self.times[0], at).max(0.0), round(&self.waits[0], at), round(&self.eases[0], at));
            for group in groups(name) {
                // Se se disser duas vezes, vale a última.
                found.retain(|(other, ..)| other != group);
                found.push((group, own.0, own.1, own.2));
            }
        }
        found.retain(|(_, time, wait, _)| time + wait > 0.0);
        found
    }
}

/// O que sabe passar aos poucos de um valor para o outro.
const ALL: [&str; 34] = [
    "color", "background-color", "border-color", "border-width", "border-radius", "box-shadow", "opacity", "transform", "translate", "rotate", "scale", "width", "height",
    "min-width", "max-width", "min-height", "max-height", "margin", "padding", "inset", "font-size", "line-height", "gap", "pen", "visibility", "flex", "font-weight", "background-position", "background-size", "outline", "text-shadow",
    "filter", "backdrop-filter", "clip-path",
];

/// Os nomes daqui a que corresponde uma propriedade: um lado só conta como os quatro.
pub fn groups(name: &str) -> &'static [&'static str] {
    if let Some(at) = ALL.iter().position(|one| *one == name) {
        return &ALL[at..=at];
    }
    match name {
        "all" => &ALL,
        "background" => &["background-color", "background-image", "background-position", "background-size"],
        "background-image" => &["background-image"],
        "background-position-x" | "background-position-y" => &["background-position"],
        "border" => &["border-color", "border-width"],
        "top" | "right" | "bottom" | "left" => &["inset"],
        "font" | "-webkit-transform" => if name == "font" { &["font-size", "line-height", "font-weight"] } else { &["transform"] },
        "row-gap" | "column-gap" => &["gap"],
        "flex-grow" | "flex-shrink" | "flex-basis" => &["flex"],
        "display" => &["display"],
        "content" => &["content"],
        "z-index" => &["z-index"],
        "-webkit-filter" => &["filter"],
        "-webkit-backdrop-filter" => &["backdrop-filter"],
        "-webkit-clip-path" => &["clip-path"],
        "mix-blend-mode" => &["mix-blend-mode"],
        _ if name.trim_start_matches("-webkit-").starts_with("mask") => &["mask"],
        _ if is_pen(name) => &["pen"],
        _ if name.starts_with("outline") => &["outline"],
        _ if name.starts_with("margin") => &["margin"],
        _ if name.starts_with("padding") => &["padding"],
        _ if name.starts_with("inset") => &["inset"],
        _ if name.starts_with("border") && name.ends_with("radius") => &["border-radius"],
        _ if name.starts_with("border") && name.ends_with("color") => &["border-color"],
        _ if name.starts_with("border") => &["border-width", "border-color"],
        _ => &[],
    }
}

fn between(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// As sombras a meio do caminho. À lista mais curta juntam-se umas que não se veem.
pub fn cast(from: &[Shadow], to: &[Shadow], part: f32) -> Rc<[Shadow]> {
    let none = |other: &Shadow| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 0.0, color: other.color & 0xff_ffff, ..*other };
    let both = |at: usize| match (from.get(at), to.get(at)) {
        (Some(from), Some(to)) => Some((*from, *to)),
        (Some(from), None) => Some((*from, none(from))),
        (None, Some(to)) => Some((none(to), *to)),
        (None, None) => None,
    };
    let pairs: Vec<(Shadow, Shadow)> = (0..from.len().max(to.len())).filter_map(both).collect();
    // Uma sombra por dentro não se torna noutra por fora.
    if pairs.iter().any(|(from, to)| from.is_inside != to.is_inside) {
        return if part < 0.5 { from.into() } else { to.into() };
    }
    let mix = |(from, to): &(Shadow, Shadow)| Shadow {
        is_inside: from.is_inside,
        x: between(from.x, to.x, part),
        y: between(from.y, to.y, part),
        blur: between(from.blur, to.blur, part).max(0.0),
        spread: between(from.spread, to.spread, part),
        color: dye(from.color, to.color, part),
    };
    pairs.iter().map(mix).collect()
}

fn dye(from: Color, to: Color, part: f32) -> Color {
    if (0.0..=1.0).contains(&part) {
        return mix(to, from, part);
    }
    // Uma curva que salta para lá do fim também passa da cor, até onde houver.
    let one = |shift: u32| {
        let (from, to) = ((from >> shift & 255) as f32, (to >> shift & 255) as f32);
        ((between(from, to, part) + 0.5).clamp(0.0, 255.0) as u32) << shift
    };
    one(0) | one(8) | one(16) | one(24)
}

/// O mesmo para `translate`, `rotate` e `scale` sozinhos.
fn one_turn(from: &Look, to: &Look, at: usize, part: f32) -> Option<Step> {
    turn::between(from.moves[at].as_slice(), to.moves[at].as_slice(), part).pop()
}

impl Look {
    /// Põe isto entre `from` e `to`. `part` pode passar das pontas, se a curva saltar.
    fn blend(&mut self, group: &str, from: &Look, to: &Look, part: f32) {
        let clamped = part.clamp(0.0, 1.0);
        let least = |from: f32, to: f32| between(from, to, part).max(0.0);
        match group {
            "color" => self.letters.color = dye(from.letters.color, to.letters.color, part),
            "background-color" => {
                self.paper = dye(from.paper, to.paper, part);
            }
            "border-color" => {
                for side in 0..4 {
                    self.edge[side] = if (from.edge[side], to.edge[side]) == (None, None) { None } else { Some(dye(from.edge_color(side), to.edge_color(side), part)) };
                }
            }
            "border-width" => {
                for side in 0..4 {
                    self.border[side] = least(from.edge(side), to.edge(side));
                    self.lines[side] = if to.lines[side] == Stroke::None { from.lines[side] } else { to.lines[side] };
                }
            }
            "border-radius" => self.radius = [0, 1, 2, 3].map(|corner| [0, 1].map(|axis| from.radius[corner][axis].between(&to.radius[corner][axis], clamped))),
            "box-shadow" => self.shadows = cast(&from.shadows, &to.shadows, part),
            "text-shadow" => self.letters.shadows = cast(&from.letters.shadows, &to.letters.shadows, part),
            "outline" => {
                let line = if to.outline.line == Stroke::None { from.outline.line } else { to.outline.line };
                let width = |look: &Look| if look.outline.line == Stroke::None { 0.0 } else { look.outline.width };
                let ink = |look: &Look| look.outline.color.unwrap_or(look.letters.color);
                self.outline = Outline { width: least(width(from), width(to)), line, color: Some(dye(ink(from), ink(to), part)), away: between(from.outline.away, to.outline.away, part) };
            }
            "opacity" => self.opacity = between(from.opacity, to.opacity, part).clamp(0.0, 1.0),
            "filter" | "backdrop-filter" | "clip-path" => {
                let (usual, mut veil) = (Veil::default(), self.veil.as_deref().cloned().unwrap_or_default());
                veil.blend(group, from.veil.as_deref().unwrap_or(&usual), to.veil.as_deref().unwrap_or(&usual), part);
                self.veil = (!veil.is_idle()).then(|| Rc::new(veil));
            }
            "transform" => self.turns = turn::between(&from.turns, &to.turns, part),
            "translate" => self.moves[0] = one_turn(from, to, 0, part),
            "rotate" => self.moves[1] = one_turn(from, to, 1, part),
            "scale" => self.moves[2] = one_turn(from, to, 2, part),
            "width" => self.width[0] = from.width[0].between(&to.width[0], part),
            "min-width" => self.width[1] = from.width[1].between(&to.width[1], part),
            "max-width" => self.width[2] = from.width[2].between(&to.width[2], part),
            "height" => self.height[0] = from.height[0].between(&to.height[0], part),
            "min-height" => self.height[1] = from.height[1].between(&to.height[1], part),
            "max-height" => self.height[2] = from.height[2].between(&to.height[2], part),
            "margin" => self.margin = [0, 1, 2, 3].map(|side| from.margin[side].between(&to.margin[side], part)),
            "padding" => self.padding = [0, 1, 2, 3].map(|side| from.padding[side].between(&to.padding[side], part)),
            "inset" => self.inset = [0, 1, 2, 3].map(|side| from.inset[side].between(&to.inset[side], part)),
            "gap" => self.gap = [0, 1].map(|side| from.gap[side].between(&to.gap[side], part)),
            "font-size" => self.letters.size = least(from.letters.size, to.letters.size),
            "font-weight" => self.letters.weight = between(f32::from(from.letters.weight), f32::from(to.letters.weight), clamped) as u16,
            "line-height" => {
                use super::look::Tall;
                self.letters.tall = match (from.letters.tall, to.letters.tall) {
                    (Tall::Times(from), Tall::Times(to)) => Tall::Times(least(from, to)),
                    (Tall::Points(from), Tall::Points(to)) => Tall::Points(least(from, to)),
                    (from, to) => if part < 0.5 { from } else { to },
                };
            }
            "flex" => {
                (self.grow, self.shrink) = (least(from.grow, to.grow), least(from.shrink, to.shrink));
                self.basis = from.basis.between(&to.basis, part);
            }
            // Só está escondido numa ponta, e nunca pelo caminho.
            "visibility" => self.letters.is_visible = if clamped <= 0.0 { from.letters.is_visible } else if clamped >= 1.0 { to.letters.is_visible } else { from.letters.is_visible || to.letters.is_visible },
            "pen" => {
                let (a, b) = (&from.letters.pen, &to.letters.pen);
                let mut pen = if part < 0.5 { (**a).clone() } else { (**b).clone() };
                let ink = |from: &Option<Ink>, to: &Option<Ink>, usual: &Option<Ink>| match (from, to) {
                    (Some(Ink::Color(from)), Some(Ink::Color(to))) => Some(Ink::Color(dye(*from, *to, part))),
                    _ => usual.clone(),
                };
                let number = |from: Option<f32>, to: Option<f32>, usual: f32| from.or(to).map(|_| between(from.unwrap_or(usual), to.unwrap_or(usual), part));
                (pen.fill, pen.stroke, pen.stop) = (ink(&a.fill, &b.fill, &pen.fill), ink(&a.stroke, &b.stroke, &pen.stroke), ink(&a.stop, &b.stop, &pen.stop));
                pen.width = number(a.width, b.width, 1.0).map(|width| width.max(0.0));
                pen.dash_start = number(a.dash_start, b.dash_start, 0.0);
                pen.fill_alpha = number(a.fill_alpha, b.fill_alpha, 1.0).map(|alpha| alpha.clamp(0.0, 1.0));
                pen.stroke_alpha = number(a.stroke_alpha, b.stroke_alpha, 1.0).map(|alpha| alpha.clamp(0.0, 1.0));
                if let (Some(from), Some(to)) = (&a.dashes, &b.dashes) {
                    if from.len() == to.len() {
                        pen.dashes = Some(from.iter().zip(to.iter()).map(|(from, to)| least(*from, *to)).collect());
                    }
                }
                self.letters.pen = Rc::new(pen);
            }
            "background-position" | "background-size" => {
                let usual = Backs::default();
                let (a, b) = (from.backs.as_deref().unwrap_or(&usual), to.backs.as_deref().unwrap_or(&usual));
                let own = self.backs.as_deref().unwrap_or(&usual).moved(a, b, part);
                self.backs = Some(Rc::new(own));
            }
            _ => self.copy(group, if part < 0.5 { from } else { to }),
        }
    }

    fn has_same(&self, group: &str, other: &Look) -> bool {
        match group {
            "color" => self.letters.color == other.letters.color,
            "opacity" => self.opacity == other.opacity,
            "background-color" => self.paper == other.paper,
            "border-color" => (0..4).all(|side| self.edge(side) == 0.0 && other.edge(side) == 0.0 || self.edge_color(side) == other.edge_color(side)),
            "border-width" => (0..4).all(|side| self.edge(side) == other.edge(side)),
            _ => {
                let mut copy = self.clone();
                copy.copy(group, other);
                copy == *self
            }
        }
    }

    /// Há um caminho entre os dois? De `auto` para uma medida, por exemplo, não há.
    fn can_reach(&self, group: &str, other: &Look) -> bool {
        let is_known = |a: &Length, b: &Length| matches!((a, b), (Length::Sum(..), Length::Sum(..))) || a == b;
        match group {
            "width" => is_known(&self.width[0], &other.width[0]),
            "min-width" => is_known(&self.width[1], &other.width[1]),
            "max-width" => is_known(&self.width[2], &other.width[2]),
            "height" => is_known(&self.height[0], &other.height[0]),
            "min-height" => is_known(&self.height[1], &other.height[1]),
            "max-height" => is_known(&self.height[2], &other.height[2]),
            "inset" => (0..4).all(|side| is_known(&self.inset[side], &other.inset[side])),
            "margin" => (0..4).all(|side| is_known(&self.margin[side], &other.margin[side])),
            _ => ALL.contains(&group),
        }
    }
}

/// O que uma animação faz a uma coisa: como ela está em cada altura, de 0 a 1.
#[derive(Clone)]
pub struct Track {
    pub group: &'static str,
    pub stops: Vec<(f32, Rc<Look>, Option<Ease>)>,
}

/// Uma mudança a meio.
#[derive(Clone)]
struct Run {
    group: &'static str,
    from: Rc<Look>,
    since: f32,
    time: f32,
    ease: Ease,
    /// Se vinha a meio de outra ao contrário, quanto do caminho é que isto é.
    share: f32,
}

impl Run {
    fn part(&self, now: f32) -> f32 {
        if now < self.since { 0.0 } else if self.time <= 0.0 { 1.0 } else { ((now - self.since) / self.time).min(1.0) }
    }
}

#[derive(Clone)]
struct Play {
    name: Rc<str>,
    since: f32,
    /// Quando parou, se estiver parada.
    held: Option<f32>,
    tracks: Vec<Track>,
    has_begun: bool,
    is_over: bool,
}

/// Uma coisa que se mexe ou se pode mexer.
#[derive(Clone)]
struct Moving {
    /// Como a página quer que ela esteja, e como está.
    aim: Rc<Look>,
    shown: Rc<Look>,
    runs: Vec<Run>,
    plays: Vec<Play>,
    turn: u32,
}

/// Algo que acabou ou começou, e que os programas da página podem querer saber.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub node: usize,
    /// Zero é a etiqueta, e os outros são o que se inventou antes e depois.
    pub part: u8,
    pub event: &'static str,
    pub name: Rc<str>,
    /// Quanto durou, em segundos.
    pub time: f32,
}

/// Tudo o que se mexe numa página.
#[derive(Clone, Default)]
pub struct Moves {
    all: BTreeMap<(usize, u8), Moving>,
    turn: u32,
    /// Quando começou a contar: os milésimos de muitos dias não cabem bem num número destes.
    start: Option<u64>,
    now: f32,
    pub told: Vec<Told>,
    /// É para o papel: as mudanças e as animações que têm fim já acabaram.
    pub is_still: bool,
}

impl Moves {
    /// Vai começar uma volta à página toda.
    pub fn begin(&mut self, time: u64) {
        self.tick(time);
        self.turn = self.turn.wrapping_add(1);
    }

    fn tick(&mut self, time: u64) {
        let start = *self.start.get_or_insert(time);
        self.now = time.saturating_sub(start) as f32;
    }

    /// Acabou a volta: o que não se encontrou já não está na página.
    pub fn end(&mut self) {
        let turn = self.turn;
        self.all.retain(|_, one| one.turn == turn);
        if self.all.is_empty() {
            self.start = None;
        }
    }

    pub fn forget(&mut self, node: usize) {
        (0..3).for_each(|part| _ = self.all.remove(&(node, part)));
    }

    /// A página quer que isto esteja assim. Devolve como está agora, a caminho disso.
    pub fn aim(&mut self, key: (usize, u8), aim: &Rc<Look>, tracks: &dyn Fn(&str, &Look) -> Vec<Track>) -> Rc<Look> {
        let (now, turn, is_still) = (self.now, self.turn, self.is_still);
        let motion = aim.motion.as_deref();
        let Some(one) = self.all.get_mut(&key) else {
            let Some(motion) = motion else { return aim.clone() };
            let mut one = Moving { aim: aim.clone(), shown: aim.clone(), runs: Vec::new(), plays: Vec::new(), turn };
            one.start_plays(motion, now, tracks);
            one.shown = one.look(now, is_still);
            let shown = one.shown.clone();
            self.all.insert(key, one);
            return shown;
        };
        one.turn = turn;
        let changes = motion.filter(|_| !is_still).map_or_else(Vec::new, Motion::changes);
        if !Rc::ptr_eq(&one.aim, aim) && one.aim != *aim {
            let mut before = None;
            let was = one.runs.len();
            for (group, time, wait, ease) in &changes {
                if one.aim.has_same(group, aim) {
                    continue;
                }
                let before = before.get_or_insert_with(|| one.changed(now)).clone();
                let old = one.runs.iter().take(was).position(|run| run.group == *group);
                // Quem volta para trás a meio só demora o que já tinha andado.
                let share = old.map(|at| &one.runs[at]).filter(|run| run.from.has_same(group, aim)).map_or(1.0, |run| {
                    let part = run.ease.at(run.part(now));
                    (part * run.share + 1.0 - run.share).clamp(0.0, 1.0)
                });
                if !before.can_reach(group, aim) || before.has_same(group, aim) {
                    if let Some(at) = old {
                        one.runs[at].time = -1.0;
                    }
                    continue;
                }
                let run = Run { group, since: now + if *wait < 0.0 { wait * share } else { *wait }, time: time * share, ease: *ease, share, from: before };
                match old {
                    Some(at) => one.runs[at] = run,
                    None => one.runs.push(run),
                }
            }
            one.runs.retain(|run| run.time >= 0.0 && (one.aim.has_same(run.group, aim) || changes.iter().any(|(group, ..)| *group == run.group)));
        }
        if changes.is_empty() {
            one.runs.clear();
        }
        one.aim = aim.clone();
        match motion {
            Some(motion) => one.start_plays(motion, now, tracks),
            None => one.plays.clear(),
        }
        one.shown = one.look(now, is_still);
        let shown = one.shown.clone();
        if motion.is_none() {
            self.all.remove(&key);
        }
        shown
    }

    /// Passou o tempo. Devolve o que mudou de aspeto: quem é, como estava e como está.
    pub fn step(&mut self, time: u64) -> Vec<((usize, u8), Rc<Look>, Rc<Look>)> {
        self.tick(time);
        let now = self.now;
        let mut found = Vec::new();
        for (key, one) in &mut self.all {
            if one.runs.is_empty() && one.plays.iter().all(|play| play.is_over || play.held.is_some()) {
                continue;
            }
            let tell = |event: &'static str, name: &str, time: f32| Told { node: key.0, part: key.1, event, name: name.into(), time: time / 1000.0 };
            let shown = one.look(now, false);
            for run in one.runs.iter().filter(|run| run.part(now) >= 1.0) {
                self.told.push(tell("transitionend", run.group, run.time));
            }
            one.runs.retain(|run| run.part(now) < 1.0);
            if let Some(motion) = one.aim.motion.clone() {
                for (at, play) in one.plays.iter_mut().enumerate() {
                    let (time, wait, count) = (round(&motion.times[1], at), round(&motion.waits[1], at), round(&motion.counts, at));
                    if play.held.is_some() || play.is_over || now < play.since + wait || play.tracks.is_empty() {
                        continue;
                    }
                    if !core::mem::replace(&mut play.has_begun, true) {
                        self.told.push(tell("animationstart", &play.name, 0.0));
                    }
                    if now >= play.since + wait + time * count || time <= 0.0 {
                        play.is_over = true;
                        self.told.push(tell("animationend", &play.name, if time <= 0.0 { 0.0 } else { time * count }));
                    }
                }
            }
            if shown != one.shown {
                found.push((*key, core::mem::replace(&mut one.shown, shown.clone()), shown));
            }
        }
        found
    }

    /// As etiquetas que podem estar a mexer-se.
    pub fn movers(&self) -> impl Iterator<Item = usize> + '_ {
        self.all.iter().filter(|(_, one)| !one.runs.is_empty() || one.plays.iter().any(|play| !play.is_over && play.held.is_none())).map(|(key, _)| key.0)
    }

    /// Quanto falta para haver alguma coisa a mexer-se. Nada se estiver tudo parado.
    pub fn next(&self, time: u64) -> Option<u64> {
        let now = time.saturating_sub(self.start?) as f32;
        let runs = self.all.values().flat_map(|one| &one.runs).map(|run| run.since - now);
        let plays = self.all.values().filter_map(|one| Some((one, one.aim.motion.as_deref()?))).flat_map(|(one, motion)| {
            let waiting = move |(at, play): (usize, &Play)| (!play.is_over && play.held.is_none() && !play.tracks.is_empty()).then(|| play.since + round(&motion.waits[1], at) - now);
            one.plays.iter().enumerate().filter_map(waiting)
        });
        runs.chain(plays).reduce(f32::min).map(|left| left.max(0.0) as u64)
    }
}

impl Moving {
    fn start_plays(&mut self, motion: &Motion, now: f32, tracks: &dyn Fn(&str, &Look) -> Vec<Track>) {
        let mut old = core::mem::take(&mut self.plays);
        for (at, name) in motion.names.iter().enumerate() {
            let mut play = match old.iter().position(|play| play.name == *name) {
                Some(at) => old.swap_remove(at),
                None => Play { name: name.clone(), since: now, held: None, tracks: Vec::new(), has_begun: false, is_over: false },
            };
            play.tracks = if &**name == "none" { Vec::new() } else { tracks(name, &self.aim) };
            match (round(&motion.is_paused, at), play.held) {
                (true, None) => play.held = Some(now),
                (false, Some(held)) => (play.since, play.held) = (play.since + now - held, None),
                _ => {}
            }
            self.plays.push(play);
        }
    }

    /// Como está por causa das mudanças, sem as animações.
    fn changed(&self, now: f32) -> Rc<Look> {
        if self.runs.is_empty() {
            return self.aim.clone();
        }
        let mut look = (*self.aim).clone();
        for run in &self.runs {
            look.blend(run.group, &run.from, &self.aim, run.ease.at(run.part(now)));
        }
        Rc::new(look)
    }

    /// `is_still` é no papel: o que ia acabar já acabou, e o resto fica como está.
    fn look(&self, now: f32, is_still: bool) -> Rc<Look> {
        let mut look = self.changed(now);
        let Some(motion) = self.aim.motion.as_deref() else { return look };
        for (at, play) in self.plays.iter().enumerate() {
            let ease = round(&motion.eases[1], at);
            let is_done = is_still && play.held.is_none() && round(&motion.counts, at).is_finite();
            let Some(part) = motion.place(at, if is_done { f32::MAX } else { play.held.unwrap_or(now) - play.since }) else { continue };
            for track in &play.tracks {
                let after = track.stops.iter().position(|(stop, ..)| *stop > part || part >= 1.0 && *stop >= 1.0).unwrap_or(track.stops.len() - 1).max(1);
                let (Some((from_at, from, own)), Some((to_at, to, _))) = (track.stops.get(after - 1), track.stops.get(after)) else { continue };
                let inside = if to_at > from_at { ((part - from_at) / (to_at - from_at)).clamp(0.0, 1.0) } else { 1.0 };
                Rc::make_mut(&mut look).blend(track.group, from, to, own.unwrap_or(ease).at(inside));
            }
        }
        look
    }
}

impl Motion {
    /// Em que sítio do caminho vai a animação número `at`, `passed` milésimos depois de aparecer.
    fn place(&self, at: usize, passed: f32) -> Option<f32> {
        let (time, count, (is_back, swaps), (before, after)) = (round(&self.times[1], at), round(&self.counts, at), round(&self.ways, at), round(&self.fills, at));
        let passed = passed - round(&self.waits[1], at);
        let turned = |turn: u32, part: f32| if is_back != (swaps && turn % 2 == 1) { 1.0 - part } else { part };
        if passed < 0.0 {
            return before.then(|| turned(0, 0.0));
        }
        if time <= 0.0 || passed >= time * count {
            if !after || count <= 0.0 {
                return after.then(|| turned(0, 0.0));
            }
            let count = count.min(1.0e6);
            let whole = count as u32;
            return Some(if count > whole as f32 { turned(whole, count - whole as f32) } else { turned(whole - 1, 1.0) });
        }
        let turns = passed / time;
        Some(turned(turns as u32, turns - turns as u32 as f32))
    }
}
