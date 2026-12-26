//! A calculadora em janela: usa a mesma conta do comando `calc`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::draw_button;
use crate::calc::Calculator;
use crate::canvas::{Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;

const KEYS: [[&str; 5]; 6] = [
    ["C", "(", ")", "←", "√"],
    ["7", "8", "9", "÷", "^"],
    ["4", "5", "6", "×", "%"],
    ["1", "2", "3", "-", "π"],
    ["0", ".", "ans", "+", "ln"],
    ["sin", "cos", "tan", "=", "="],
];
const DISPLAY: i32 = 104;
const GAP: i32 = 8;

struct State {
    calculator: Calculator,
    sum: String,
    result: String,
    failed: bool,
    /// O que se escrever a seguir começa uma conta nova.
    finished: bool,
}

fn keys(bounds: Rect) -> Vec<(Rect, &'static str)> {
    let (columns, rows) = (KEYS[0].len() as i32, KEYS.len() as i32);
    let width = (bounds.w - GAP * (columns + 1)) / columns;
    let height = (bounds.h - DISPLAY - GAP * (rows + 1)) / rows;
    let mut all = Vec::new();
    for (row, labels) in KEYS.iter().enumerate() {
        for (column, label) in labels.iter().enumerate() {
            // Dois iguais seguidos são uma tecla só, larga.
            if column > 0 && labels[column - 1] == *label {
                if let Some((area, _)) = all.last_mut() {
                    let area: &mut Rect = area;
                    area.w += width + GAP;
                }
                continue;
            }
            let x = GAP + column as i32 * (width + GAP);
            let y = DISPLAY + GAP + row as i32 * (height + GAP);
            all.push((Rect::new(x, y, width, height), *label));
        }
    }
    all
}

impl State {
    fn press(&mut self, label: &str) {
        match label {
            "C" => {
                self.sum.clear();
                self.result.clear();
                self.failed = false;
            }
            "←" => drop(self.sum.pop()),
            "=" => {
                let sum = self.sum.replace('÷', "/").replace('×', "*").replace('π', "pi").replace('√', "sqrt");
                if sum.trim().is_empty() {
                    return;
                }
                (self.result, self.failed) = match self.calculator.evaluate(&sum) {
                    Ok(number) => (number.to_string(), false),
                    Err(reason) => (reason, true),
                };
                self.finished = !self.failed;
                return;
            }
            label => {
                // Depois de um resultado, um sinal continua a conta a partir dele.
                if self.finished {
                    self.sum.clear();
                    if "÷×-+%^/*".contains(label) {
                        self.sum.push_str("ans");
                    }
                }
                self.sum.push_str(label);
                if matches!(label, "√" | "ln" | "sin" | "cos" | "tan") {
                    self.sum.push('(');
                }
            }
        }
        self.finished = false;
    }

    fn draw(&self, window: &mut Window, held: Option<usize>) {
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            canvas.rounded(Rect::new(GAP, GAP, bounds.w - 2 * GAP, DISPLAY - GAP), 10, theme::PAPER, 255);
            // As contas compridas mostram o fim, que é onde se está a escrever.
            let mut line = |text: &str, y: i32, style: Style| {
                let room = ((bounds.w - 4 * GAP) / style.width("0")) as usize;
                let skip = text.chars().count().saturating_sub(room);
                let shown: String = text.chars().skip(skip).collect();
                canvas.text(&mut glyphs, bounds.w - 2 * GAP - style.width(&shown), y, &shown, style);
            };
            line(if self.sum.is_empty() { "0" } else { &self.sum }, 20, Style::new(20, theme::DIM));
            if self.failed {
                line(&self.result, 62, Style::new(16, theme::BAD));
            } else {
                // Um resultado comprido encolhe até caber.
                let heights = [40, 32, 24, 16];
                let fits = |height: &usize| Style::new(*height, 0).width(&self.result) < bounds.w - 4 * GAP;
                line(&self.result, 52, Style::new(heights.into_iter().find(fits).unwrap_or(16), theme::TEXT));
            }
            for (index, (area, label)) in keys(bounds).into_iter().enumerate() {
                let color = match label {
                    "=" => theme::ACCENT,
                    "C" | "←" => 0x57405a,
                    "÷" | "×" | "-" | "+" => 0x4a4680,
                    label if label.len() == 1 && label.as_bytes()[0].is_ascii_digit() || label == "." => 0x3d4359,
                    _ => theme::PANEL,
                };
                draw_button(canvas, &mut glyphs, area, label, color, held == Some(index), if label.len() > 2 && label.is_ascii() { 18 } else { 24 });
            }
        }
        window.show();
    }
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Calculadora", 340, 480) else { return };
    let mut state =
        State { calculator: Calculator::default(), sum: String::new(), result: String::new(), failed: false, finished: false };
    let mut held = None;
    loop {
        state.draw(&mut window, held);
        match window.wait(None) {
            Some(Event::Close) => return,
            Some(Event::Press(x, y)) => {
                let keys = keys(window.canvas.bounds());
                held = keys.iter().position(|(area, _)| area.contains(x, y));
                if let Some(index) = held {
                    state.press(keys[index].1);
                }
            }
            Some(Event::Release(..)) => held = None,
            Some(Event::Key(key, _)) => match key {
                Key::Enter | Key::Char('=') => state.press("="),
                Key::Backspace => state.press("←"),
                Key::Escape | Key::Delete => state.press("C"),
                Key::Char(letter) => state.press(letter.encode_utf8(&mut [0; 4])),
                _ => {}
            },
            _ => {}
        }
    }
}
