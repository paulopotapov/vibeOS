//! A cobra: come maçãs, cresce e não pode bater em nada.

use alloc::collections::VecDeque;

use crate::abi::WAVE_SQUARE;
use crate::canvas::{Canvas, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;
use crate::{clock, settings, sound};

const COLUMNS: i32 = 24;
const ROWS: i32 = 18;
const CELL: i32 = 22;
const HEADER: i32 = 40;
const RECORD: &str = "cobra.recorde";

type Place = (i32, i32);

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// À espera da primeira seta.
    Ready,
    Playing,
    Paused,
    Over,
}

struct Game {
    /// Da cabeça para a cauda.
    snake: VecDeque<Place>,
    direction: Place,
    /// Curvas pedidas e ainda por fazer: duas setas depressa não se perdem.
    turns: VecDeque<Place>,
    apple: Place,
    state: State,
    record: usize,
    random: u64,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let mut block = |x: i32, y: i32, color| canvas.rounded(Rect::new(area.x + 10 + x * 7, area.y + 10 + y * 7, 7, 7), 2, color, 255);
    for (x, y) in [(0, 3), (0, 2), (0, 1), (1, 1), (2, 1), (2, 2), (2, 3), (3, 3)] {
        block(x, y, 0xffffff);
    }
    block(3, 0, 0xff6b6b);
}

impl Game {
    fn new(record: usize) -> Self {
        let middle = (COLUMNS / 2, ROWS / 2);
        let mut game = Self {
            snake: (0..4).map(|index| (middle.0 - index, middle.1)).collect(),
            direction: (1, 0),
            turns: VecDeque::new(),
            apple: (0, 0),
            state: State::Ready,
            record,
            random: clock::counter() | 1,
        };
        game.place_apple();
        game
    }

    fn score(&self) -> usize {
        self.snake.len() - 4
    }

    fn place_apple(&mut self) {
        let free = (COLUMNS * ROWS) as usize - self.snake.len();
        if free == 0 {
            self.state = State::Over;
            return;
        }
        // Xorshift: chega bem para uma maçã.
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        let mut places = (0..ROWS).flat_map(|y| (0..COLUMNS).map(move |x| (x, y))).filter(|place| !self.snake.contains(place));
        self.apple = places.nth((self.random % free as u64) as usize).unwrap_or((0, 0));
    }

    /// Quanto dura um passo: cada vez menos.
    fn pace(&self) -> u64 {
        140 - (self.score() as u64 * 2).min(80)
    }

    fn turn(&mut self, direction: Place) {
        let last = self.turns.back().copied().unwrap_or(self.direction);
        // Não dá para virar para trás.
        if self.turns.len() < 3 && direction != last && direction != (-last.0, -last.1) {
            self.turns.push_back(direction);
        }
        if matches!(self.state, State::Ready | State::Paused) {
            self.state = State::Playing;
        }
    }

