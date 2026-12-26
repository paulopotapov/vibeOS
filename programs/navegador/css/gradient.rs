//! Os degradês das folhas de estilo: a direito, em roda e à volta de um ponto, com as cores que a
//! página quiser. Aqui leem-se e fazem-se as contas; quem os pinta é `navegador/gradient.rs`.

use alloc::vec::Vec;

use super::super::maths;
use super::look::{degrees, Spread};
use super::values::{color, in_oklab, function, length, parts, plain, uncurved, curved, words, Color, Length, Units};

/// Cores a mais do que isto não se guardam.
const MAX_STOPS: usize = 256;
/// Em quantos bocados se parte uma mudança que não vai a direito de uma cor à outra.
const PIECES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    form: Form,
    stops: Vec<Stop>,
    /// Recomeça depois da última cor.
    repeats: bool,
    space: Space,
}

#[derive(Clone, Debug, PartialEq)]
enum Form {
    /// A direito, para este ângulo (em graus; zero é para cima).
    Line(f32),
    /// A direito, para um canto: 1 é para a direita e para baixo.
    Corner(f32, f32),
    /// À antiga ia mesmo de um canto ao outro, sem olhar para a cor do meio.
    Across(f32, f32),
    /// Do centro para fora.
    Ring { is_circle: bool, reach: Reach, at: [Length; 2] },
    /// À volta do centro, a começar neste ângulo.
    Turn(f32, [Length; 2]),
}

/// Até onde vai um degradê em roda.
#[derive(Clone, Debug, PartialEq)]
enum Reach {
    Side { is_far: bool },
    Corner { is_far: bool },
    Sizes([Length; 2]),
}

/// Uma cor e o sítio dela. Sem cor, é onde a mudança vai a meio.
#[derive(Clone, Debug, PartialEq)]
struct Stop {
    color: Option<Color>,
    /// As cores que o ecrã não sabe mostrar também se misturam: os números delas em Oklab.
    exact: Option<[f32; 3]>,
    at: Option<Length>,
}

/// As contas com que se passa de uma cor a outra.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Space {
    /// As de sempre.
    Usual,
    Light,
    Oklab,
    /// Por matizes: se é o das páginas antigas, e que caminho faz à volta da roda das cores.
    Wheel { is_old: bool, path: Path },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Path {
    Shorter,
    Longer,
    Up,
    Down,
}

/// Uma cor em contas: vermelho, verde, azul e quanto tapa, de 0 a 1.
type Tone = [f32; 4];

/// Onde está cada ponto de uma caixa num degradê: 0 é a primeira cor e 1 a última.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// O valor no canto da caixa, e quanto muda por cada ponto para a direita e para baixo.
    Line { start: f32, across: f32, down: f32 },
    /// O centro, e quanto se anda por cada ponto para cada lado.
    Ring { center: (f32, f32), across: f32, down: f32 },
    /// O centro, e onde começa, em voltas.
    Turn { center: (f32, f32), from: f32 },
}

/// Um degradê já com as medidas de uma caixa.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub way: Way,
    /// Por ordem, com o sítio de cada cor.
    pub stops: Vec<(f32, Tone)>,
    pub repeats: bool,
}

/// `to bottom right`, só com as palavras dos lados.
fn sides(words: &[&str]) -> Option<(f32, f32)> {
    let (mut x, mut y) = (0.0, 0.0);
    for word in words {
        let (own, to) = match *word {
            "left" => (&mut x, -1.0),
            "right" => (&mut x, 1.0),
            "top" => (&mut y, -1.0),
            "bottom" => (&mut y, 1.0),
            _ => return None,
        };
        if core::mem::replace(own, to) != 0.0 {
            return None;
        }
    }
    (x != 0.0 || y != 0.0).then_some((x, y))
}

fn toward((x, y): (f32, f32)) -> Form {
    match (x, y) {
        (0.0, y) => Form::Line(if y < 0.0 { 0.0 } else { 180.0 }),
        (x, 0.0) => Form::Line(if x < 0.0 { 270.0 } else { 90.0 }),
        (x, y) => Form::Corner(x, y),
    }
}

