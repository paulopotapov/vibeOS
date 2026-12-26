//! O que se pode fazer a um som pelo caminho: tirar-lhe graves ou agudos, segurar os altos, dar-lhe
//! a sala onde se ouve. As contas seguem as do Chromium, para os sites soarem ao mesmo.

use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, PI};

use super::fft::Fft;
use super::BLOCK;
use crate::maths::{atan, atan2, cos, exp, ln, pow, sin, sqrt};

/// De decibéis para quanto se multiplica, e ao contrário.
pub fn times(decibels: f64) -> f64 {
    pow(10.0, decibels / 20.0)
}

pub fn decibels(times: f64) -> f64 {
    if times > 0.0 { 20.0 * ln(times) / core::f64::consts::LN_10 } else { -1000.0 }
}

/// O ângulo que tem este seno, de 0 a 1.
fn angle(sine: f64) -> f64 {
    if sine >= 1.0 { 1.0 } else { atan(sine / sqrt(1.0 - sine * sine)) / FRAC_PI_2 }
}

pub const FILTERS: [&str; 8] = ["lowpass", "highpass", "bandpass", "lowshelf", "highshelf", "peaking", "notch", "allpass"];

/// Os cinco números de um filtro: quanto leva do som de agora, dos dois de trás, e do que ele
/// próprio já deu. `place` é a altura, de nada a metade das amostras por segundo.
pub fn filter(kind: usize, place: f64, width: f64, gain: f64) -> [f64; 5] {
    let place = place.clamp(0.0, 1.0);
    let (angle, big) = (PI * place, pow(10.0, gain / 40.0));
    let (c, s) = (cos(angle), sin(angle));
    let by = |a0: f64, all: [f64; 5]| all.map(|part| part / a0);
    let same = [1.0, 0.0, 0.0, 0.0, 0.0];
    let flat = |times: f64| [times, 0.0, 0.0, 0.0, 0.0];
    let is_edge = place <= 0.0 || place >= 1.0;
    match FILTERS[kind] {
        "lowpass" if is_edge => flat(place),
        "highpass" if is_edge => flat(1.0 - place),
        name @ ("lowpass" | "highpass") => {
            let alpha = s / (2.0 * times(width));
            let (half, turn) = if name == "lowpass" { ((1.0 - c) / 2.0, 1.0) } else { ((1.0 + c) / 2.0, -1.0) };
            by(1.0 + alpha, [half, 2.0 * turn * half, half, -2.0 * c, 1.0 - alpha])
        }
        "lowshelf" | "highshelf" if is_edge => flat(if (kind == 3) == (place >= 1.0) { big * big } else { 1.0 }),
        name @ ("lowshelf" | "highshelf") => {
            // Um é o outro visto ao espelho.
            let turn = if name == "lowshelf" { 1.0 } else { -1.0 };
            let (more, less, c) = (big + 1.0, big - 1.0, c * turn);
            let slope = sqrt(big) * s * sqrt(2.0);
            by(
                more + less * c + slope,
                [big * (more - less * c + slope), 2.0 * big * turn * (less - more * c), big * (more - less * c - slope), -2.0 * turn * (less + more * c), more + less * c - slope],
            )
        }
        "bandpass" if is_edge => flat(0.0),
        "bandpass" if width <= 0.0 => same,
        "peaking" if is_edge => same,
        "peaking" if width <= 0.0 => flat(big * big),
        "notch" if is_edge => same,
        "notch" if width <= 0.0 => flat(0.0),
        "allpass" if is_edge => same,
        "allpass" if width <= 0.0 => flat(-1.0),
        name => {
            let alpha = s / (2.0 * width);
            match name {
                "bandpass" => by(1.0 + alpha, [alpha, 0.0, -alpha, -2.0 * c, 1.0 - alpha]),
                "peaking" => by(1.0 + alpha / big, [1.0 + alpha * big, -2.0 * c, 1.0 - alpha * big, -2.0 * c, 1.0 - alpha / big]),
                "notch" => by(1.0 + alpha, [1.0, -2.0 * c, 1.0, -2.0 * c, 1.0 - alpha]),
                _ => by(1.0 + alpha, [1.0 - alpha, -2.0 * c, 1.0 + alpha, -2.0 * c, 1.0 - alpha]),
            }
        }
    }
}

/// Quanto um filtro deixa passar de uma nota desta altura, e quanto a atrasa.
pub fn answer([b0, b1, b2, a1, a2]: [f64; 5], place: f64) -> (f32, f32) {
    let (c, s) = (cos(-PI * place), sin(-PI * place));
    let (c2, s2) = (c * c - s * s, 2.0 * c * s);
    let (top, top_i) = (b0 + b1 * c + b2 * c2, b1 * s + b2 * s2);
    let (low, low_i) = (1.0 + a1 * c + a2 * c2, a1 * s + a2 * s2);
    let size = low * low + low_i * low_i;
    let (real, other) = ((top * low + top_i * low_i) / size, (top_i * low - top * low_i) / size);
    (sqrt(real * real + other * other) as f32, atan2(other, real) as f32)
}

