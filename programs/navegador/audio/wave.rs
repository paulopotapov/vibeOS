//! As ondas dos osciladores. Uma onda quadrada tem notas até ao infinito, e as que não cabem no
//! som voltavam para trás como um chiado: por isso há uma versão de cada onda para cada altura,
//! só com as que cabem.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::fft::Fft;
use crate::maths::{ln, pow};

/// Os valores de uma volta.
pub const SIZE: usize = 4096;
/// Quantas versões há por oitava, e quantas ao todo.
const STEPS: f64 = 3.0;
const COUNT: usize = 34;

type Table = Rc<[f32]>;

pub struct Wave {
    /// Quanto leva de cada nota, em cosseno e em seno.
    parts: (Vec<f32>, Vec<f32>),
    scale: f32,
    tables: RefCell<Vec<Option<Table>>>,
}

impl Wave {
    pub fn new(real: &[f32], other: &[f32], is_raw: bool) -> Self {
        let cut = |all: &[f32]| all.iter().take(SIZE / 2).copied().collect::<Vec<f32>>();
        let mut wave = Wave { parts: (cut(real), cut(other)), scale: 1.0, tables: RefCell::new(alloc::vec![None; COUNT]) };
        // A parte que não mexe não se ouve.
        wave.parts.0.first_mut().into_iter().chain(wave.parts.1.first_mut()).for_each(|part| *part = 0.0);
        if !is_raw {
            let most = wave.make(0).iter().fold(0.0f32, |most, value| most.max(value.abs()));
            wave.scale = if most > 0.0 { 1.0 / most } else { 1.0 };
        }
        wave
    }

    /// As de todos os dias. Nada se não for nenhuma.
    pub fn named(name: &str) -> Option<Self> {
        let part = |at: usize| {
            let (number, is_odd) = (at as f32, at % 2 == 1);
            let turn = 2.0 / (number * core::f32::consts::PI);
            match name {
                "sine" => if at == 1 { 1.0 } else { 0.0 },
                "square" => if is_odd { 2.0 * turn } else { 0.0 },
                "sawtooth" => if is_odd { turn } else { -turn },
                _ if !is_odd => 0.0,
                _ => if at % 4 == 1 { 2.0 * turn * turn } else { -2.0 * turn * turn },
            }
        };
        let is_known = matches!(name, "sine" | "square" | "sawtooth" | "triangle");
        is_known.then(|| Wave::new(&[], &(0..SIZE / 2).map(|at| if at == 0 { 0.0 } else { part(at) }).collect::<Vec<f32>>(), false))
    }

    fn make(&self, step: usize) -> Table {
        let most = (pow(2.0, -(step as f64) / STEPS) * (SIZE / 2) as f64) as usize;
        let (mut real, mut other) = (alloc::vec![0.0; SIZE], alloc::vec![0.0; SIZE]);
        for at in 1..=most.min(SIZE / 2 - 1) {
            let (a, b) = (self.parts.0.get(at).copied().unwrap_or(0.0), self.parts.1.get(at).copied().unwrap_or(0.0));
            // Cada nota divide-se pelas duas metades, para o resultado não ter parte imaginária.
            (real[at], other[at]) = (a / 2.0, -b / 2.0);
            (real[SIZE - at], other[SIZE - at]) = (a / 2.0, b / 2.0);
        }
        Fft::new(SIZE).back(&mut real, &mut other);
        real.iter_mut().for_each(|value| *value *= self.scale);
        real.into()
    }

    /// As duas versões entre as quais fica uma nota desta altura, e quanto leva da segunda.
    pub fn tables(&self, frequency: f32, rate: f32) -> (Table, Table, f32) {
        let lowest = rate / 2.0 / (SIZE / 2) as f32;
        let ratio = frequency.abs() / lowest;
        let place = if ratio > 0.0 { 1.0 + ln(f64::from(ratio)) / core::f64::consts::LN_2 * STEPS } else { 0.0 };
        let place = place.clamp(0.0, (COUNT - 1) as f64);
        let first = place as usize;
        let table = |step: usize| self.tables.borrow_mut()[step].get_or_insert_with(|| self.make(step)).clone();
        (table(first), table((first + 1).min(COUNT - 1)), (place - first as f64) as f32)
    }
}
