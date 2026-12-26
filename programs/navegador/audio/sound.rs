//! Um som gravado: o que veio num ficheiro, ou o que um programa escreveu amostra a amostra. Os
//! curtos guardam-se já abertos; os compridos abrem-se à medida que se ouvem, que uma música
//! aberta ocupava a memória toda.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::f64::consts::PI;

use super::mp3::{Mp3, Song};
use crate::maths::{cos, sin};
use crate::wav::Wav;

/// O que se guarda aberto, em segundos.
const SHORT: f64 = 12.0;

pub struct Sound {
    pub rate: f64,
    /// Quantas amostras tem cada lado.
    pub length: usize,
    /// Um lado ou dois.
    pub count: usize,
    data: Data,
}

enum Data {
    Open(Vec<Vec<f32>>),
    Mp3(Rc<Song>),
    Wav(Rc<[u8]>),
}

impl Sound {
    pub fn new(rate: f64, sides: Vec<Vec<f32>>) -> Self {
        Sound { rate, length: sides.first().map_or(0, Vec::len), count: sides.len().min(2), data: Data::Open(sides) }
    }

    /// Abre um ficheiro. Nada se não for de um tipo que se conheça.
    pub fn read(file: &[u8]) -> Option<Self> {
        let sound = if let Some(wav) = Wav::open(file) {
            Sound { rate: wav.rate().into(), length: wav.length(), count: wav.sides(), data: Data::Wav(file.into()) }
        } else {
            let song = Song::read(file)?;
            Sound { rate: song.rate.into(), length: song.length, count: song.count, data: Data::Mp3(Rc::new(song)) }
        };
        if sound.length == 0 {
            return None;
        }
        if sound.length as f64 > SHORT * sound.rate {
            return Some(sound);
        }
        let sides = sound.open();
        Some(Sound { data: Data::Open(sides), ..sound })
    }

    pub fn seconds(&self) -> f64 {
        self.length as f64 / self.rate
    }

    /// Todas as amostras de cada lado.
    pub fn open(&self) -> Vec<Vec<f32>> {
        if let Data::Open(sides) = &self.data {
            return sides.clone();
        }
        let mut sides = alloc::vec![Vec::with_capacity(self.length); self.count];
        let mut reel = Reel::default();
        for at in 0..self.length {
            let [left, right] = reel.at(self, at);
            sides[0].push(left);
            if let Some(side) = sides.get_mut(1) {
                side.push(right);
            }
        }
        sides
    }
}

impl Sound {
    /// O mesmo som com outro número de amostras por segundo.
    pub fn at_rate(self, rate: f64) -> Sound {
        if self.rate == rate {
            return self;
        }
        let Data::Open(sides) = &self.data else { return self };
        let length = ceil_of(self.length as f64 * rate / self.rate);
        // Cada amostra nova faz-se das que estão à volta, com a curva que não inventa notas.
        let keep = (rate / self.rate).min(1.0);
        let reach = 16.0 / keep;
        const PARTS: usize = 256;
        let steps = reach as usize + 1;
        let table: Vec<f32> = (0..=steps * PARTS + PARTS)
            .map(|at| {
                let x = at as f64 / PARTS as f64;
                if x == 0.0 {
                    return keep as f32;
                }
                if x >= reach {
                    return 0.0;
                }
                let turn = PI * x / reach;
                let window = 0.42 + 0.5 * cos(turn) + 0.08 * cos(2.0 * turn);
                (sin(PI * x * keep) / (PI * x) * window) as f32
            })
            .collect();
        let sides = sides
            .iter()
            .map(|side| {
                let read = |index: usize| {
                    let place = index as f64 * self.rate / rate;
                    let first = (place - reach).max(0.0) as usize;
                    let last = ((place + reach) as usize + 1).min(side.len());
                    let mut sum = 0.0;
                    for (at, value) in side[first.min(last)..last].iter().enumerate() {
                        let far = ((first + at) as f64 - place).abs() * PARTS as f64;
                        let (whole, part) = (far as usize, far - (far as usize) as f64);
                        if let Some([a, b]) = table.get(whole..whole + 2) {
                            sum += value * (a + (b - a) * part as f32);
                        }
                    }
                    sum
                };
                (0..length).map(read).collect()
            })
            .collect();
        Sound { rate, length, count: self.count, data: Data::Open(sides) }
    }
}

fn ceil_of(x: f64) -> usize {
    x as usize + usize::from(x > (x as usize) as f64 + 1e-9)
}

/// Por onde vai quem está a ouvir um som.
#[derive(Default)]
pub struct Reel {
    mp3: Option<Box<Mp3>>,
}

impl Reel {
    /// O som num sítio entre duas amostras, por uma curva que passa pelas quatro mais perto.
    pub fn curve(&mut self, sound: &Sound, place: f64) -> [f32; 2] {
        let whole = place as usize;
        let t = (place - whole as f64) as f32;
        if t == 0.0 {
            return self.at(sound, whole);
        }
        // Por ordem, que andar para trás é caro.
        let [a, b, c, d] = [whole.saturating_sub(1), whole, whole + 1, whole + 2].map(|at| self.at(sound, at));
        core::array::from_fn(|side| {
            let (a, b, c, d) = (a[side], b[side], c[side], d[side]);
            let (first, second, third) = ((c - a) / 2.0, a - 2.5 * b + 2.0 * c - d / 2.0, (d - a) / 2.0 + 1.5 * (b - c));
            ((third * t + second) * t + first) * t + b
        })
    }

    /// Os dois lados desta amostra. Andar para a frente aos bocadinhos é barato.
    pub fn at(&mut self, sound: &Sound, index: usize) -> [f32; 2] {
        if index >= sound.length {
            return [0.0; 2];
        }
        match &sound.data {
            Data::Open(sides) => {
                let left = sides[0][index];
                [left, sides.get(1).map_or(left, |side| side[index])]
            }
            Data::Wav(file) => Wav::open(file).map_or([0.0; 2], |wav| wav.pair(index).map(|value| value as f32 / 32_768.0)),
            Data::Mp3(song) => self.mp3.get_or_insert_with(|| Box::new(Mp3::new(song.clone()))).at(index),
        }
    }
}
