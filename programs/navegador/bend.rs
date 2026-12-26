//! O que uma página roda, inclina ou muda de tamanho: as contas e a pintura.
//!
//! Uma caixa destas pinta-se direita numa folha à parte, e só depois se passa para a janela,
//! torta. A linha que faz a passagem está em Assembly, em `bend.s`.

use super::css::measure;
use super::css::values::Length;
use super::css::veil::Veil;
use super::page::{Area, Panel};
use super::rounds::Round;
use super::shapes::Matrix;
use super::veils::Outline;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

/// Mais do que isto não se pinta: é maior do que qualquer janela.
const MOST: i32 = 1 << 21;

/// Uma caixa torta: tudo o que está lá dentro vai com ela.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bend {
    /// A de fora, se também estiver dentro de outra: zero é nenhuma, um é a primeira.
    pub parent: u32,
    /// A etiqueta, se não for uma que a folha de estilo inventou.
    pub node: Option<usize>,
    /// Para onde vão a direita (os dois primeiros) e o baixo.
    pub matrix: [f32; 4],
    /// O ponto da caixa que não sai do sítio.
    pub origin: [Length; 2],
    /// Onde estaria se não fosse torta.
    pub area: Area,
    pub clip: Option<Area>,
    pub pin: u32,
    /// A caixa que desliza onde está, e o que a corta lá dentro.
    pub scroll: u32,
    pub cut: Option<Area>,
    /// O que a corta pelos cantos, como em `Item`.
    pub round: u32,
    /// O que se faz à folha depois de pintada: quanto se vê dela, e o resto.
    pub opacity: f32,
    /// E o que ainda falta contar do que está por fora.
    pub outer: f32,
    pub veil: Option<Rc<Veil>>,
    /// As bordas e o espaço de dentro da caixa, os cantos, e as camadas da máscara.
    pub panel: Option<Box<Panel>>,
    /// As coisas que tem lá dentro, pela ordem em que se pintam.
    pub order: Vec<u32>,
}

/// O que uma folha direita faz para ficar torta: para onde vai cada ponto, e o que não sai do sítio.
#[derive(Clone, Copy)]
pub struct Turn {
    matrix: [f32; 4],
    center: (f32, f32),
}

impl Bend {
    fn center(&self) -> (f32, f32) {
        let part = |axis: usize, size: i32| measure(&self.origin[axis], Some(size)).unwrap_or(size / 2) as f32;
        (self.area.x as f32 + part(0, self.area.w), self.area.y as f32 + part(1, self.area.h))
    }

    /// A conta toda, com a folha tantos pontos mais abaixo.
    pub fn turn(&self, down: i32) -> Turn {
        let (x, y) = self.center();
        Turn { matrix: self.matrix, center: (x, y + down as f32) }
    }

    /// Onde se vê este ponto da caixa.
    pub fn out(&self, point: (f32, f32)) -> (f32, f32) {
        self.turn(0).out(point)
    }

    /// Que ponto da caixa se vê aqui.
    pub fn back(&self, point: (f32, f32)) -> Option<(f32, f32)> {
        self.turn(0).back(point)
    }

    /// Este ponto da caixa, já direito, está dentro da forma por onde ela se recorta?
    pub fn has(&self, point: (f32, f32)) -> bool {
        let cut = self.veil.as_ref().and_then(|veil| veil.cut.as_ref()).zip(self.panel.as_ref());
        cut.is_none_or(|((cut, edge), panel)| Outline::new(cut, &panel.inside(&Round::new(self.area, panel.corners), *edge)).has(point))
    }
}

impl Turn {
    /// Fica tudo como está.
    pub const NONE: Turn = Turn { matrix: super::css::turn::STRAIGHT, center: (0.0, 0.0) };

    /// A conta toda, como a querem as formas.
    pub fn matrix(&self) -> Matrix {
        let ([a, b, c, d], (x, y)) = (self.matrix, self.center);
        Matrix([a, b, c, d, x - a * x - c * y, y - b * x - d * y])
    }

    /// Só está direita: basta copiar.
    pub fn is_straight(&self) -> bool {
        self.matrix == [1.0, 0.0, 0.0, 1.0]
    }

    fn turned(&self, [a, b, c, d]: [f32; 4], (x, y): (f32, f32)) -> (f32, f32) {
        let (at_x, at_y) = self.center;
        let (x, y) = (x - at_x, y - at_y);
        (a * x + c * y + at_x, b * x + d * y + at_y)
    }

