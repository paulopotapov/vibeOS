//! Os menus que o botão direito abre: onde ficam, que linha está escolhida e como se pintam.
//! O que cada linha faz é com quem os abre.

use alloc::borrow::Cow;
use alloc::vec::Vec;

use crate::canvas::{Canvas, Glyphs, Rect, Style};

const ROW: i32 = 28;
const LINE: i32 = 9;
const EDGE: i32 = 6;

pub struct Menu<T> {
    pub area: Rect,
    /// Um nome vazio é só um risco.
    items: Vec<(Cow<'static, str>, T)>,
    chosen: Option<usize>,
}

fn height(name: &str) -> i32 {
    if name.is_empty() { LINE } else { ROW }
}

impl<T> Menu<T> {
    /// Com o canto em `x, y`, ou mais para dentro se não couber em `limits`.
    pub fn new<N: Into<Cow<'static, str>>>(x: i32, y: i32, limits: Rect, items: Vec<(N, T)>) -> Self {
        let items: Vec<(Cow<'static, str>, T)> = items.into_iter().map(|(name, what)| (name.into(), what)).collect();
        let letters = items.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0) as i32;
        let (w, h) = (letters * 8 + 44, items.iter().map(|(name, _)| height(name)).sum::<i32>() + 2 * EDGE);
        let area = Rect::new(x.min(limits.right() - w).max(limits.x), y.min(limits.bottom() - h).max(limits.y), w, h);
        Self { area, items, chosen: None }
    }

    fn rows(&self) -> impl Iterator<Item = (usize, &str, Rect)> {
        let mut y = self.area.y + EDGE;
        self.items.iter().enumerate().map(move |(index, (name, _))| {
            let row = Rect::new(self.area.x + EDGE, y, self.area.w - 2 * EDGE, height(name));
            y += row.h;
            (index, &**name, row)
        })
    }

    /// O rato está aqui. Verdade se mudou alguma coisa.
    pub fn point(&mut self, x: i32, y: i32) -> bool {
        let new = self.rows().find(|(_, name, row)| !name.is_empty() && row.contains(x, y)).map(|(index, ..)| index);
        core::mem::replace(&mut self.chosen, new) != new
    }

    /// Anda para a linha de cima ou de baixo, a dar a volta.
    pub fn step(&mut self, down: bool) {
        let count = self.items.len();
        let mut at = self.chosen.unwrap_or(if down { count - 1 } else { 0 });
        for _ in 0..count {
            at = (at + if down { 1 } else { count - 1 }) % count;
            if !self.items[at].0.is_empty() {
                self.chosen = Some(at);
                return;
            }
        }
    }

    /// O que faz a linha escolhida.
    pub fn take(mut self) -> Option<T> {
        Some(self.items.swap_remove(self.chosen?).1)
    }

    pub fn draw(&self, canvas: &mut Canvas, glyphs: &mut Glyphs) {
        canvas.shadow(self.area, 14, 110);
        canvas.rounded(self.area.grow(1), 11, 0x4a5068, 255);
        canvas.rounded(self.area, 10, 0x282c3a, 255);
        for (index, name, row) in self.rows() {
            if name.is_empty() {
                canvas.fill(Rect::new(row.x + 8, row.y + LINE / 2, row.w - 16, 1), 0x4a5068);
                continue;
            }
            if self.chosen == Some(index) {
                canvas.rounded(row, 7, 0x7c6cff, 255);
            }
            canvas.text(glyphs, row.x + 14, row.y + 6, name, Style::new(16, 0xe6e8f0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Menu<char> {
        Menu::new(790, 590, Rect::new(0, 0, 800, 600), Vec::from([("Abrir", 'a'), ("", ' '), ("Apagar", 'b')]))
    }

    #[test]
    fn it_stays_on_the_screen() {
        let menu = menu();
        assert_eq!((menu.area.right(), menu.area.bottom()), (800, 600));
        assert_eq!(menu.area.h, 2 * ROW + LINE + 2 * EDGE);
    }

    #[test]
    fn lines_are_not_choices() {
        let mut menu = menu();
        let (x, y) = (menu.area.x + 20, menu.area.y + EDGE);
        assert!(menu.point(x, y + 5) && !menu.point(x, y + 6));
        assert!(menu.point(x, y + ROW + 2));
        assert_eq!(menu.chosen, None);
        menu.step(false);
        assert_eq!(menu.chosen, Some(2));
        menu.step(true);
        menu.step(true);
        assert_eq!(menu.take(), Some('b'));
        assert_eq!(self::menu().take(), None);
    }
}