/// O que vem antes das cores: `circle at top`, `45deg`, `from 90deg in oklch`...
fn form(name: &str, text: &str, units: &Units) -> Option<Form> {
    let words = words(text);
    let (words, at) = match words.iter().position(|word| *word == "at") {
        Some(at) => (&words[..at], Spread::place(&words[at + 1..].join(" "), units).filter(|_| at + 1 < words.len())?),
        None => (&words[..], [Length::Sum(0.0, 0.5), Length::Sum(0.0, 0.5)]),
    };
    Some(match name {
        "linear" => match words {
            [] => Form::Line(180.0),
            ["to", rest @ ..] => toward(sides(rest)?),
            [angle] => Form::Line(degrees(angle)?),
            _ => return None,
        },
        // À antiga dizia-se de onde vem, e os ângulos andavam ao contrário.
        "-webkit-linear" => match words {
            [angle] if degrees(angle).is_some() => Form::Line(90.0 - degrees(angle)?),
            [] => Form::Line(180.0),
            rest => match toward(sides(rest).map(|(x, y)| (-x, -y))?) {
                Form::Corner(x, y) => Form::Across(x, y),
                form => form,
            },
        },
        "conic" => match words {
            [] => Form::Turn(0.0, at),
            ["from", angle] => Form::Turn(degrees(angle)?, at),
            _ => return None,
        },
        "radial" => {
            let (mut is_circle, mut reach, mut sizes) = (None, None, Vec::new());
            for word in words {
                match *word {
                    "circle" | "ellipse" if is_circle.is_none() => is_circle = Some(*word == "circle"),
                    "closest-side" | "farthest-side" if reach.is_none() => reach = Some(Reach::Side { is_far: *word == "farthest-side" }),
                    "closest-corner" | "farthest-corner" if reach.is_none() => reach = Some(Reach::Corner { is_far: *word == "farthest-corner" }),
                    _ => sizes.push(length(word, units).filter(|length| !matches!(length, Length::Auto | Length::Least | Length::Most | Length::Fit))?),
                }
            }
            match (&sizes[..], &reach, is_circle) {
                ([], reach, is_circle) => Form::Ring { is_circle: is_circle.unwrap_or(false), reach: reach.clone().unwrap_or(Reach::Corner { is_far: true }), at },
                ([size], None, None | Some(true)) if !size.is_part() => Form::Ring { is_circle: true, reach: Reach::Sizes([size.clone(), size.clone()]), at },
                ([wide, tall], None, None | Some(false)) => Form::Ring { is_circle: false, reach: Reach::Sizes([wide.clone(), tall.clone()]), at },
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn space(words: &[&str]) -> Option<Space> {
    let (name, path) = match words {
        [name] => (*name, Path::Shorter),
        [name, path, "hue"] => (*name, match *path {
            "shorter" => Path::Shorter,
            "longer" => Path::Longer,
            "increasing" => Path::Up,
            "decreasing" => Path::Down,
            _ => return None,
        }),
        _ => return None,
    };
    Some(match name {
        "srgb" => Space::Usual,
        "srgb-linear" | "xyz" | "xyz-d50" | "xyz-d65" => Space::Light,
        // Uma é quase igual à outra.
        "oklab" | "lab" => Space::Oklab,
        "oklch" | "lch" => Space::Wheel { is_old: false, path },
        "hsl" | "hwb" => Space::Wheel { is_old: true, path },
        _ => return None,
    })
}

impl Gradient {
    /// Lê um degradê. Nada se não for nenhum, ou se tiver alguma coisa que não se perceba.
    pub fn read(text: &str, current: Color, units: &Units) -> Option<Gradient> {
        let (name, inside) = function(text)?;
        let name = name.strip_suffix("-gradient")?;
        let (name, repeats) = match name.strip_prefix("repeating-").or_else(|| name.strip_prefix("-webkit-repeating-")) {
            Some(rest) => (if name.starts_with('-') && rest == "linear" { "-webkit-linear" } else { rest }, true),
            None => (name, false),
        };
        let mut all = parts(inside, b',');
        let first = *all.first()?;
        let is_dye = |text: &str| words(text).iter().any(|word| color(word, current).is_some());
        // Uma medida sozinha não pode vir em primeiro: o que lá está é como ele é.
        let mut given = None;
        let form = if is_dye(first) {
            form(name, "", units)?
        } else {
            all.remove(0);
            let mut words = words(first);
            if let Some(at) = words.iter().position(|word| *word == "in") {
                // Acaba no que já não é um caminho.
                let end = (at + 2 + if words.last() == Some(&"hue") || words.get(at + 3) == Some(&"hue") { 2 } else { 0 }).min(words.len());
                given = Some(space(&words[at + 1..end])?);
                words.drain(at..end);
            }
            form(name, &words.join(" "), units)?
        };
        let is_turn = matches!(form, Form::Turn(..));
        let place = |word: &str| {
            if !is_turn {
                return length(word, units).filter(|length| matches!(length, Length::Sum(..) | Length::Pick(..)));
            }
            match word.strip_suffix('%') {
                Some(_) => length(word, units),
                None => plain(word).filter(|number| *number == 0.0).or_else(|| degrees(word)).map(|angle| Length::Sum(0.0, angle / 360.0)),
            }
        };
        let mut stops: Vec<Stop> = Vec::new();
        // As cores escritas à moda nova misturam-se de outra maneira, se a página não disser qual.
        let mut is_new = false;
        for part in &all {
            let (mut own, mut exact, mut places) = (None, None, Vec::new());
            for word in words(part) {
                match color(word, current) {
                    Some(dye) if own.is_none() => {
                        own = Some(dye);
                        exact = in_oklab(word);
                        is_new |= ["oklch(", "oklab(", "lch(", "lab(", "color(", "color-mix("].iter().any(|name| word.starts_with(name));
                    }
                    Some(_) => return None,
                    None => places.push(place(word)?),
                }
            }
            match (own, places.len()) {
                (Some(_), 0) => stops.push(Stop { color: own, exact, at: None }),
                (Some(_), 1 | 2) | (None, 1) => stops.extend(places.into_iter().map(|at| Stop { color: own, exact, at: Some(at) })),
                _ => return None,
            }
        }
        // O meio de uma mudança só pode estar entre duas cores.
        let is_lost = |at: usize| stops[at].color.is_none() && (at == 0 || stops.get(at + 1).is_none_or(|next| next.color.is_none()));
        if stops.is_empty() || stops.len() > MAX_STOPS || (0..stops.len()).any(is_lost) || all.len() < 2 && stops.len() < 2 {
            return None;
        }
        let space = given.unwrap_or(if is_new { Space::Oklab } else { Space::Usual });
        Some(Gradient { form, stops, repeats, space })
    }

    /// Mais ou menos a cor que tem ao todo, para se saber o que fica por trás das letras.
    pub fn middle(&self) -> Color {
        let all: Vec<Tone> = self.stops.iter().filter_map(|stop| stop.color).map(tone).collect();
        let sum = |at: usize| all.iter().map(|one| if at == 3 { one[3] } else { one[at] * one[3] }).sum::<f32>();
        let alpha = sum(3).max(1e-6);
        flat([sum(0) / alpha, sum(1) / alpha, sum(2) / alpha, sum(3) / all.len().max(1) as f32])
    }

    /// As contas todas para uma caixa deste tamanho.
    pub fn ready(&self, (w, h): (f32, f32)) -> Ready {
        let center = |at: &[Length; 2]| (at[0].or_zero(w), at[1].or_zero(h));
        // Quantos pontos vão da primeira cor à última, para as que têm o sítio em pontos.
        let (way, long) = match &self.form {
            Form::Line(_) | Form::Corner(..) | Form::Across(..) => {
                let (x, y) = match self.form {
                    // A linha do meio passa pelos outros dois cantos.
                    Form::Corner(x, y) => {
                        let far = maths::sqrt32(w * w + h * h).max(1e-6);
                        (x * h / far, y * w / far)
                    }
                    Form::Across(x, y) => {
                        let far = maths::sqrt32(w * w + h * h).max(1e-6);
                        (x * w / far, y * h / far)
                    }
                    Form::Line(angle) => {
                        let angle = f64::from(angle) * core::f64::consts::PI / 180.0;
                        (maths::sin(angle) as f32, -maths::cos(angle) as f32)
                    }
                    _ => (0.0, 1.0),
                };
                // Os ângulos certos têm de dar contas certas.
                let clean = |value: f32| if value.abs() < 1e-6 { 0.0 } else { value };
                let (x, y) = (clean(x), clean(y));
                let long = ((w * x).abs() + (h * y).abs()).max(1e-6);
                let (across, down) = (x / long, y / long);
                (Way::Line { start: 0.5 - w / 2.0 * across - h / 2.0 * down, across, down }, long)
            }
            Form::Ring { is_circle, reach, at } => {
                let (x, y) = center(at);
                let (left, top) = ((x.abs(), (w - x).abs()), (y.abs(), (h - y).abs()));
                let pick = |is_far: bool, (a, b): (f32, f32)| if is_far { a.max(b) } else { a.min(b) };
                let (rx, ry) = match reach {
                    Reach::Sizes([wide, tall]) => (wide.or_zero(w).max(0.0), tall.or_zero(h).max(0.0)),
                    Reach::Side { is_far } => {
                        let (rx, ry) = (pick(*is_far, left), pick(*is_far, top));
                        let both = pick(*is_far, (rx, ry));
                        if *is_circle { (both, both) } else { (rx, ry) }
                    }
                    Reach::Corner { is_far } => {
                        let (dx, dy) = (pick(*is_far, left), pick(*is_far, top));
                        let far = maths::sqrt32(dx * dx + dy * dy);
                        // A elipse que toca nos lados, esticada até passar pelo canto.
                        let (rx, ry) = (dx, dy);
                        let grow = core::f32::consts::SQRT_2;
                        if *is_circle { (far, far) } else { (rx * grow, ry * grow) }
                    }
                };
                // Uma roda sem tamanho é toda da última cor.
                let (rx, ry) = if rx < 1e-3 || ry < 1e-3 { (1e-3, 1e-3) } else { (rx, ry) };
                (Way::Ring { center: (x, y), across: 1.0 / rx, down: 1.0 / ry }, rx)
            }
            Form::Turn(from, at) => (Way::Turn { center: center(at), from: from / 360.0 }, 1.0),
        };
        Ready { way, stops: self.laid(long), repeats: self.repeats }
    }

    /// As cores por ordem, cada uma no sítio dela.
    fn laid(&self, long: f32) -> Vec<(f32, Tone)> {
        let count = self.stops.len();
        let mut places: Vec<Option<f32>> = self.stops.iter().map(|stop| stop.at.as_ref().map(|at| at.or_zero(long) / long)).collect();
        // Sem sítio, a primeira fica no princípio, a última no fim e as outras a distâncias iguais.
        places[0].get_or_insert(0.0);
        places[count - 1].get_or_insert(1.0);
        let mut most = f32::MIN;
        for place in places.iter_mut().flatten() {
            most = most.max(*place);
            *place = most;
        }
        let mut known = (0, places[0].unwrap_or(0.0));
        for at in 1..count {
            let Some(place) = places[at] else { continue };
            for empty in known.0 + 1..at {
                places[empty] = Some(known.1 + (place - known.1) * (empty - known.0) as f32 / (at - known.0) as f32);
            }
            known = (at, place);
        }
        let mut out: Vec<(f32, Tone)> = Vec::new();
        let (mut hint, mut before) = (None, None);
        for (stop, place) in self.stops.iter().zip(places) {
            let place = place.unwrap_or(0.0);
            let Some(color) = stop.color else {
                hint = Some(place);
                continue;
            };
            let to = tone(color);
            if let Some((start, from)) = out.last().copied() {
                self.between(&mut out, (start, from, before), (place, to, stop.exact), hint.take());
            }
            out.push((place, to));
            before = stop.exact;
        }
        out
    }

    /// O que vai entre duas cores, quando a mudança não é a direito.
    fn between(&self, out: &mut Vec<(f32, Tone)>, (start, from, exact): (f32, Tone, Option<[f32; 3]>), (end, to, other): (f32, Tone, Option<[f32; 3]>), hint: Option<f32>) {
        let wide = end - start;
        let middle = hint.map_or(0.5, |hint| if wide > 0.0 { ((hint - start) / wide).clamp(0.0, 1.0) } else { 0.5 });
        if self.space == Space::Usual && (middle - 0.5).abs() < 1e-4 || wide <= 0.0 {
            return;
        }
        if middle <= 0.0 {
            return out.push((start, to));
        }
        if middle >= 1.0 {
            return out.push((end, from));
        }
        let power = maths::ln(0.5) / maths::ln(f64::from(middle));
        let (a, b) = (self.space.enter((from, exact), (to, other)), self.space.enter((to, other), (from, exact)));
        for step in 1..PIECES {
            let part = step as f32 / PIECES as f32;
            let share = if hint.is_some() { maths::pow(f64::from(part), power) as f32 } else { part };
            out.push((start + wide * part, self.space.mix(a, b, share)));
        }
    }
}

pub fn tone(color: Color) -> Tone {
    [16, 8, 0, 24].map(|shift| (color >> shift & 255) as f32 / 255.0)
}

fn flat(tone: Tone) -> Color {
    let byte = |at: usize| (tone[at].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(3) << 24 | byte(0) << 16 | byte(1) << 8 | byte(2)
}

/// Os três números de uma cor em Oklab.
fn oklab([red, green, blue, _]: Tone) -> [f32; 3] {
    let [r, g, b] = [red, green, blue].map(uncurved);
    let root = |x: f32| maths::pow(f64::from(x.max(0.0)), 1.0 / 3.0) as f32;
    let l = root(0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b);
    let m = root(0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b);
    let s = root(0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b);
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

/// A matiz (em voltas), quanto tem de cor e quanto tem de luz.
fn hsl([red, green, blue, _]: Tone) -> [f32; 3] {
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let (light, wide) = ((most + least) / 2.0, most - least);
    if wide <= 1e-6 {
        return [0.0, 0.0, light];
    }
    let turn = if most == red { (green - blue) / wide } else if most == green { (blue - red) / wide + 2.0 } else { (red - green) / wide + 4.0 };
    [wrapped(turn / 6.0), wide / (1.0 - (2.0 * light - 1.0).abs()).max(1e-6), light]
}

fn wrapped(turn: f32) -> f32 {
    turn - maths::floor32(turn)
}

impl Space {
    /// Uma cor nas contas desta maneira. `other` é a cor para onde vai: sem matiz sua, usa a dela.
    fn enter(self, (own, exact): (Tone, Option<[f32; 3]>), (other, far_exact): (Tone, Option<[f32; 3]>)) -> Tone {
        let wheel = |tone: Tone, exact: Option<[f32; 3]>, is_old: bool| -> ([f32; 3], bool) {
            if is_old {
                let all = hsl(tone);
                return (all, all[1] <= 1e-4 || tone[3] == 0.0);
            }
            let [light, a, b] = exact.unwrap_or_else(|| oklab(tone));
            let far = maths::sqrt32(a * a + b * b);
            ([wrapped((maths::atan2(f64::from(b), f64::from(a)) / core::f64::consts::TAU) as f32), far, light], far < 1e-4 || tone[3] == 0.0)
        };
        let [x, y, z] = match self {
            Space::Usual => [own[0], own[1], own[2]],
            Space::Light => [uncurved(own[0]), uncurved(own[1]), uncurved(own[2])],
            Space::Oklab => exact.unwrap_or_else(|| oklab(own)),
            Space::Wheel { is_old, .. } => match wheel(own, exact, is_old) {
                ([_, much, light], true) => [wheel(other, far_exact, is_old).0[0], much, light],
                (all, false) => all,
            },
        };
        [x, y, z, own[3]]
    }

    /// A `share` do caminho entre duas.
    fn mix(self, a: Tone, b: Tone, share: f32) -> Tone {
        let alpha = a[3] + (b[3] - a[3]) * share;
        // O que quase não se vê conta pouco para a cor.
        let one = |at: usize| if alpha <= 0.0 { a[at] } else { (a[at] * a[3] * (1.0 - share) + b[at] * b[3] * share) / alpha };
        let [red, green, blue] = match self {
            Space::Usual => [one(0), one(1), one(2)],
            Space::Light => [curved(one(0)), curved(one(1)), curved(one(2))],
            Space::Oklab => super::values::from_oklab(one(0), one(1), one(2)),
            Space::Wheel { is_old, path } => {
                let away = b[0] - a[0];
                let away = match path {
                    Path::Shorter if away > 0.5 => away - 1.0,
                    Path::Shorter if away < -0.5 => away + 1.0,
                    Path::Longer if away > 0.0 && away < 0.5 => away - 1.0,
                    Path::Longer if away > -0.5 && away <= 0.0 => away + 1.0,
                    Path::Up if away < 0.0 => away + 1.0,
                    Path::Down if away > 0.0 => away - 1.0,
                    _ => away,
                };
                let (turn, much, light) = (wrapped(a[0] + away * share), one(1), one(2));
                if is_old {
                    super::values::from_hsl(turn, much, light)
                } else {
                    let angle = f64::from(turn) * core::f64::consts::TAU;
                    super::values::from_oklab(light, much * maths::cos(angle) as f32, much * maths::sin(angle) as f32)
                }
            }
        };
        [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0), alpha]
    }
}
