//! O que o computador está a fazer: que tarefas existem, quanto CPU gastam e
//! quanta memória está ocupada.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::draw_button;
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::scheduler::{self, Info};
use crate::{clock, memory};

const PERIOD_MS: u64 = 1_000;
const GRAPH: i32 = 96;
const ROW: i32 = 24;
const HEADER: i32 = 176;
const SAMPLES: usize = 60;

struct State {
    /// Percentagem de CPU e de memória, um valor por segundo.
    history: VecDeque<(i32, i32)>,
    /// Quanto trabalhou cada CPU no último segundo.
    cpus: Vec<i32>,
    before: Vec<Info>,
    time: u64,
    /// Tarefa, e quantos por cento do CPU gastou no último segundo.
    tasks: Vec<(Info, i32)>,
    selected: Option<scheduler::Id>,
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
        self.cpus = idle.iter().map(|(_, share)| 100 - share).collect();
        let busy = self.cpus.iter().sum::<i32>() / self.cpus.len().max(1) as i32;
        let usage = memory::usage();
        if self.history.len() == SAMPLES {
            self.history.pop_front();
        }
        self.history.push_back((busy, (usage.used * 100 / usage.capacity.max(1)) as i32));
        (self.before, self.time) = (tasks, now);
    }

    fn graph(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, name: &str, color: Color, value: impl Fn(&(i32, i32)) -> i32) {
        canvas.rounded(area, 10, theme::PAPER, 255);
        let step = (area.w - 16) / SAMPLES as i32;
        for (index, sample) in self.history.iter().rev().enumerate() {
            let height = (value(sample) * (area.h - 34) / 100).max(1);
            let x = area.right() - 8 - (index as i32 + 1) * step;
            canvas.fill(Rect::new(x, area.bottom() - 8 - height, (step - 1).max(1), height), color);
        }
        let last = self.history.back().map_or(0, &value);
        canvas.text(glyphs, area.x + 10, area.y + 6, &alloc::format!("{name} {last}%"), Style::new(16, theme::TEXT));
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            let half = (bounds.w - 36) / 2;
            self.graph(canvas, &mut glyphs, Rect::new(12, 12, half, GRAPH), "CPU", theme::GOOD, |sample| sample.0);
            self.graph(canvas, &mut glyphs, Rect::new(24 + half, 12, half, GRAPH), "Memória", theme::ACCENT, |sample| sample.1);
            // Uma barra por CPU, no canto do gráfico deles.
            for (index, busy) in self.cpus.iter().rev().enumerate() {
                let bar = Rect::new(half - 14 - index as i32 * 22, 20, 16, 14);
                let height = busy * bar.h / 100;
                canvas.fill(bar, theme::WINDOW);
                canvas.fill(Rect { y: bar.bottom() - height, h: height, ..bar }, theme::GOOD);
            }
            let usage = memory::usage();
            let summary = alloc::format!(
                "{} tarefas · {} CPUs · {} de {} MiB · ligado há {} s",
                self.tasks.len(),
                self.cpus.len(),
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
            if self.selected.is_some() {
                draw_button(canvas, &mut glyphs, end_button(bounds), "Acabar", 0x8c3b46, false, 16);
            }
        }
        window.show();
    }
}

fn end_button(bounds: Rect) -> Rect {
    Rect::new(bounds.w - 112, GRAPH + 18, 100, 26)
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Tarefas", 520, 460) else { return };
    let mut state =
        State { history: VecDeque::new(), cpus: Vec::new(), before: scheduler::list().collect(), time: clock::milliseconds(), tasks: Vec::new(), selected: None };
    scheduler::sleep_ms(100);
    state.measure();
    loop {
        state.draw(&mut window);
        let left = (state.time + PERIOD_MS).saturating_sub(clock::milliseconds());
        match window.wait(Some(left)) {
            Some(Event::Close) => return,
            Some(Event::Press(x, y)) => match state.selected {
                Some(id) if end_button(window.canvas.bounds()).contains(x, y) => {
                    scheduler::kill(id);
                    state.selected = None;
                }
                _ => {
                    let row = usize::try_from((y - HEADER + 3).div_euclid(ROW)).ok();
                    state.selected = row.and_then(|row| state.tasks.get(row)).map(|(task, _)| task.id);
                }
            },
            None => state.measure(),
            _ => {}
        }
        if state.selected.is_some_and(|id| !scheduler::is_alive(id)) {
            state.selected = None;
        }
    }
}