/// Segura os sons altos para os baixos se ouvirem melhor, e volta a largá-los devagar.
pub struct Squeezer {
    detected: f64,
    gain: f64,
    most_away: f64,
    /// Um bocadinho de atraso, para baixar o volume antes de o som alto chegar.
    waiting: [Vec<f32>; 2],
    at: usize,
    /// O que se pediu, e a curva que isso dá.
    asked: [f32; 3],
    curve: Curve,
    /// Quantos decibéis está a tirar.
    pub taken: f32,
}

#[derive(Default)]
struct Curve {
    threshold: f64,
    k: f64,
    slope: f64,
    knee_end: f64,
    knee_end_db: f64,
    knee_value_db: f64,
}

impl Curve {
    fn new(threshold: f64, knee: f64, ratio: f64) -> Self {
        let mut curve = Curve { threshold: times(threshold), slope: 1.0 / ratio, knee_end: times(threshold + knee), knee_end_db: threshold + knee, ..Curve::default() };
        let (mut least, mut most) = (0.1, 10_000.0);
        curve.k = 5.0;
        for _ in 0..15 {
            let end = curve.knee_end;
            let slope = if end < curve.threshold { 1.0 } else { (decibels(curve.bent(end * 1.001)) - decibels(curve.bent(end))) / (decibels(end * 1.001) - decibels(end)) };
            if slope < curve.slope { most = curve.k } else { least = curve.k }
            curve.k = sqrt(least * most);
        }
        curve.knee_value_db = decibels(curve.bent(curve.knee_end));
        curve
    }

    fn bent(&self, x: f64) -> f64 {
        if x < self.threshold { x } else { self.threshold + (1.0 - exp(-self.k * (x - self.threshold))) / self.k }
    }

    fn at(&self, x: f64) -> f64 {
        if x < self.knee_end { self.bent(x) } else { times(self.knee_value_db + self.slope * (decibels(x) - self.knee_end_db)) }
    }
}

impl Squeezer {
    pub fn new(rate: f64) -> Self {
        let room = || alloc::vec![0.0; (rate * 0.006) as usize];
        Squeezer { detected: 0.0, gain: 1.0, most_away: -1.0, waiting: [room(), room()], at: 0, asked: [f32::NAN; 3], curve: Curve::default(), taken: 0.0 }
    }

    pub fn run(&mut self, sides: &mut [[f32; BLOCK]; 2], is_stereo: bool, [threshold, knee, ratio, attack, release]: [f32; 5], rate: f64) {
        if self.asked != [threshold, knee, ratio] {
            self.asked = [threshold, knee, ratio];
            self.curve = Curve::new(threshold.into(), knee.into(), ratio.into());
        }
        let whole = pow(1.0 / self.curve.at(1.0), 0.6);
        let attack = f64::from(attack).max(0.001) * rate;
        let [y1, y2, y3, y4] = [0.09, 0.16, 0.42, 0.98].map(|part| part * f64::from(release) * rate);
        // Uma curva que passa por estes quatro pontos: larga depressa ao princípio, e depois devagar.
        let shape = [
            y1,
            -1.5788320352845888 * y1 + 2.3305837032074286 * y2 - 0.9141194204840429 * y3 + 0.1623677525612032 * y4,
            0.5334142869106424 * y1 - 1.272736789213631 * y2 + 0.9258856042207512 * y3 - 0.18656310191776226 * y4,
            0.08783463138207234 * y1 - 0.1694162967925622 * y2 + 0.08588057951595272 * y3 - 0.00429891410546283 * y4,
            -0.042416883008123074 * y1 + 0.1115693827987602 * y2 - 0.09764676325265872 * y3 + 0.028494263462021576 * y4,
        ];
        for part in 0..BLOCK / 32 {
            let wanted = angle(self.detected);
            let away = if wanted > 0.0 { decibels(self.gain / wanted) } else { f64::NAN };
            let speed = if wanted > self.gain {
                self.most_away = -1.0;
                let x = 0.25 * (if away.is_nan() { -1.0 } else { away }.clamp(-12.0, 0.0) + 12.0);
                times(5.0 / shape.iter().rev().fold(0.0, |sum, part| sum * x + part))
            } else {
                let away = if away.is_nan() { 1.0 } else { away };
                self.most_away = self.most_away.max(away);
                1.0 - pow(0.25 / self.most_away.max(0.5), 1.0 / attack)
            };
            for at in part * 32..(part + 1) * 32 {
                let loud = f64::from(if is_stereo { sides[0][at].abs().max(sides[1][at].abs()) } else { sides[0][at].abs() });
                let less = if loud <= 0.0001 { 1.0 } else { self.curve.at(loud) / loud };
                let back = times((-decibels(less)).max(2.0) / (0.0025 * rate)) - 1.0;
                self.detected += (less - self.detected) * if less > self.detected { back } else { 1.0 };
                self.detected = self.detected.min(1.0);
                self.gain = if speed < 1.0 { self.gain + (wanted - self.gain) * speed } else { (self.gain * speed).min(1.0) };
                let total = whole * sin(FRAC_PI_2 * self.gain);
                for (side, waiting) in sides.iter_mut().zip(&mut self.waiting) {
                    let old = core::mem::replace(&mut waiting[self.at], side[at]);
                    side[at] = (f64::from(old) * total) as f32;
                }
                self.at = (self.at + 1) % self.waiting[0].len();
            }
        }
        self.taken = decibels(self.gain) as f32;
    }
}