    fn out(&self, point: (f32, f32)) -> (f32, f32) {
        if self.is_straight() { point } else { self.turned(self.matrix, point) }
    }

    /// A conta ao contrário, se der para voltar atrás.
    pub fn back_matrix(&self) -> Option<[f32; 4]> {
        let [a, b, c, d] = self.matrix;
        let size = a * d - b * c;
        (size.abs() > 1e-5 && size.is_finite()).then(|| [d / size, -b / size, -c / size, a / size])
    }

    fn back(&self, point: (f32, f32)) -> Option<(f32, f32)> {
        if self.is_straight() {
            return Some(point);
        }
        Some(self.turned(self.back_matrix()?, point))
    }

    /// O retângulo direito onde cabe isto depois de torto.
    pub fn around(&self, area: Area) -> Area {
        around(area, WHOLE, |point| self.out(point))
    }

    /// A parte da caixa que faz falta para encher este retângulo.
    pub fn needed(&self, area: Area) -> Option<Area> {
        let back = self.back_matrix()?;
        Some(around(area, WHOLE, |point| self.turned(back, point)))
    }
}

/// Onde acaba o retângulo de uma coisa torta: no último ponto em que toca, ou no mais perto.
/// Uma conta que dá quase um número certo não precisa de mais um ponto.
pub const WHOLE: f32 = 0.01;
pub const NEAR: f32 = 0.5;

pub fn around(area: Area, slack: f32, map: impl Fn((f32, f32)) -> (f32, f32)) -> Area {
    let (left, top, right, bottom) = (area.x as f32, area.y as f32, (area.x + area.w) as f32, (area.y + area.h) as f32);
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)].map(map);
    let edge = |value: fn(&(f32, f32)) -> f32, pick: fn(f32, f32) -> f32| corners.iter().map(value).reduce(pick).unwrap_or(0.0).clamp(-1e6, 1e6);
    let (x, y) = (floor(edge(|one| one.0, f32::min) + slack), floor(edge(|one| one.1, f32::min) + slack));
    let (end_x, end_y) = (-floor(slack - edge(|one| one.0, f32::max)), -floor(slack - edge(|one| one.1, f32::max)));
    Area { x, y, w: end_x - x, h: end_y - y }
}

fn floor(value: f32) -> i32 {
    super::maths::floor32(value) as i32
}

/// Uma folha à parte: cada ponto é 0xAARRGGBB, com as cores já misturadas com o A.
pub struct Sheet {
    pub area: Area,
    pub pixels: Vec<u32>,
}

impl Sheet {
    /// O sítio de uma folha onde caiba isto, com um ponto livre a toda a volta para os lados
    /// tortos ficarem lisos. Nada se for grande de mais.
    pub fn room(area: Area) -> Option<Area> {
        let area = Area { x: area.x - 1, y: area.y - 1, w: area.w + 2, h: area.h + 2 };
        (area.w > 2 && area.h > 2 && area.w < 1 << 14 && area.h < 1 << 14 && area.w * area.h <= MOST).then_some(area)
    }

    /// Junta a mesma coisa pintada sobre preto e sobre branco. Onde as duas são iguais não se
    /// vê nada através dela, e onde fica o fundo não há nada: a diferença diz quanto tapa.
    pub fn between(area: Area, mut black: Vec<u32>, white: &[u32]) -> Self {
        for (dark, light) in black.iter_mut().zip(white) {
            let gap = (light >> 8 & 255).saturating_sub(*dark >> 8 & 255);
            *dark = (255 - gap) << 24 | *dark & 0xff_ffff;
        }
        Self { area, pixels: black }
    }

    /// Os pontos, prontos para se porem por cima do resto.
    pub fn into_pixels(self) -> Vec<u32> {
        let mut pixels = self.pixels;
        pixels.iter_mut().for_each(|dot| *dot = parted(*dot));
        pixels
    }

