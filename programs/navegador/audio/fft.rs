//! A transformada rápida de Fourier: passa um bocado de som às notas que tem dentro, e das notas
//! outra vez ao som.

use alloc::vec::Vec;

use crate::maths::{cos, sin};

/// As contas já feitas para um certo tamanho, que é sempre uma potência de dois.
pub struct Fft {
    size: usize,
    turns: Vec<(f32, f32)>,
}

impl Fft {
    pub fn new(size: usize) -> Self {
        let angle = |at: usize| -core::f64::consts::TAU * at as f64 / size as f64;
        Fft { size, turns: (0..size / 2).map(|at| (cos(angle(at)) as f32, sin(angle(at)) as f32)).collect() }
    }

    /// Do som às notas, no mesmo sítio.
    pub fn forward(&self, real: &mut [f32], other: &mut [f32]) {
        let size = self.size;
        assert!(real.len() == size && other.len() == size);
        let shift = usize::BITS - size.trailing_zeros();
        for at in 1..size {
            let to = at.reverse_bits() >> shift;
            if at < to {
                real.swap(at, to);
                other.swap(at, to);
            }
        }
        let mut half = 1;
        while half < size {
            let jump = size / (2 * half);
            for start in (0..size).step_by(2 * half) {
                let (real, other) = (&mut real[start..start + 2 * half], &mut other[start..start + 2 * half]);
                let ((ar, br), (ai, bi)) = (real.split_at_mut(half), other.split_at_mut(half));
                for at in 0..half {
                    let (c, s) = self.turns[at * jump];
                    let (r, i) = (br[at] * c - bi[at] * s, br[at] * s + bi[at] * c);
                    (br[at], bi[at]) = (ar[at] - r, ai[at] - i);
                    (ar[at], ai[at]) = (ar[at] + r, ai[at] + i);
                }
            }
            half *= 2;
        }
    }

    /// Das notas ao som. Fica `size` vezes maior.
    pub fn back(&self, real: &mut [f32], other: &mut [f32]) {
        // Trocar as duas metades dá a volta ao contrário.
        self.forward(other, real);
    }
}
