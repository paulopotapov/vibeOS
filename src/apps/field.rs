//! Uma pergunta com uma resposta por escrito, na faixa do fundo de uma janela.

use alloc::string::String;

use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::desktop::theme;
use crate::keys::Key;
use crate::line::{Change, Line};

pub struct Field {
    question: &'static str,
    line: Line<'static>,
}

pub enum Answer {
    Waiting,
    Done(String),
    GivenUp,
}

impl Field {
    pub fn new(question: &'static str, text: &str) -> Self {
        Self { question, line: Line::with_text(text) }
    }

    pub fn text(&self) -> &str {
        self.line.text()
    }

    pub fn press(&mut self, key: Key) -> Answer {
        match key {
            Key::Escape => Answer::GivenUp,
            Key::Ctrl('v') => {
                let text = crate::clipboard::get();
                text.chars().filter(|letter| !letter.is_control()).for_each(|letter| drop(self.line.press(Key::Char(letter))));
                Answer::Waiting
            }
            key => match self.line.press(key) {
                Change::Done => Answer::Done(String::from(self.line.text())),
                Change::Cancel => Answer::GivenUp,
                _ => Answer::Waiting,
            },
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, glyphs: &mut Glyphs) {
        let area = super::status_area(canvas.bounds());
        let style = Style::new(16, theme::TEXT);
        canvas.fill(area, theme::ACCENT);
        let x = canvas.text(glyphs, 12, area.y + 6, self.question, style.bold()) + 12;
        let field = Rect::new(x, area.y + 3, area.w - x - 6, area.h - 6);
        canvas.rounded(field, 6, theme::PAPER, 255);
        // Se não couber, vê-se a parte à volta do cursor.
        let room = ((field.w - 20) / 8).max(1) as usize;
        let cursor = self.line.text().chars().count() - self.line.after_cursor();
        let skip = cursor.saturating_sub(room);
        let shown: String = self.line.text().chars().skip(skip).take(room).collect();
        canvas.text(glyphs, field.x + 8, area.y + 6, &shown, style);
        canvas.fill(Rect::new(field.x + 7 + (cursor - skip) as i32 * 8, area.y + 6, 2, 16), theme::ACCENT);
    }
}
