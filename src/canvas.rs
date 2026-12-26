//! Uma folha onde se desenha: retângulos, cantos redondos, linhas e texto. Cada
//! ponto é um número 0xRRGGBB. Não sabe nada do ecrã.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use crate::font::{self, Glyph};
use crate::maths::sqrt32;

pub type Color = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// A parte comum aos dois.
    pub fn meet(&self, other: &Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self { x, y, w: self.right().min(other.right()) - x, h: self.bottom().min(other.bottom()) - y }
    }

    /// O retângulo mais pequeno que tem os dois lá dentro.
    pub fn join(&self, other: &Self) -> Self {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self { x, y, w: self.right().max(other.right()) - x, h: self.bottom().max(other.bottom()) - y }
    }

    pub fn grow(&self, by: i32) -> Self {
        Self { x: self.x - by, y: self.y - by, w: self.w + 2 * by, h: self.h + 2 * by }
    }

    pub fn moved(&self, x: i32, y: i32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..*self }
    }
}

/// Mistura `top` sobre `under`; `alpha` vai de 0 (nada) a 255 (só `top`).
pub fn blend(under: Color, top: Color, alpha: u32) -> Color {
    let alpha = alpha + (alpha >> 7); // 255 passa a 256, para a divisão ser certa.
    let mix = |mask: u32| ((under & mask) * (256 - alpha) + (top & mask) * alpha) >> 8 & mask;
    mix(0x00ff_00ff) | mix(0x0000_ff00)
}

#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    pub height: usize,
    pub bold: bool,
    pub color: Color,
}

impl Style {
    pub const fn new(height: usize, color: Color) -> Self {
        Self { height, bold: false, color }
    }

    pub const fn bold(self) -> Self {
        Self { bold: true, ..self }
    }

    /// Largura deste texto, em pontos.
    pub fn width(&self, text: &str) -> i32 {
        (text.chars().count() * font::width(self.height)) as i32
    }
}

/// Letras já pintadas, para não as voltar a calcular.
#[derive(Default)]
pub struct Glyphs {
    drawn: BTreeMap<(char, usize, bool), Glyph>,
}

impl Glyphs {
    pub const fn new() -> Self {
        Self { drawn: BTreeMap::new() }
    }

    fn get(&mut self, letter: char, style: &Style) -> &Glyph {
        if self.drawn.len() > 2_000 {
            self.drawn.clear();
        }
        self.drawn
            .entry((letter, style.height, style.bold))
            .or_insert_with(|| font::draw(letter, style.height, style.bold))
    }
}

/// Uma cor, talvez a tornar-se noutra, e quanto se vê dela.
#[derive(Clone, Copy)]
pub struct Paint {
    pub from: Color,
    pub to: Color,
    pub is_across: bool,
    pub alpha: u32,
}

impl Paint {
    fn at(&self, place: i32, size: i32) -> Color {
        if self.from == self.to { self.from } else { blend(self.from, self.to, (place * 255 / (size - 1).max(1)).clamp(0, 255) as u32) }
    }
}

/// Quanto deste ponto fica dentro de um retângulo com cantos redondos, de 0 a 1.
fn cover(area: Rect, radius: i32, x: i32, y: i32) -> f32 {
    let (dx, dy) = ((x - area.x).min(area.right() - 1 - x), (y - area.y).min(area.bottom() - 1 - y));
    if dx >= radius || dy >= radius {
        return 1.0;
    }
    let (dx, dy) = (radius as f32 - 0.5 - dx as f32, radius as f32 - 0.5 - dy as f32);
    (radius as f32 + 0.5 - sqrt32(dx * dx + dy * dy)).clamp(0.0, 1.0)
}

