//! Onde se pinta uma página: na janela, ou numa folha de papel (`press`). O que não se sabe passar
//! para o papel pinta-se numa folha à parte, que é da janela, e vai como uma imagem.

use core::cell::{Cell, RefCell, RefMut};

use super::bend::Sheet;
use super::page::Area;
use super::painter::{Painter, WHITE};
use super::press::{Photo, Press};
use super::rounds::Round;
use super::*;

/// O papel onde se está a escrever.
pub struct Desk {
    pub press: RefCell<Press>,
    /// Quantas folhas à parte há abertas: enquanto houver alguma, pinta-se nela.
    aside: Cell<usize>,
    /// O tamanho do que se vê de cada vez.
    pub size: (i32, i32),
    /// As fotografias que vão tal como vieram.
    pub photos: BTreeMap<usize, Photo>,
}

impl Desk {
    pub fn new(press: Press, size: (i32, i32)) -> Self {
        Desk { press: RefCell::new(press), aside: Cell::new(0), size, photos: BTreeMap::new() }
    }
}

#[derive(Clone, Copy)]
pub struct Board<'a> {
    window: &'a Window,
    desk: Option<&'a Desk>,
    /// Numa página de dentro de outra: quanto se desvia o que se pinta, e onde pode pintar.
    shift: (i32, i32),
    limit: Option<Area>,
    pub width: i32,
    pub height: i32,
}

/// Quantas linhas se pintam à parte de cada vez.
const BAND: i32 = 512;
const SQUARE: rounds::Corners = [[0.0; 2]; 4];
/// Os cantos dos botões do vibeOS.
const USUAL: i32 = 8;

fn evenly(area: Area, radius: i32) -> Round {
    Round::new(area, [[radius as f32; 2]; 4])
}

impl<'a> Board<'a> {
    pub fn screen(window: &'a Window) -> Self {
        Board { window, desk: None, shift: (0, 0), limit: None, width: window.width, height: window.height }
    }

    /// Uma folha tem o cimo onde a janela tem o fim da barra.
    pub fn paper(window: &'a Window, desk: &'a Desk) -> Self {
        Board { window, desk: Some(desk), shift: (0, 0), limit: None, width: desk.size.0 + SCROLL, height: desk.size.1 + BAR }
    }