/// O eco de uma sala, gravado: cada amostra que entra volta a ouvir-se com a sala toda atrás. O
/// princípio faz-se em bocados pequenos, para não chegar atrasado, e o resto em grandes, que
/// custam muito menos.
pub struct Echo {
    near: Part,
    far: Option<Part>,
}

const FAR: usize = 2048;

struct Part {
    size: usize,
    fft: Fft,
    /// As notas da sala, bocado a bocado, e as do que entrou, da mais nova para a mais velha.
    room: Vec<(Vec<f32>, Vec<f32>)>,
    heard: Vec<(Vec<f32>, Vec<f32>)>,
    at: usize,
    /// O que está a entrar, e o que falta sair.
    into: Vec<f32>,
    out: Vec<f32>,
    /// O que sobra do bocado anterior.
    tail: Vec<f32>,
    done: usize,
}

impl Part {
    fn new(room: &[f32], size: usize) -> Self {
        let fft = Fft::new(2 * size);
        let empty = || (alloc::vec![0.0; 2 * size], alloc::vec![0.0; 2 * size]);
        let room: Vec<_> = room
            .chunks(size)
            .map(|part| {
                let (mut real, mut other) = empty();
                real[..part.len()].copy_from_slice(part);
                fft.forward(&mut real, &mut other);
                (real, other)
            })
            .collect();
        let heard = room.iter().map(|_| empty()).collect();
        Part { size, fft, room, heard, at: 0, into: Vec::new(), out: alloc::vec![0.0; size], tail: alloc::vec![0.0; size], done: 0 }
    }

    /// Junta o bocado que entrou aos de trás e faz o que sai a seguir.
    fn turn(&mut self) {
        let size = self.size;
        let count = self.room.len();
        self.at = (self.at + count - 1) % count;
        let (real, other) = &mut self.heard[self.at];
        real[..size].copy_from_slice(&self.into);
        real[size..].fill(0.0);
        other.fill(0.0);
        self.fft.forward(real, other);
        let (mut real, mut other) = (alloc::vec![0.0f32; 2 * size], alloc::vec![0.0f32; 2 * size]);
        for (index, (room, room_i)) in self.room.iter().enumerate() {
            let (heard, heard_i) = &self.heard[(self.at + index) % count];
            for at in 0..2 * size {
                real[at] += room[at] * heard[at] - room_i[at] * heard_i[at];
                other[at] += room[at] * heard_i[at] + room_i[at] * heard[at];
            }
        }
        self.fft.back(&mut real, &mut other);
        let scale = 1.0 / (2 * size) as f32;
        for at in 0..size {
            self.out[at] = (real[at] + self.tail[at]) * scale;
        }
        self.tail.copy_from_slice(&real[size..]);
        self.into.clear();
        self.done = 0;
    }
}

impl Echo {
    pub fn new(room: &[f32]) -> Self {
        let cut = room.len().min(FAR);
        Echo { near: Part::new(&room[..cut], BLOCK), far: (room.len() > FAR).then(|| Part::new(&room[FAR..], FAR)) }
    }

    pub fn run(&mut self, input: &[f32; BLOCK], out: &mut [f32; BLOCK]) {
        self.near.into.extend(input);
        self.near.turn();
        out.copy_from_slice(&self.near.out);
        let Some(far) = &mut self.far else { return };
        // O que saiu do bocado grande anterior ouve-se agora, que já passou o tempo dele.
        out.iter_mut().zip(&far.out[far.done..]).for_each(|(out, more)| *out += more);
        far.done += BLOCK;
        far.into.extend(input);
        if far.into.len() == FAR {
            far.turn();
        }
    }
}

/// Quanto se baixa uma sala para não estoirar com o som.
pub fn calm(room: &[Vec<f32>], rate: f64) -> f32 {
    let (count, sum) = room.iter().flatten().fold((0usize, 0.0f64), |(count, sum), value| (count + 1, sum + f64::from(value * value)));
    let power = sqrt(sum / count.max(1) as f64);
    let power = if power.is_finite() { power.max(0.000125) } else { 0.000125 };
    (0.001_258_925_4 / power * 44_100.0 / rate) as f32
}
