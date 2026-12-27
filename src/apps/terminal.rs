//! Um terminal numa janela, com a sua própria linha de comandos.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::{Color, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;
use crate::screen::Cell;
use crate::terminal::{self, Number};
use crate::{clipboard, scheduler, shell};

const LETTER: Style = Style::new(16, 0xd8dbe8);
const WIDTH: i32 = 8;
const HEIGHT: i32 = 16;
const MARGIN: i32 = 8;
const PAPER: Color = theme::PAPER;

const COLORS: [Color; 16] = [
    0x2b2f42, 0xff6b6b, 0x4fd18b, 0xf2b84b, 0x6c9cff, 0xc792ea, 0x5fd0d8, 0xd8dbe8, 0x5a6078, 0xff8f8f, 0x7fe3ac, 0xffd580,
    0x9dbdff, 0xdfb5f7, 0x93e5ea, 0xffffff,
];

fn size(window: &Window) -> (usize, usize) {
    let bounds = window.canvas.bounds();
    (((bounds.w - 2 * MARGIN) / WIDTH).max(1) as usize, ((bounds.h - 2 * MARGIN) / HEIGHT).max(1) as usize)
}

extern "C" fn command_line(request: usize) {
    let (number, program) = *unsafe { Box::from_raw(request as *mut (Number, Option<String>)) };
    scheduler::set_terminal(number);
    if let Some(directory) = program.as_deref().and_then(|argument| argument.strip_prefix(super::TERMINAL_DIRECTORY)) {
        shell::run_directory(String::from(directory));
    }
    shell::run(program);
}

/// Se lhe derem um programa, começa por o correr.
pub extern "C" fn run(argument: usize) {
    let program = super::take_path(argument);
    // Um programa costuma abrir a janela dele: esta não precisa de ocupar tanto.
    let runs_program = program.as_deref().is_some_and(|argument| !argument.starts_with(super::TERMINAL_DIRECTORY));
    let (columns, rows) = if runs_program { (60, 12) } else { (90, 27) };
    let Some(mut window) = Window::open("Terminal", columns * WIDTH + 2 * MARGIN, rows * HEIGHT + 2 * MARGIN) else { return };
    let (columns, rows) = size(&window);
    let Some(number) = terminal::open(columns, rows, window.id()) else { return };
    let request = Box::into_raw(Box::new((number, program))) as usize;
    let Some(shell) = scheduler::spawn("linha de comandos", command_line, request) else {
        drop(unsafe { Box::from_raw(request as *mut (Number, Option<String>)) });
        terminal::close(number);
        return;
    };
    let mut view = View { number, back: 0, drawn: Vec::new() };
    let mut pasted = VecDeque::new();
    view.draw(&mut window);
    while scheduler::is_alive(shell) {
        let changed = || terminal::with_screen(number, |screen| screen.changed) == Some(true);
        // O que se cola vai entrando à medida que alguém o lê.
        while terminal::has_room(number) {
            let Some(byte) = pasted.pop_front() else { break };
            terminal::receive(number, byte);
        }
        match window.wait_unless(Some(if pasted.is_empty() { 1_000 } else { 10 }), changed) {
            Some(Event::Close) => break,
            Some(Event::Key(Key::Ctrl('v'), _)) => pasted.extend(clipboard::get().replace('\n', "\r").bytes()),
            Some(Event::Key(key, _)) => {
                view.back = 0;
                match key {
                    Key::PageUp => view.back = usize::MAX,
                    key => key.encode(&mut [0; 4]).iter().for_each(|byte| terminal::receive(number, *byte)),
                }
            }
            Some(Event::Menu(x, y)) => window.menu(x, y, &[("Colar", Event::Key(Key::Ctrl('v'), false)), ("Parar o que está a correr", Event::Key(Key::Ctrl('c'), false))]),
            Some(Event::Wheel(steps)) => view.back = view.back.saturating_add_signed(steps as isize * 3),
            Some(Event::Resized) => {
                let (columns, rows) = size(&window);
                terminal::with_screen(number, |screen| screen.resize(columns, rows));
                view.drawn.clear();
            }
            _ => {}
        }
        view.draw(&mut window);
    }
    // Só se desfaz do terminal quando já ninguém lá puder escrever.
    for task in [terminal::command(number), Some(shell)].into_iter().flatten() {
        scheduler::kill(task);
        while scheduler::is_alive(task) {
            scheduler::sleep_ms(10);
        }
    }
    terminal::close(number);
}

struct View {
    number: Number,
    /// Quantas linhas para trás se está a ver.
    back: usize,
    /// O que já está pintado, para só pintar o que mudou.
    drawn: Vec<(Vec<Cell>, Option<usize>)>,
}

impl View {
    fn draw(&mut self, window: &mut Window) {
        let Some(lines) = terminal::with_screen(self.number, |screen| {
            screen.changed = false;
            self.back = self.back.min(screen.past());
            let (column, row) = screen.cursor();
            let cursor = |line: usize| (self.back == 0 && screen.cursor_visible && line == row).then_some(column);
            (0..screen.rows).map(|line| (screen.line(line, self.back).to_vec(), cursor(line))).collect::<Vec<_>>()
        }) else {
            return;
        };
        let everything = self.drawn.len() != lines.len();
        if everything {
            window.canvas.fill(window.canvas.bounds(), PAPER);
        }
        let mut changed = Rect::default();
        {
            let mut glyphs = desktop::glyphs();
            for (row, line) in lines.iter().enumerate() {
                if !everything && self.drawn[row] == *line {
                    continue;
                }
                let area = Rect::new(0, MARGIN + row as i32 * HEIGHT, window.canvas.bounds().w, HEIGHT);
                changed = changed.join(&area);
                window.canvas.fill(area, PAPER);
                for (column, cell) in line.0.iter().enumerate() {
                    let place = Rect::new(MARGIN + column as i32 * WIDTH, area.y, WIDTH, HEIGHT);
                    let mut ink = cell.ink.map_or(LETTER.color, |ink| COLORS[usize::from(ink)]);
                    let mut paper = cell.paper.map_or(PAPER, |paper| COLORS[usize::from(paper)]);
                    if cell.inverse != (line.1 == Some(column)) {
                        (ink, paper) = (paper, ink);
                    }
                    if paper != PAPER {
                        window.canvas.fill(place, paper);
                    }
                    if cell.letter != ' ' {
                        let style = Style { color: ink, bold: cell.bold, ..LETTER };
                        window.canvas.text(&mut glyphs, place.x, place.y, cell.letter.encode_utf8(&mut [0; 4]), style);
                    }
                }
            }
        }
        self.drawn = lines;
        if everything {
            window.show();
        } else if !changed.is_empty() {
            window.show_part(changed);
        }
    }
}