pub struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<Color>,
    /// Só se pinta dentro disto.
    clip: Rect,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Self { width, height, pixels: vec![0; (width * height) as usize], clip: Rect::new(0, 0, width, height) }
    }

    /// Uma folha com estes pontos, que têm de ser exatamente os que ela leva.
    pub fn from_pixels(width: i32, height: i32, pixels: Vec<Color>) -> Self {
        assert_eq!(pixels.len(), (width * height) as usize);
        Self { width, height, pixels, clip: Rect::new(0, 0, width, height) }
    }

    pub fn into_pixels(self) -> Vec<Color> {
        self.pixels
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    pub fn pixels(&self) -> &[Color] {
        &self.pixels
    }

    /// A partir daqui só se pinta dentro de `area`.
    pub fn set_clip(&mut self, area: Rect) {
        self.clip = area.meet(&self.bounds());
    }

    /// Copia os pontos de uma linha, a partir deste sítio. O que fica fora da folha é preto.
    pub fn peek_row(&self, x: i32, y: i32, out: &mut [Color]) {
        out.fill(0);
        let (from, to) = (x.clamp(0, self.width), (x + out.len() as i32).clamp(0, self.width));
        if (0..self.height).contains(&y) && from < to {
            let start = (y * self.width) as usize;
            out[(from - x) as usize..(to - x) as usize].copy_from_slice(&self.pixels[start + from as usize..start + to as usize]);
        }
    }

    fn row(&mut self, y: i32, from: i32, to: i32) -> &mut [Color] {
        let start = (y * self.width) as usize;
        &mut self.pixels[start + from as usize..start + to as usize]
    }

    pub fn fill(&mut self, area: Rect, color: Color) {
        let area = area.meet(&self.clip);
        if area.is_empty() {
            return;
        }
        for y in area.y..area.bottom() {
            self.row(y, area.x, area.right()).fill(color);
        }
    }

    /// Pinta cada ponto com a cor que `color` disser.
    pub fn paint(&mut self, area: Rect, color: impl Fn(i32, i32) -> Color) {
        let area = area.meet(&self.clip);
        if area.is_empty() {
            return;
        }
        for y in area.y..area.bottom() {
            let row = self.row(y, area.x, area.right());
            row.iter_mut().zip(area.x..).for_each(|(pixel, x)| *pixel = color(x, y));
        }
    }

    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color, alpha: u32) {
        if alpha > 0 && self.clip.contains(x, y) {
            let pixel = &mut self.pixels[(y * self.width + x) as usize];
            *pixel = blend(*pixel, color, alpha.min(255));
        }
    }

    /// Retângulo com cantos redondos e contornos suaves. Com `alpha` abaixo de
    /// 255, o que está por baixo nota-se.
    pub fn rounded(&mut self, area: Rect, radius: i32, color: Color, alpha: u32) {
        self.rounded_with(area, radius, alpha, |_| color);
    }

    /// Igual, mas de uma cor em cima para outra em baixo.
    pub fn rounded_gradient(&mut self, area: Rect, radius: i32, top: Color, bottom: Color) {
        self.rounded_with(area, radius, 255, |y| blend(top, bottom, ((y - area.y) * 255 / area.h.max(1)) as u32));
    }

    fn rounded_with(&mut self, area: Rect, radius: i32, alpha: u32, color: impl Fn(i32) -> Color) {
        let radius = radius.min(area.w / 2).min(area.h / 2);
        let visible = area.meet(&self.clip);
        for y in visible.y..visible.bottom() {
            let color = color(y);
            // Linhas sem canto pintam-se de uma vez.
            let from_edge = (y - area.y).min(area.bottom() - 1 - y);
            let corner = if from_edge < radius { radius } else { 0 };
            let (left, right) = (area.x + corner, area.right() - corner);
            for x in (visible.x..left.min(visible.right())).chain(right.max(visible.x)..visible.right()) {
                let dx = radius as f32 - 0.5 - (x - area.x).min(area.right() - 1 - x) as f32;
                let dy = radius as f32 - 0.5 - from_edge as f32;
                let cover = (radius as f32 + 0.5 - sqrt32(dx * dx + dy * dy)).clamp(0.0, 1.0);
                self.blend_pixel(x, y, color, (cover * alpha as f32) as u32);
            }
            let (left, right) = (left.max(visible.x), right.min(visible.right()));
            if left < right {
                let row = self.row(y, left, right);
                if alpha >= 255 {
                    row.fill(color);
                } else {
                    row.iter_mut().for_each(|pixel| *pixel = blend(*pixel, color, alpha));
                }
            }
        }
    }

    /// O mesmo, mas a cor pode mudar pelo caminho, e com `edge` pinta-se só o contorno.
    /// Os cantos que estão em `square` ficam direitos.
    pub fn panel(&mut self, area: Rect, (radius, square): (i32, u8), edge: i32, paint: Paint) {
        let visible = area.meet(&self.clip);
        if visible.is_empty() || paint.alpha == 0 {
            return;
        }
        let radius = radius.min(area.w / 2).min(area.h / 2).max(0);
        let inner = area.grow(-edge);
        let inner_radius = (radius - edge).max(0);
        for y in visible.y..visible.bottom() {
            let from_edge = (y - area.y).min(area.bottom() - 1 - y);
            // Longe dos cantos e sem buraco, a linha pinta-se de uma vez.
            let is_hollow = edge > 0 && from_edge >= edge;
            if from_edge >= radius && !is_hollow && !paint.is_across {
                let color = paint.at(y - area.y, area.h);
                let row = self.row(y, visible.x, visible.right());
                if paint.alpha >= 255 {
                    row.fill(color);
                } else {
                    row.iter_mut().for_each(|pixel| *pixel = blend(*pixel, color, paint.alpha));
                }
                continue;
            }
            // O meio do buraco não tem nada para pintar.
            let side = if is_hollow { edge + inner_radius } else { area.w };
            let left = visible.x..visible.right().min(area.x + side);
            let right = visible.x.max(area.right() - side).max(left.end)..visible.right();
            for x in left.chain(right) {
                let corner = match (x >= area.x + area.w / 2, y >= area.y + area.h / 2) {
                    (false, false) => 1,
                    (true, false) => 2,
                    (true, true) => 4,
                    (false, true) => 8,
                };
                let (radius, inner_radius) = if square & corner != 0 { (0, 0) } else { (radius, inner_radius) };
                let mut cover = cover(area, radius, x, y);
                if edge > 0 {
                    cover -= if inner.contains(x, y) { self::cover(inner, inner_radius, x, y) } else { 0.0 };
                }
                let color = if paint.is_across { paint.at(x - area.x, area.w) } else { paint.at(y - area.y, area.h) };
                self.blend_pixel(x, y, color, (cover * paint.alpha as f32) as u32);
            }
        }
    }

    pub fn circle(&mut self, x: i32, y: i32, radius: i32, color: Color) {
        self.rounded(Rect::new(x - radius, y - radius, 2 * radius, 2 * radius), radius, color, 255);
    }

    /// Sombra à volta de um retângulo: mais forte junto a ele. Os cantos levam
    /// sombra também por baixo, para quem os quiser redondos.
    pub fn shadow(&mut self, area: Rect, size: i32, strength: u32) {
        let outer = area.grow(size).meet(&self.clip);
        for y in outer.y..outer.bottom() {
            for x in outer.x..outer.right() {
                if area.grow(-14).contains(x, y) {
                    continue;
                }
                let dx = (area.x - x).max(x - area.right() + 1).max(0) as f32;
                let dy = (area.y - y).max(y - area.bottom() + 1).max(0) as f32;
                let near = 1.0 - sqrt32(dx * dx + dy * dy) / size as f32;
                if near > 0.0 {
                    self.blend_pixel(x, y, 0, (near * near * strength as f32) as u32);
                }
            }
        }
    }

    pub fn line(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), color: Color) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for step in 0..=steps {
            self.blend_pixel(x0 + (x1 - x0) * step / steps, y0 + (y1 - y0) * step / steps, color, 255);
        }
    }

    /// Escreve uma linha de texto com o canto de cima à esquerda em (x, y).
    /// Devolve o x a seguir à última letra.
    pub fn text(&mut self, glyphs: &mut Glyphs, x: i32, y: i32, text: &str, style: Style) -> i32 {
        let step = font::width(style.height) as i32;
        let mut x = x;
        for letter in text.chars() {
            let cell = Rect::new(x, y, step, style.height as i32);
            let visible = cell.meet(&self.clip);
            if letter != ' ' && !visible.is_empty() {
                let glyph = glyphs.get(letter, &style);
                for row in visible.y..visible.bottom() {
                    let from = ((row - y) * glyph.width as i32 + visible.x - x) as usize;
                    let ink = &glyph.ink[from..from + visible.w as usize];
                    let pixels = {
                        let start = (row * self.width + visible.x) as usize;
                        &mut self.pixels[start..start + visible.w as usize]
                    };
                    for (pixel, ink) in pixels.iter_mut().zip(ink) {
                        match ink {
                            0 => {}
                            255 => *pixel = style.color,
                            ink => *pixel = blend(*pixel, style.color, u32::from(*ink)),
                        }
                    }
                }
            }
            x += step;
        }
        x
    }

    /// Texto centrado num retângulo.
    pub fn centered(&mut self, glyphs: &mut Glyphs, area: Rect, text: &str, style: Style) {
        let x = area.x + (area.w - style.width(text)) / 2;
        let y = area.y + (area.h - style.height as i32) / 2;
        self.text(glyphs, x, y, text, style);
    }

    /// Copia `other` para aqui, com o canto dele em (x, y).
    pub fn copy(&mut self, other: &Canvas, x: i32, y: i32) {
        self.copy_part(other, x, y, self.clip);
    }

    /// Igual, mas só muda o que estiver dentro de `part`.
    pub fn copy_part(&mut self, other: &Canvas, x: i32, y: i32, part: Rect) {
        let area = other.bounds().moved(x, y).meet(&self.clip).meet(&part);
        if area.is_empty() {
            return;
        }
        for row in area.y..area.bottom() {
            let start = ((row - y) * other.width + area.x - x) as usize;
            self.row(row, area.x, area.right()).copy_from_slice(&other.pixels[start..start + area.w as usize]);
        }
    }
    /// Pinta uma imagem por cima. Cada ponto é 0xAARRGGBB, com A a dizer quanto tapa, e
    /// `width` é a largura dela.
    pub fn blend(&mut self, pixels: &[u32], width: i32, x: i32, y: i32) {
        let bounds = Rect::new(0, 0, width, pixels.len() as i32 / width.max(1));
        let area = bounds.moved(x, y).meet(&self.clip);
        if area.is_empty() {
            return;
        }
        for row in area.y..area.bottom() {
            let start = ((row - y) * width + area.x - x) as usize;
            blend_over(self.row(row, area.x, area.right()), &pixels[start..start + area.w as usize]);
        }
    }
}

#[cfg(target_os = "none")]
fn blend_over(under: &mut [Color], top: &[u32]) {
    unsafe extern "C" {
        fn blend_row(under: *mut u32, top: *const u32, count: usize);
    }
    unsafe { blend_row(under.as_mut_ptr(), top.as_ptr(), under.len().min(top.len())) };
}

/// O mesmo que `canvas.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn blend_over(under: &mut [Color], top: &[u32]) {
    for (under, top) in under.iter_mut().zip(top) {
        let alpha = top >> 24;
        let mix = |shift: u32| ((top >> shift & 255) * alpha + (*under >> shift & 255) * (255 - alpha) + 127) / 255 << shift;
        *under = mix(16) | mix(8) | mix(0);
    }
}
