//! O que o computador está a fazer: que tarefas existem, quanto CPU gastam e
//! quanta memória está ocupada.

use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::{draw_button, draw_status};
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;
use crate::scheduler::{self, Info};
use crate::{clock, memory};

const PERIOD_MS: u64 = 1_000;
const GRAPH: i32 = 120;
const ROW: i32 = 24;
const HEADER: i32 = 230;
const SAMPLES: usize = 60;
/// Uma por CPU.
const CPU_COLORS: [Color; 4] = [theme::GOOD, 0x5fd0d8, theme::WARNING, 0xff7eb6];

/// O que se mediu num segundo, em percentagem.
struct Sample {
    cpus: Vec<i32>,
    memory: i32,
}

impl Sample {
    fn busy(&self) -> i32 {
        self.cpus.iter().sum::<i32>() / self.cpus.len().max(1) as i32
    }
}

struct State {
    /// Um por segundo.
    history: VecDeque<Sample>,
    before: Vec<Info>,
    time: u64,
    /// Tarefa, e quantos por cento do CPU gastou no último segundo.
    tasks: Vec<(Info, i32)>,
    selected: Option<scheduler::Id>,
    message: Option<(String, bool)>,
}

impl State {
    fn measure(&mut self) {
        let now = clock::milliseconds();
        let elapsed = (now - self.time).max(1);
        let tasks: Vec<Info> = scheduler::list().collect();
        self.tasks = tasks
            .iter()
            .map(|task| {
                let old = self.before.iter().find(|old| old.id == task.id).map_or(0, |old| old.milliseconds);
                (*task, (task.milliseconds.saturating_sub(old) * 100 / elapsed).min(100) as i32)
            })
            .collect();
        self.tasks.sort_by_key(|(task, share)| (-share, task.id));
        // O que cada CPU não passou a dormir.
        let mut idle: Vec<_> = self.tasks.extract_if(.., |(task, _)| task.is_idle).collect();
        idle.sort_by_key(|(task, _)| task.id);
        let cpus = idle.iter().map(|(_, share)| 100 - share).collect();
        let usage = memory::usage();
        if self.history.len() == SAMPLES {
            self.history.pop_front();
        }
        self.history.push_back(Sample { cpus, memory: (usage.used * 100 / usage.capacity.max(1)) as i32 });
        (self.before, self.time) = (tasks, now);
    }

    /// Um quadro com o que se passou no último minuto, o mais novo à direita. `bars` é o total
    /// e `lines` são as partes dele, cada uma da sua cor.
    fn graph(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, name: &str, color: Color, bars: impl Fn(&Sample) -> i32, lines: impl Fn(&Sample, usize) -> Option<i32>) {
        canvas.rounded(area, 10, theme::PAPER, 255);
        let step = (area.w - 16) / SAMPLES as i32;
        let place = |index: usize, value: i32| (area.right() - 8 - index as i32 * step - step / 2, area.bottom() - 8 - value * (area.h - 38) / 100);
        for (index, sample) in self.history.iter().rev().enumerate() {
            let (x, y) = place(index, bars(sample).max(1));
            canvas.fill(Rect::new(x - step / 2, y, (step - 1).max(1), area.bottom() - 8 - y), color);
        }
        for (line, color) in CPU_COLORS.into_iter().enumerate() {
            let mut before = None;
            for (index, sample) in self.history.iter().rev().enumerate() {
                let Some(value) = lines(sample, line) else { break };
                let here = place(index, value);
                if let Some((x, y)) = before.replace(here) {
                    canvas.line((x, y), here, color);
                    canvas.line((x, y + 1), (here.0, here.1 + 1), color);
                }
            }
        }
        let last = self.history.back().map_or(0, &bars);
        canvas.text(glyphs, area.x + 10, area.y + 6, &alloc::format!("{name} {last}%"), Style::new(16, theme::TEXT));
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            let half = (bounds.w - 36) / 2;
            self.graph(canvas, &mut glyphs, Rect::new(12, 12, half, GRAPH), "CPU", 0x2f3448, Sample::busy, |sample, cpu| sample.cpus.get(cpu).copied());
            self.graph(canvas, &mut glyphs, Rect::new(24 + half, 12, half, GRAPH), "Memória", theme::ACCENT, |sample| sample.memory, |_, _| None);
            // Quanto vai agora cada um, na cor da linha dele.
            let cpus = self.history.back().map_or(&[][..], |sample| &sample.cpus);
            for (index, (busy, color)) in cpus.iter().zip(CPU_COLORS).rev().enumerate() {
                canvas.text(&mut glyphs, half - 24 - index as i32 * 32, 18, &alloc::format!("{busy:>3}"), Style::new(16, color));
            }
            let usage = memory::usage();
            let active = self.tasks.iter().filter(|(task, _)| !task.is_idle).count();
            let summary = alloc::format!(
                "{} tarefas ativas · {} CPUs · {} de {} MiB · ligado há {} s",
                active,
                cpus.len(),
                usage.used >> 20,
                usage.capacity >> 20,
                clock::milliseconds() / 1_000,
            );
            canvas.text(&mut glyphs, 14, GRAPH + 22, &summary, Style::new(16, theme::DIM));
            let title = Style::new(16, theme::DIM);
            for (x, text) in [(14, " id"), (62, "nome"), (bounds.w - 218, "estado"), (bounds.w - 90, "CPU")] {
                canvas.text(&mut glyphs, x, HEADER - 24, text, title);
            }
            for (index, (task, share)) in self.tasks.iter().enumerate() {
                let y = HEADER + index as i32 * ROW;
                if self.selected == Some(task.id) {
                    canvas.rounded(Rect::new(8, y - 3, bounds.w - 16, ROW - 1), 6, theme::ACCENT, 110);
                }
                let style = Style::new(16, theme::TEXT);
                canvas.text(&mut glyphs, 14, y, &alloc::format!("{:>3}", task.id), Style::new(16, theme::DIM));
                canvas.text(&mut glyphs, 62, y, task.name.as_str(), style);
                canvas.text(&mut glyphs, bounds.w - 218, y, task.state, Style::new(16, theme::DIM));
                canvas.text(&mut glyphs, bounds.w - 90, y, &alloc::format!("{share:>3}%"), style);
            }
            let ram_free = usage.capacity.saturating_sub(usage.used);
            let ram_bar = Rect::new(14, GRAPH + 46, bounds.w - 28, 8);
            canvas.rounded(ram_bar, 4, theme::PAPER, 255);
            let ram_used = ((usage.used as u64 * ram_bar.w as u64) / usage.capacity.max(1) as u64) as i32;
            canvas.rounded(Rect::new(ram_bar.x, ram_bar.y, ram_used, ram_bar.h), 4, theme::ACCENT, 255);
            canvas.text(&mut glyphs, 14, GRAPH + 58, &alloc::format!("RAM usada {} MiB · livre {} MiB", usage.used >> 20, ram_free >> 20), Style::new(16, theme::DIM));
            if self.selected.is_some() {
                draw_button(canvas, &mut glyphs, end_button(bounds), "Terminar", 0x8c3b46, false, 16);
            }
            match &self.message {
                Some((text, bad)) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::BAD } else { theme::GOOD }),
                None => draw_status(canvas, &mut glyphs, "Selecione uma tarefa", "↑/↓ seleciona", theme::DIM),
            }
        }
        window.show();
    }
}

