//! Adivinhar um quadrado pelos pontos que lhe ficam por cima e à esquerda.

use super::lossy::Plane;

/// As maneiras que servem para tudo; as outras seis são na diagonal, e só para os quadrados
/// pequenos: 4 para baixo e à esquerda, 5 para baixo e à direita, 6 a 9 entre umas e outras.
pub const FLAT: u8 = 0;
pub const SLOPE: u8 = 1;
pub const DOWN: u8 = 2;
pub const ACROSS: u8 = 3;

/// O bloco que se está a fazer, com uma linha por cima e uma coluna à esquerda, e mais
/// quatro pontos à direita dessa linha.
pub const LINE: usize = 21;
pub type Work = [u8; LINE * 17];

/// Em que sítio da imagem fica o bloco.
pub struct Edges {
    pub row: usize,
    pub column: usize,
    pub columns: usize,
}

impl Edges {
    /// Junta os vizinhos do bloco. Fora da imagem faz de conta que é tudo da mesma cor.
    pub fn gather(&self, plane: &Plane, size: usize) -> Work {
        let mut work = [0; LINE * 17];
        let start = self.row * size * plane.line + self.column * size;
        if self.row > 0 {
            let above = &plane.dots[start - plane.line..];
            work[1..=size].copy_from_slice(&above[..size]);
            if self.column + 1 < self.columns {
                work[1 + size..][..4].copy_from_slice(&above[size..size + 4]);
            } else {
                work[1 + size..][..4].fill(above[size - 1]);
            }
        } else {
            work[..LINE].fill(127);
        }
        for y in 0..size {
            work[LINE * (y + 1)] = if self.column > 0 { plane.dots[start + y * plane.line - 1] } else { 129 };
        }
        if self.row > 0 {
            work[0] = if self.column > 0 { plane.dots[start - plane.line - 1] } else { 129 };
        }
        // Os quadrados da ponta direita usam todos os mesmos quatro pontos de cima.
        let next: [u8; 4] = core::array::from_fn(|x| work[1 + size + x]);
        [4, 8, 12].iter().for_each(|y| work[LINE * y + 1 + size..][..4].copy_from_slice(&next));
        work
    }

    pub fn put(&self, plane: &mut Plane, size: usize, work: &Work) {
        let start = self.row * size * plane.line + self.column * size;
        for (row, work) in plane.dots[start..].chunks_mut(plane.line).zip(work.chunks_exact(LINE).skip(1)).take(size) {
            row[..size].copy_from_slice(&work[1..=size]);
        }
    }
}

/// Um bloco inteiro.
pub fn block(work: &mut Work, size: usize, mode: u8, edges: &Edges) {
    let (above, rows) = work.split_at_mut(LINE);
    let mut flat = 128;
    if mode == FLAT {
        // A média dos vizinhos que houver mesmo.
        let up = above[1..=size].iter().map(|dot| u32::from(*dot)).sum::<u32>();
        let left = rows.chunks_exact(LINE).take(size).map(|row| u32::from(row[0])).sum::<u32>();
        let size = size as u32;
        flat = match (edges.row > 0, edges.column > 0) {
            (true, true) => (up + left + size) / (2 * size),
            (true, false) => (up + size / 2) / size,
            (false, true) => (left + size / 2) / size,
            _ => 128,
        };
    }
    for row in rows.chunks_exact_mut(LINE).take(size) {
        let (left, row) = (row[0], &mut row[1..=size]);
        match mode {
            FLAT => row.fill(flat as u8),
            DOWN => row.copy_from_slice(&above[1..=size]),
            ACROSS => row.fill(left),
            _ => slope(row, left, above[0], &above[1..]),
        }
    }
}

/// Continua a diferença que há entre os vizinhos.
fn slope(row: &mut [u8], left: u8, corner: u8, above: &[u8]) {
    let change = i32::from(left) - i32::from(corner);
    row.iter_mut().zip(above).for_each(|(dot, above)| *dot = (i32::from(*above) + change).clamp(0, 255) as u8);
}

/// Um quadrado de 4 por 4, que começa em `start`.
pub fn small(work: &mut Work, start: usize, mode: u8) {
    // Os vizinhos em fila: a esquerda de baixo para cima, o canto, e a linha de cima.
    let edge: [u32; 13] = core::array::from_fn(|at| u32::from(if at < 4 { work[start + LINE * (3 - at) - 1] } else { work[start - LINE - 1 + (at - 4)] }));
    let two = |at: usize| (edge[at] + edge[at + 1] + 1) / 2;
    // A média à volta de um, que conta a dobrar. Na ponta repete-se o último.
    let three = |at: usize| {
        let (before, after) = (edge[at.max(1) - 1], edge[(at + 1).min(12)]);
        (before + 2 * edge[at] + after + 2) / 4
    };
    let mut put = |x: usize, y: usize, value: u32| work[start + LINE * y + x] = value as u8;
    let mut each = |value: &dyn Fn(usize, usize) -> u32| (0..16).for_each(|at| put(at % 4, at / 4, value(at % 4, at / 4)));
    match mode {
        FLAT => {
            let sum = edge[..4].iter().chain(&edge[5..9]).sum::<u32>();
            each(&|_, _| (sum + 4) / 8);
        }
        SLOPE => each(&|x, y| (edge[3 - y] + edge[5 + x]).saturating_sub(edge[4]).min(255)),
        DOWN => each(&|x, _| three(5 + x)),
        ACROSS => each(&|_, y| three(3 - y)),
        4 => each(&|x, y| three(6 + x + y)),
        5 => each(&|x, y| three(4 + x - y)),
        6 => each(&|x, y| match (2 * x + 1).checked_sub(y) {
            Some(at) if at % 2 == 1 => two(4 + at / 2),
            Some(at) => three(4 + at / 2),
            None => three(5 - y + x),
        }),
        7 => each(&|x, y| match (x, y) {
            // Os dois últimos não seguem o desenho.
            (3, 2) => three(10),
            (3, 3) => three(11),
            _ if y % 2 == 0 => two(5 + x + y / 2),
            _ => three(6 + x + y / 2),
        }),
        8 => each(&|x, y| match (2 * y + 1).checked_sub(x) {
            Some(at) if at % 2 == 1 => two(3 - at / 2),
            Some(at) => three(4 - at / 2),
            None => three(3 + x - 2 * y),
        }),
        _ => each(&|x, y| {
            let at = x + 2 * y;
            match at {
                0 | 2 | 4 => two(2 - at / 2),
                1 | 3 => three(2 - at / 2),
                5 => (edge[1] + 3 * edge[0] + 2) / 4,
                _ => edge[0],
            }
        }),
    }
}
