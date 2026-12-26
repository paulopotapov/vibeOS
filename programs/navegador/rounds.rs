//! Caixas com os cantos redondos, cada um com a sua largura e altura, e quanto de cada ponto da
//! janela fica lá dentro.

use alloc::vec::Vec;

use super::maths::{floor32, sqrt32};
use super::page::Area;

/// Em quantas linhas finas se parte cada linha de pontos, para as curvas ficarem lisas.
const FINE: i32 = 8;
/// O que vale um ponto todo tapado por uma linha fina.
const WHOLE: f32 = 256.0;

/// Cada canto: quanto entra na largura e na altura. Em cima à esquerda, em cima à direita, em baixo
/// à direita e em baixo à esquerda.
pub type Corners = [[f32; 2]; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Round {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub corners: Corners,
}

fn ceil32(x: f32) -> f32 {
    -floor32(-x)
}

/// Quanto falta à curva de um canto para chegar à borda, a esta distância da ponta.
fn short([across, down]: [f32; 2], from: f32) -> f32 {
    if from >= down {
        return 0.0;
    }
    let part = ((down - from) / down).min(1.0);
    across * (1.0 - sqrt32(1.0 - part * part))
}

impl Round {
    /// Uma caixa com estes cantos, que encolhem todos por igual se não couberem.
    pub fn new(area: Area, corners: Corners) -> Self {
        let (x, y) = (area.x as f32, area.y as f32);
        Self::between((x, y), (x + area.w.max(0) as f32, y + area.h.max(0) as f32), corners)
    }

    /// O mesmo, de um ponto até outro.
    pub fn between((left, top): (f32, f32), (right, bottom): (f32, f32), corners: Corners) -> Self {
        let (w, h) = (right - left, bottom - top);
        let sides = [(0, 1, 0, w), (3, 2, 0, w), (0, 3, 1, h), (1, 2, 1, h)];
        let scale = sides.iter().fold(1.0f32, |scale, (one, other, axis, room)| {
            let sum = corners[*one][*axis] + corners[*other][*axis];
            if sum > *room { scale.min(room / sum) } else { scale }
        });
        let corners = corners.map(|[across, down]| if across <= 0.0 || down <= 0.0 { [0.0; 2] } else { [across * scale, down * scale] });
        Round { left, top, right, bottom, corners }
    }

    pub fn is_square(&self) -> bool {
        self.corners == [[0.0; 2]; 4]
    }

    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// O retângulo de pontos inteiros onde cabe.
    pub fn area(&self) -> Area {
        let (x, y) = (floor32(self.left) as i32, floor32(self.top) as i32);
        Area { x, y, w: ceil32(self.right) as i32 - x, h: ceil32(self.bottom) as i32 - y }
    }

    pub fn moved(self, x: f32, y: f32) -> Self {
        Round { left: self.left + x, top: self.top + y, right: self.right + x, bottom: self.bottom + y, ..self }
    }

    /// O que sobra depois de tirar isto a cada lado: cima, direita, baixo, esquerda.
    pub fn inside(&self, [top, right, bottom, left]: [f32; 4]) -> Self {
        let less = |[across, down]: [f32; 2], x: f32, y: f32| if across <= x || down <= y { [0.0; 2] } else { [across - x, down - y] };
        let [a, b, c, d] = self.corners;
        let (from_x, from_y) = (self.left + left, self.top + top);
        Round {
            left: from_x,
            top: from_y,
            right: (self.right - right).max(from_x),
            bottom: (self.bottom - bottom).max(from_y),
            corners: [less(a, left, top), less(b, right, top), less(c, right, bottom), less(d, left, bottom)],
        }
    }

    /// Cresce para todos os lados, ou encolhe. Um canto direito continua direito, e um pouco redondo
    /// cresce menos, para não ficar redondo de repente.
    pub fn grown(&self, more: f32) -> Self {
        if more <= 0.0 {
            return self.inside([-more; 4]);
        }
        let grow = |size: f32| {
            let part = 1.0 - (size / more).min(1.0);
            if size <= 0.0 { 0.0 } else { size + more * (1.0 - part * part * part) }
        };
        Round { left: self.left - more, top: self.top - more, right: self.right + more, bottom: self.bottom + more, corners: self.corners.map(|corner| corner.map(grow)) }
    }

    /// Quanto entram os cantos: em cima, à direita, em baixo e à esquerda.
    pub fn reach(&self) -> [f32; 4] {
        let [a, b, c, d] = self.corners;
        [a[1].max(b[1]), b[0].max(c[0]), c[1].max(d[1]), d[0].max(a[0])]
    }

    /// Onde começa e acaba nesta altura.
    pub fn span(&self, y: f32) -> (f32, f32) {
        let left = self.start(y);
        (left, self.end(y).max(left))
    }

    fn start(&self, y: f32) -> f32 {
        self.left + short(self.corners[0], y - self.top).max(short(self.corners[3], self.bottom - y))
    }

    fn end(&self, y: f32) -> f32 {
        self.right - short(self.corners[1], y - self.top).max(short(self.corners[2], self.bottom - y))
    }

    /// Quanto de cada ponto desta linha está dentro, de 0 a 255. O primeiro ponto é o `from`.
    pub fn row(&self, y: i32, from: i32, out: &mut [u8]) {
        out.fill(0);
        let (top, bottom) = (y as f32, y as f32 + 1.0);
        let [up, _, down, _] = self.reach();
        let is_even = top >= self.top + up && bottom <= self.bottom - down;
        if is_even && self.left == floor32(self.left) && self.right == floor32(self.right) {
            let place = |x: f32| (x as i32 - from).clamp(0, out.len() as i32) as usize;
            let (first, end) = (place(self.left), place(self.right));
            out[first..end.max(first)].fill(255);
            return;
        }
        if bottom <= self.top || top >= self.bottom || out.is_empty() {
            return;
        }
        // Cada linha fina soma o que tapa: escreve-se só onde isso muda, e no fim vai-se somando.
        // O mais comum é um canto pequeno, que não precisa de pedir memória.
        let (mut few, mut many) = ([0i32; 66], Vec::new());
        let steps = if out.len() + 2 <= few.len() {
            &mut few[..out.len() + 2]
        } else {
            many.resize(out.len() + 2, 0);
            &mut many[..]
        };
        let most = out.len() as f32;
        // Se só se pede uma ponta, a curva da outra não faz falta.
        let [up_left, up_right, down_right, down_left] = self.corners;
        let is_left_only = from as f32 + most <= self.right - up_right[0].max(down_right[0]);
        let is_right_only = from as f32 >= self.left + up_left[0].max(down_left[0]);
        let mut edge = |x: f32, sign: i32| {
            let x = (x - from as f32).clamp(0.0, most);
            let at = x as usize;
            let part = ((at as f32 + 1.0 - x) * WHOLE + 0.5) as i32;
            steps[at] += sign * part;
            steps[at + 1] += sign * (WHOLE as i32 - part);
        };
        for fine in 0..FINE {
            let middle = top + (fine as f32 + 0.5) / FINE as f32;
            if middle > self.top && middle < self.bottom {
                let left = if is_right_only { from as f32 } else { self.start(middle) };
                edge(left, 1);
                edge(if is_left_only { from as f32 + most } else { self.end(middle).max(left) }, -1);
            }
        }
        let mut sum = 0;
        for (out, step) in out.iter_mut().zip(steps.iter()) {
            sum += step;
            *out = ((sum * 255 + 1024) >> 11).clamp(0, 255) as u8;
        }
    }

    /// Um retângulo que está todo lá dentro, sem tocar nas curvas: o do meio, a toda a largura.
    pub fn belt(&self) -> Area {
        let [up, _, down, _] = self.reach();
        let (x, y) = (ceil32(self.left) as i32, ceil32(self.top + up) as i32);
        Area { x, y, w: (floor32(self.right) as i32 - x).max(0), h: (floor32(self.bottom - down) as i32 - y).max(0) }
    }
}
