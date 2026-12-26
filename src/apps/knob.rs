//! O que aparece ao pé de um número do programa quando se carrega nele: um risco para o
//! puxar para um lado ou para o outro ou, se for uma cor, as cores todas para escolher.

use alloc::string::String;

use crate::canvas::{Canvas, Rect};
use crate::desktop::theme;
use crate::literal::{self, Literal, Tone, HUES};

const TRACK: (i32, i32) = (170, 28);
const SQUARE: (i32, i32) = (192, 128);
const STRIP: i32 = 16;
const MARGIN: i32 = 10;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// O risco dos números, e onde o rato lhe pegou.
    Track(i32),
    Square,
    Strip,
}

pub struct Knob {
    pub line: usize,
    /// Como o número estava antes de se lhe pegar.
    before: Literal,
    /// Como está agora.
    now: String,
    tone: Option<Tone>,
    held: Option<Part>,
    /// Quanto se puxou, para a pega ir atrás do rato.
    pulled: i32,
    area: Rect,
}

/// Uma troca no texto: as letras de `from` a `to` da linha passam a ser `text`.
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub text: String,
    /// Substitui a última, em vez de ser outra para desfazer.
    pub again: bool,
}

impl Knob {
    /// Para o número que está nesta coluna, se houver.
    pub fn at(line: usize, text: &str, column: usize) -> Option<Self> {
        let before = literal::literals(text).into_iter().find(|literal| literal.from <= column && column < literal.to)?;
        let (now, tone) = (before.text.clone(), before.color.map(Tone::of));
        Some(Self { line, before, now, tone, held: None, pulled: 0, area: Rect::default() })
    }

    pub fn column(&self) -> usize {
        self.before.from
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.area.contains(x, y)
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// Se já se mudou alguma coisa desde que se lhe pegou.
    pub fn is_moved(&self) -> bool {
        self.now != self.before.text
    }

    fn square(&self) -> Rect {
        Rect::new(self.area.x + MARGIN, self.area.y + MARGIN, SQUARE.0, SQUARE.1)
    }

    fn strip(&self) -> Rect {
        let square = self.square();
        Rect::new(square.x, square.bottom() + MARGIN, square.w, STRIP)
    }

    pub fn press(&mut self, x: i32, y: i32) -> Option<Change> {
        self.settle();
        let part = match self.tone {
            None => Part::Track(x),
            Some(_) if y > self.square().bottom() + MARGIN / 2 => Part::Strip,
            Some(_) => Part::Square,
        };
        self.held = Some(part);
        self.drag(x, y)
    }

    /// O que está agora é daqui para a frente o ponto de partida.
    fn settle(&mut self) {
        self.before.to = self.before.from + self.now.chars().count();
        self.before.text.clone_from(&self.now);
    }

    pub fn release(&mut self) {
        (self.held, self.pulled) = (None, 0);
    }

    pub fn drag(&mut self, x: i32, y: i32) -> Option<Change> {
        let share = |at: i32, size: i32, most: i32| at.clamp(0, size - 1) * most / (size - 1);
        let new = match (self.held?, self.tone) {
            (Part::Track(start), _) => {
                self.pulled = x - start;
                literal::stepped(&self.before.text, literal::steps(self.pulled))?
            }
            (_, None) => return None,
            (part, Some(mut tone)) => {
                let (square, strip) = (self.square(), self.strip());
                if part == Part::Strip {
                    tone.hue = share(x - strip.x, strip.w, HUES - 1);
                } else {
                    tone.strength = share(x - square.x, square.w, 255);
                    tone.light = 255 - share(y - square.y, square.h, 255);
                }
                self.tone = Some(tone);
                literal::written(tone.color(), &self.before.text)
            }
        };
        if new == self.now {
            return None;
        }
        let again = self.is_moved();
        self.now.clone_from(&new);
        Some(Change { from: self.before.from, to: self.before.to, text: new, again })
    }

    /// `x` é onde começa o número e `y` a linha dele, que tem `height` de altura. `limits` é
    /// onde pode aparecer.
    pub fn draw(&mut self, canvas: &mut Canvas, x: i32, y: i32, height: i32, limits: Rect) {
        let (w, h) = if self.tone.is_some() { (SQUARE.0 + 2 * MARGIN, SQUARE.1 + STRIP + 3 * MARGIN) } else { TRACK };
        // Enquanto se lhe pega não foge do rato.
        if self.held.is_none() {
            let below = y + height + 4;
            let y = if below + h <= limits.bottom() { below } else { y - h - 4 };
            self.area = Rect::new((x - 8).min(limits.right() - w).max(limits.x), y, w, h);
        }
        canvas.shadow(self.area, 10, 110);
        canvas.rounded(self.area, 8, theme::PANEL, 255);
        match self.tone {
            None => self.draw_track(canvas),
            Some(tone) => self.draw_colors(canvas, tone),
        }
    }

    fn draw_track(&self, canvas: &mut Canvas) {
        let area = self.area;
        let (middle, y) = (area.x + area.w / 2, area.y + area.h / 2);
        canvas.rounded(Rect::new(area.x + 24, y - 2, area.w - 48, 4), 2, 0x4a5068, 255);
        for side in [-1, 1] {
            // Uma seta para cada lado.
            let tip = middle + side * (area.w / 2 - 8);
            for row in -4..=4_i32 {
                let start = tip - side * row.abs();
                canvas.fill(Rect::new(start.min(start - side * 2), y + row, 2, 1), theme::DIM);
            }
        }
        let reach = area.w / 2 - 30;
        let x = middle + self.pulled.clamp(-reach, reach);
        canvas.circle(x, y, 8, theme::ACCENT);
    }

    fn draw_colors(&self, canvas: &mut Canvas, tone: Tone) {
        let (square, strip) = (self.square(), self.strip());
        canvas.paint(square, |x, y| {
            Tone { strength: (x - square.x) * 255 / (square.w - 1), light: 255 - (y - square.y) * 255 / (square.h - 1), ..tone }.color()
        });
        canvas.paint(strip, |x, _| Tone { hue: (x - strip.x) * (HUES - 1) / (strip.w - 1), strength: 255, light: 255 }.color());
        let mut mark = |x: i32, y: i32, color| {
            canvas.circle(x, y, 7, 0xffffff);
            canvas.circle(x, y, 5, color);
        };
        let place = |share: i32, most: i32, size: i32| share * (size - 1) / most;
        mark(square.x + place(tone.strength, 255, square.w), square.y + place(255 - tone.light, 255, square.h), tone.color());
        mark(strip.x + place(tone.hue, HUES - 1, strip.w), strip.y + strip.h / 2, Tone { strength: 255, light: 255, ..tone }.color());
    }
}