    /// O papel, se é nele que se está a pintar agora.
    pub fn desk(&self) -> Option<&'a Desk> {
        self.desk.filter(|desk| desk.aside.get() == 0)
    }

    pub fn press(&self) -> Option<RefMut<'a, Press>> {
        self.desk().map(|desk| desk.press.borrow_mut())
    }

    /// Para uma página de dentro: o que ela pinta vai desviado, e não sai de `limit`.
    pub fn within(mut self, (x, y): (i32, i32), limit: Area) -> Self {
        let own = Area { x: limit.x + self.shift.0, y: limit.y + self.shift.1, ..limit };
        self.limit = Some(self.limit.map_or(own, |outer| outer.meet(own)));
        self.shift = (self.shift.0 + x, self.shift.1 + y);
        self
    }

    pub fn clip(&self, x: i32, y: i32, w: i32, h: i32) {
        let mut area = Area { x: x + self.shift.0, y: y + self.shift.1, w, h };
        if let Some(limit) = self.limit {
            area = area.meet(limit);
        }
        let Area { x, y, w, h } = area;
        match self.press() {
            Some(mut press) => press.clip = Area { x, y, w, h },
            None => self.window.clip(x, y, w, h),
        }
    }

    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => press.fill(&Round::new(Area { x, y, w, h }, SQUARE), 0xff00_0000 | color),
            None => self.window.fill(x, y, w, h, color),
        }
    }

    pub fn rounded(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => press.fill(&evenly(Area { x, y, w, h }, USUAL), 0xff00_0000 | color),
            None => self.window.rounded(x, y, w, h, color),
        }
    }

    /// Um retângulo de uma cor só, 0xAARRGGBB; com `edge` é só o contorno.
    pub fn panel(&self, (x, y): (i32, i32), (w, h): (i32, i32), radius: i32, edge: i32, color: u32) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        let Some(mut press) = self.press() else { return self.window.panel((x, y), (w, h), (radius, 0), edge, color, None) };
        let own = evenly(Area { x, y, w, h }, radius);
        if edge > 0 { press.ring(&own, &own.inside([edge as f32; 4]), color) } else { press.fill(&own, color) }
    }

    pub fn circle(&self, x: i32, y: i32, radius: i32, color: u32) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => press.fill(&evenly(Area { x: x - radius, y: y - radius, w: 2 * radius + 1, h: 2 * radius + 1 }, radius + 1), 0xff00_0000 | color),
            None => self.window.circle(x, y, radius, color),
        }
    }

    pub fn styled(&self, x: i32, y: i32, size: i32, color: u32, is_bold: bool, text: &str) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => press.strokes((x, y), size, color, is_bold, text),
            None => self.window.styled(x, y, size, color, is_bold, text),
        }
    }

    pub fn pixels(&self, x: i32, y: i32, width: i32, pixels: &[u32]) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => {
                let whole: Vec<u32> = pixels.iter().map(|dot| dot | 0xff00_0000).collect();
                press.pixels(Area { x, y, w: width, h: pixels.len() as i32 / width.max(1) }, &whole);
            }
            None => self.window.pixels(x, y, width, pixels),
        }
    }

    pub fn sprite(&self, x: i32, y: i32, width: i32, pixels: &[u32]) {
        let (x, y) = (x + self.shift.0, y + self.shift.1);
        match self.press() {
            Some(mut press) => press.pixels(Area { x, y, w: width, h: pixels.len() as i32 / width.max(1) }, pixels),
            None => self.window.sprite(x, y, width, pixels),
        }
    }

    /// Do papel não se lê nada: só da janela.
    pub fn peek(&self, at: (i32, i32), size: (i32, i32)) -> Option<Vec<u32>> {
        let at = (at.0 + self.shift.0, at.1 + self.shift.1);
        if self.desk().is_some() { None } else { self.window.peek(at, size) }
    }

    pub fn layer(&self, at: (i32, i32), size: (i32, i32), color: u32, draw: impl FnOnce()) -> Option<Vec<u32>> {
        let at = (at.0 + self.shift.0, at.1 + self.shift.1);
        let aside = self.desk.map(|desk| &desk.aside);
        aside.inspect(|aside| aside.set(aside.get() + 1));
        let pixels = self.window.layer(at, size, color, draw);
        aside.inspect(|aside| aside.set(aside.get() - 1));
        pixels
    }
}

impl Painter<'_> {
    /// Pinta uma coisa numa folha à parte e passa-a para o papel como uma imagem.
    pub fn developed(&self, area: Area, draw: &dyn Fn()) {
        self.developed_beyond(area, 0, &|_| draw());
    }

    /// O mesmo, para o que também depende dos pontos à volta, até `reach` de distância. `draw`
    /// recebe o bocado onde se pode pintar.
    pub fn developed_beyond(&self, area: Area, reach: i32, draw: &dyn Fn(Area)) {
        let Some(clip) = self.window.press().map(|press| press.clip) else { return };
        let area = area.meet(clip);
        if area.w <= 0 || area.h <= 0 {
            return;
        }
        let bottom = area.y + area.h;
        // Às tiras: uma folha inteira, com tantos pontos, gastava a memória toda.
        for top in (area.y..bottom).step_by(BAND as usize) {
            let part = Area { y: top, h: BAND.min(bottom - top), ..area };
            let room = Area { y: top - reach, h: part.h + 2 * reach, ..area }.meet(area);
            let on = |color: u32| self.window.layer((room.x, room.y), (room.w, room.h), color, || draw(room));
            let Some((black, white)) = on(0).zip(on(WHITE)) else { return };
            let mut pixels = Sheet::between(room, black, &white).into_pixels();
            pixels.drain(..((part.y - room.y) * room.w) as usize);
            pixels.truncate((part.w * part.h) as usize);
            self.window.sprite(part.x, part.y, part.w, &pixels);
        }
    }
}