fn end_button(bounds: Rect) -> Rect {
    Rect::new(bounds.w - 112, GRAPH + 18, 100, 26)
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Tarefas", 640, 500) else { return };
    let mut state =
        State { history: VecDeque::new(), before: scheduler::list().collect(), time: clock::milliseconds(), tasks: Vec::new(), selected: None, message: None };
    scheduler::sleep_ms(100);
    state.measure();
    loop {
        state.draw(&mut window);
        let left = (state.time + PERIOD_MS).saturating_sub(clock::milliseconds());
        match window.wait(Some(left)) {
            Some(Event::Close) => return,
            Some(Event::Press(x, y)) => match state.selected {
                Some(id) if end_button(window.canvas.bounds()).contains(x, y) => {
                    if scheduler::kill(id) {
                        state.message = Some(("Tarefa terminada.".to_string(), false));
                        state.selected = None;
                    } else {
                        state.message = Some(("Não pode terminar esta tarefa crítica.".to_string(), true));
                    }
                }
                _ => {
                    let row = (y >= HEADER).then(|| usize::try_from((y - HEADER + 3).div_euclid(ROW)).ok()).flatten();
                    state.selected = row.and_then(|row| state.tasks.get(row)).map(|(task, _)| task.id);
                }
            },
            Some(Event::Key(Key::Up, _)) if !state.tasks.is_empty() => {
                let index = state.selected.and_then(|id| state.tasks.iter().position(|(task, _)| task.id == id)).unwrap_or(0);
                let index = if index == 0 { state.tasks.len() - 1 } else { index - 1 };
                state.selected = state.tasks.get(index).map(|(task, _)| task.id);
            }
            Some(Event::Key(Key::Down, _)) if !state.tasks.is_empty() => {
                let index = state.selected.and_then(|id| state.tasks.iter().position(|(task, _)| task.id == id)).map_or(0, |index| (index + 1) % state.tasks.len());
                state.selected = state.tasks.get(index).map(|(task, _)| task.id);
            }
            Some(Event::Key(Key::Enter | Key::Delete, _)) => {
                if let Some(id) = state.selected {
                    if scheduler::kill(id) {
                        state.message = Some(("Tarefa terminada.".to_string(), false));
                        state.selected = None;
                    } else {
                        state.message = Some(("Não pode terminar esta tarefa crítica.".to_string(), true));
                    }
                } else {
                    state.message = Some(("Selecione uma tarefa primeiro.".to_string(), true));
                }
            }
            None => state.measure(),
            _ => {}
        }
        if state.selected.is_some_and(|id| !scheduler::is_alive(id)) {
            state.selected = None;
        }
    }
}