    /// Metade do tamanho, com cada quatro pontos juntos num.
    fn half(&self) -> Self {
        let (wide, w, h) = (self.area.w as usize, (self.area.w as usize).div_ceil(2) + 1, (self.area.h as usize).div_ceil(2) + 1);
        let dot = |x: usize, y: usize| if x < wide { self.pixels.get(y * wide + x).copied().unwrap_or(0) } else { 0 };
        let mut pixels = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let four = [dot(2 * x, 2 * y), dot(2 * x + 1, 2 * y), dot(2 * x, 2 * y + 1), dot(2 * x + 1, 2 * y + 1)];
                let mean = |shift: u32| (four.iter().map(|dot| dot >> shift & 255).sum::<u32>() + 2) / 4 << shift;
                pixels.push(mean(0) | mean(8) | mean(16) | mean(24));
            }
        }
        Self { area: Area { x: 0, y: 0, w: w as i32, h: h as i32 }, pixels }
    }

    /// Como ela se vê neste retângulo depois de torta.
    pub fn bent(self, bend: &Turn, to: Area) -> Option<Vec<u32>> {
        if bend.is_straight() {
            let mut out = vec![0; (to.w * to.h) as usize];
            let seen = to.meet(self.area);
            for y in seen.y..seen.y + if seen.w > 0 { seen.h } else { 0 } {
                let at = |area: Area| ((y - area.y) * area.w + seen.x - area.x) as usize;
                out[at(to)..][..seen.w as usize].copy_from_slice(&self.pixels[at(self.area)..][..seen.w as usize]);
            }
            return Some(out);
        }
        let [mut a, mut b, mut c, mut d] = bend.back_matrix()?;
        // O meio do primeiro ponto, a contar do canto da folha.
        let (x, y) = bend.back((to.x as f32 + 0.5, to.y as f32 + 0.5))?;
        let (mut x, mut y) = (x - self.area.x as f32, y - self.area.y as f32);
        let mut sheet = self;
        // Muito encolhida, saltavam-se pontos.
        while (a * a + b * b).max(c * c + d * d) > 3.0 && sheet.area.w.min(sheet.area.h) > 4 {
            sheet = sheet.half();
            [a, b, c, d, x, y] = [a, b, c, d, x, y].map(|value| value / 2.0);
        }
        let parts = |value: f32| (value * 65536.0) as i32;
        let mut out = vec![0; (to.w * to.h) as usize];
        for (row, line) in out.chunks_mut(to.w.max(1) as usize).enumerate() {
            let row = row as f32;
            let place = [parts(x + c * row - 0.5), parts(y + d * row - 0.5), parts(a), parts(b)];
            pass(line, &sheet.pixels, [sheet.area.w, sheet.area.h], place);
        }
        Some(out)
    }
}

/// Tira o A de dentro das cores.
fn parted(dot: u32) -> u32 {
    let alpha = dot >> 24;
    if alpha == 0 || alpha == 255 {
        return if alpha == 0 { 0 } else { dot };
    }
    let part = |shift: u32| (((dot >> shift & 255) * 255 + alpha / 2) / alpha).min(255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}

#[cfg(target_os = "none")]
core::arch::global_asm!(include_str!("bend.s"));

#[cfg(target_os = "none")]
fn pass(out: &mut [u32], image: &[u32], size: [i32; 2], place: [i32; 4]) {
    unsafe extern "C" {
        fn bend_row(out: *mut u32, count: usize, image: *const u32, size: *const i32, place: *const i32);
    }
    debug_assert!(image.len() >= (size[0] * size[1]) as usize);
    // A linha nunca lê fora de `size`, e a imagem tem esse tamanho.
    unsafe { bend_row(out.as_mut_ptr(), out.len(), image.as_ptr(), size.as_ptr(), place.as_ptr()) };
}

/// O mesmo que `bend.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn pass(out: &mut [u32], image: &[u32], size: [i32; 2], place: [i32; 4]) {
    let [mut x, mut y, step_x, step_y] = place;
    for dot in out {
        let (left, top) = (x >> 16, y >> 16);
        let is_inside = (0..size[0] - 1).contains(&left) && (0..size[1] - 1).contains(&top);
        *dot = if is_inside {
            let at = (top * size[0] + left) as usize;
            let below = at + size[0] as usize;
            let (part_x, part_y) = (x as u32 >> 8 & 255, y as u32 >> 8 & 255);
            let mix = |a: u32, b: u32, part: u32| (a * (256 - part) + b * part + 128) >> 8;
            let color = |shift: u32| {
                let one = |at: usize| image[at] >> shift & 255;
                mix(mix(one(at), one(below), part_y), mix(one(at + 1), one(below + 1), part_y), part_x) << shift
            };
            color(0) | color(8) | color(16) | color(24)
        } else {
            0
        };
        (x, y) = (x.wrapping_add(step_x), y.wrapping_add(step_y));
    }
}