    fn step(&mut self) {
        self.direction = self.turns.pop_front().unwrap_or(self.direction);
        let head = (self.snake[0].0 + self.direction.0, self.snake[0].1 + self.direction.1);
        let inside = (0..COLUMNS).contains(&head.0) && (0..ROWS).contains(&head.1);
        let eats = head == self.apple;
        // A cauda sai do sítio ao mesmo tempo que a cabeça entra.
        let body = self.snake.len() - usize::from(!eats);
        if !inside || self.snake.iter().take(body).any(|place| *place == head) {
            self.state = State::Over;
            sound::chirp(WAVE_SQUARE, &[(330, 0, 130), (247, 130, 130), (165, 260, 350)]);
            return;
        }
        self.snake.push_front(head);
        if eats {
            sound::chirp(WAVE_SQUARE, &[(660, 0, 60), (990, 60, 90)]);
            self.place_apple();
        } else {
            self.snake.pop_back();
        }
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        let board = Rect::new((bounds.w - COLUMNS * CELL) / 2, HEADER + (bounds.h - HEADER - ROWS * CELL).max(0) / 2, COLUMNS * CELL, ROWS * CELL);
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            let text = Style::new(20, theme::TEXT);
            canvas.text(&mut glyphs, 14, 10, &alloc::format!("{} maçãs", self.score()), text.bold());
            let record = alloc::format!("recorde {}", self.record);
            canvas.text(&mut glyphs, bounds.w - text.width(&record) - 14, 10, &record, Style { color: theme::DIM, ..text });
            canvas.paint(board, |x, y| if ((x - board.x) / CELL + (y - board.y) / CELL) % 2 == 0 { 0x1a2a22 } else { 0x1d2f26 });
            let cell = |(x, y): Place| Rect::new(board.x + x * CELL, board.y + y * CELL, CELL, CELL);
            let apple = cell(self.apple);
            canvas.circle(apple.x + CELL / 2, apple.y + CELL / 2 + 1, 8, 0xff5d5d);
            canvas.rounded(Rect::new(apple.x + CELL / 2, apple.y + 2, 3, 5), 1, 0x8fd66a, 255);
            for (index, place) in self.snake.iter().enumerate().rev() {
                let fade = (index * 110 / self.snake.len()) as u32;
                let color = crate::canvas::blend(0x5be58f, 0x1f7a4c, fade);
                canvas.rounded(cell(*place).grow(-1), 6, color, 255);
                // Tapa o espaço entre este pedaço e o da frente.
                if let Some((x, y)) = index.checked_sub(1).map(|front| self.snake[front]) {
                    let (a, b) = (cell(*place).grow(-1), cell((x, y)).grow(-1));
                    let joint = if a.y == b.y { Rect::new(a.x.min(b.x) + CELL / 2, a.y, CELL, a.h) } else { Rect::new(a.x, a.y.min(b.y) + CELL / 2, a.w, CELL) };
                    canvas.fill(joint.meet(&a.join(&b)), color);
                }
            }
            // Os olhos olham para onde ela vai.
            let head = cell(self.snake[0]);
            let (dx, dy) = self.direction;
            for side in [-1, 1] {
                let (x, y) = (head.x + CELL / 2 + dx * 4 - dy * side * 4, head.y + CELL / 2 + dy * 4 + dx * side * 4);
                canvas.circle(x, y, 2, 0x10121c);
            }
            let message = match self.state {
                State::Playing => "",
                State::Ready => "Usa as setas para começar",
                State::Paused => "Em pausa",
                State::Over => "Bateste! Enter para outra",
            };
            if !message.is_empty() {
                let width = text.width(message) + 48;
                let banner = Rect::new(board.x + (board.w - width) / 2, board.y + board.h / 3, width, 52);
                canvas.rounded(banner, 14, 0x10121c, 215);
                canvas.centered(&mut glyphs, banner, message, text);
            }
        }
        window.show();
    }
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Cobra", COLUMNS * CELL + 24, ROWS * CELL + HEADER + 12) else { return };
    let record = settings::get(RECORD).and_then(|text| text.parse().ok()).unwrap_or(0);
    let mut game = Game::new(record);
    let mut next = 0;
    loop {
        game.draw(&mut window);
        // Enquanto se joga, cada passo tem hora marcada: as teclas não o atrasam.
        let timeout = (game.state == State::Playing).then(|| next - clock::milliseconds().min(next));
        let event = if timeout == Some(0) { None } else { window.wait(timeout) };
        let was_playing = game.state == State::Playing;
        match event {
            Some(Event::Close) => return,
            Some(Event::Key(key, _)) => match key {
                Key::Up | Key::Char('w') => game.turn((0, -1)),
                Key::Down | Key::Char('s') => game.turn((0, 1)),
                Key::Left | Key::Char('a') => game.turn((-1, 0)),
                Key::Right | Key::Char('d') => game.turn((1, 0)),
                Key::Char(' ' | 'p') if was_playing => game.state = State::Paused,
                Key::Char(' ' | 'p') if game.state == State::Paused => game.state = State::Playing,
                Key::Enter if game.state == State::Over => game = Game::new(game.record),
                _ => {}
            },
            None if was_playing => {
                game.step();
                next = clock::milliseconds() + game.pace();
                if game.state == State::Over && game.score() > game.record {
                    game.record = game.score();
                    // Sem disco, o recorde dura até fechar a janela.
                    let _ = settings::set(RECORD, &alloc::format!("{}", game.record));
                }
            }
            _ => {}
        }
        if !was_playing && game.state == State::Playing {
            next = clock::milliseconds() + game.pace();
        }
    }
}
