//! A coluna do Editor com que se anda num programa linha a linha: os botões e como estão as
//! variáveis ou, em Assembly, os registos.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::{draw_button, STATUS, TOOLBAR};
use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::debug::Stopped;
use crate::desktop::theme;

pub const WIDTH: i32 = 268;
const BUTTON: i32 = 28;
const GAP: i32 = 8;
const LINE: i32 = 19;
const LETTER: i32 = 8;
/// Letras do nome de uma variável.
const MOST_NAME: usize = 12;

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Step,
    Over,
    Until,
    Continue,
    Pause,
    End,
}

/// O que se pode fazer, em duas colunas.
fn buttons(stopped: bool) -> &'static [(Button, &'static str)] {
    if stopped {
        &[(Button::Step, "Uma linha"), (Button::Over, "Sem entrar"), (Button::Until, "Até ao cursor"), (Button::Continue, "Continuar"), (Button::End, "Acabar")]
    } else {
        &[(Button::Pause, "Pausa"), (Button::End, "Acabar")]
    }
}

fn area(bounds: Rect) -> Rect {
    Rect::new(bounds.w - WIDTH, TOOLBAR, WIDTH, bounds.h - TOOLBAR - STATUS)
}

fn places(bounds: Rect, stopped: bool) -> impl Iterator<Item = (Rect, Button, &'static str)> {
    let area = area(bounds);
    let width = (WIDTH - 3 * GAP) / 2;
    buttons(stopped).iter().enumerate().map(move |(index, (button, label))| {
        let (column, row) = (index as i32 % 2, index as i32 / 2);
        (Rect::new(area.x + GAP + column * (width + GAP), area.y + GAP + row * (BUTTON + GAP), width, BUTTON), *button, *label)
    })
}

/// O botão neste sítio da janela. `None` por fora se não for nesta coluna.
pub fn hit(bounds: Rect, stopped: bool, x: i32, y: i32) -> Option<Option<Button>> {
    let button = || places(bounds, stopped).find(|(area, ..)| area.contains(x, y)).map(|(_, button, _)| button);
    area(bounds).contains(x, y).then(button)
}

/// `place` diz onde o programa parou, e `aliases` que nomes têm os registos nele.
pub fn draw(canvas: &mut Canvas, glyphs: &mut Glyphs, stopped: Option<&Arc<Stopped>>, place: &str, aliases: &[(&str, &str)]) {
    let bounds = canvas.bounds();
    let area = area(bounds);
    canvas.fill(area, theme::WINDOW);
    let mut y = area.y + GAP;
    for (place, button, label) in places(bounds, stopped.is_some()) {
        let color = if matches!(button, Button::Step | Button::Pause) { theme::ACCENT } else { theme::BUTTON };
        draw_button(canvas, glyphs, place, label, color, false, 16);
        y = place.bottom() + GAP;
    }
    let room = ((WIDTH - 2 * GAP) / LETTER) as usize;
    let cut = |text: &str, room: usize| text.chars().take(room).collect::<String>();
    canvas.text(glyphs, area.x + GAP, y + 2, &cut(place, room), Style::new(16, theme::GOOD));
    y += LINE + GAP;
    let Some(stopped) = stopped else { return };
    let rows = ((area.bottom() - y) / LINE).max(0) as usize;
    let longest = stopped.registers.iter().map(|register| register.name.chars().count()).max().unwrap_or(0);
    let start = (longest + 1).clamp(4, MOST_NAME + 1);
    let mut shown: Vec<_> = stopped.registers.iter().collect();
    if shown.len() > rows {
        // Não cabem todos: ficam os que acabaram de mudar, e depois os outros por ordem.
        shown.sort_by_key(|register| !register.is_new);
        shown.truncate(rows);
    }
    for register in shown {
        let ink = if register.is_new { theme::WARNING } else { theme::TEXT };
        if register.is_new {
            canvas.fill(Rect::new(area.x, y, WIDTH, LINE), 0x3a3222);
        }
        canvas.text(glyphs, area.x + GAP, y + 1, &cut(&register.name, MOST_NAME), Style::new(16, theme::DIM));
        let value = cut(&register.value, room - start);
        let end = canvas.text(glyphs, area.x + GAP + start as i32 * LETTER, y + 1, &value, Style::new(16, ink)) + LETTER;
        let left = ((area.right() - GAP - end) / LETTER).max(0) as usize;
        let alias = aliases.iter().rev().find(|(other, _)| register.name.split('.').next() == Some(other)).map_or("", |(_, alias)| alias);
        let note = [alias, register.meaning.as_str()].join(if alias.is_empty() { "" } else { " " });
        canvas.text(glyphs, end, y + 1, &cut(&note, left), Style::new(16, theme::DIM));
        y += LINE;
    }
}
