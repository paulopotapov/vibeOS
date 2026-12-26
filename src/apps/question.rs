//! A janela que pergunta se um programa pode fazer algo. É o sistema que a abre: o
//! programa não a consegue pintar, nem carregar nos botões.

use alloc::string::String;

use super::draw_button;
use crate::canvas::{Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;
use crate::{clock, scheduler};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    No,
    Once,
    Always,
}

const WIDTH: i32 = 520;
const HEIGHT: i32 = 180;
/// Quem estava a jogar ou a escrever pode carregar sem querer: ao princípio não conta.
const DEAF_MS: u64 = 600;

fn buttons(bounds: Rect, can_save: bool) -> impl Iterator<Item = (Rect, &'static str, Answer)> {
    let width = (bounds.w - 80) / 3;
    [("Não", Answer::No), ("Só desta vez", Answer::Once), ("Sempre", Answer::Always)]
        .into_iter()
        .take(if can_save { 3 } else { 2 })
        .enumerate()
        .map(move |(index, (label, answer))| (Rect::new(20 + index as i32 * (width + 20), bounds.h - 60, width, 40), label, answer))
}

fn draw(window: &mut Window, who: &str, what: &str, can_save: bool, chosen: usize, ready: bool) {
    let bounds = window.canvas.bounds();
    {
        let mut glyphs = desktop::glyphs();
        let canvas = &mut window.canvas;
        canvas.fill(bounds, theme::WINDOW);
        canvas.rounded(Rect::new(0, 0, 6, bounds.h), 0, theme::WARNING, 255);
        canvas.text(&mut glyphs, 20, 22, who, Style::new(16, theme::TEXT).bold());
        let text = alloc::format!("quer {what}.");
        // Um nome comprido passa para a linha de baixo.
        let letters = ((bounds.w - 40) / 8).max(1) as usize;
        let mut rest = text.chars();
        for row in 0..3 {
            let line: String = rest.by_ref().take(letters).collect();
            canvas.text(&mut glyphs, 20, 50 + 22 * row, &line, Style::new(16, theme::TEXT));
        }
        for (index, (area, label, _)) in buttons(bounds, can_save).enumerate() {
            if index == chosen {
                canvas.rounded(area.grow(3), 11, theme::TEXT, 255);
            }
            draw_button(canvas, &mut glyphs, area, label, if index == 0 { theme::ACCENT } else { theme::BUTTON }, !ready, 16);
        }
    }
    window.show();
}

/// Espera pela resposta. Fechar a janela é dizer que não.
pub fn ask(who: &str, what: &str, can_save: bool) -> Answer {
    let Some(mut window) = Window::open("Autorização", WIDTH, HEIGHT) else { return Answer::No };
    let ready_at = clock::milliseconds() + DEAF_MS;
    let count = buttons(window.canvas.bounds(), can_save).count();
    let (mut chosen, mut held) = (0, None);
    loop {
        let left = ready_at.saturating_sub(clock::milliseconds());
        draw(&mut window, who, what, can_save, chosen, left == 0);
        let event = window.wait_unless((left > 0).then_some(left), scheduler::is_doomed);
        if scheduler::is_doomed() {
            return Answer::No;
        }
        let hit = |window: &Window, x, y| buttons(window.canvas.bounds(), can_save).position(|(area, ..)| area.contains(x, y));
        match event {
            Some(Event::Close) => return Answer::No,
            _ if left > 0 => {}
            Some(Event::Press(x, y)) => held = hit(&window, x, y),
            Some(Event::Release(x, y)) => {
                let up = hit(&window, x, y);
                if let Some((.., answer)) = up.filter(|_| up == held).and_then(|index| buttons(window.canvas.bounds(), can_save).nth(index)) {
                    return answer;
                }
            }
            Some(Event::Key(key, shift)) => match key {
                Key::Escape => return Answer::No,
                Key::Left => chosen = chosen.saturating_sub(1),
                Key::Right => chosen = (chosen + 1).min(count - 1),
                Key::Tab => chosen = (chosen + if shift { count - 1 } else { 1 }) % count,
                Key::Enter => return buttons(window.canvas.bounds(), can_save).nth(chosen).map_or(Answer::No, |(.., answer)| answer),
                _ => {}
            },
            _ => {}
        }
    }
}
