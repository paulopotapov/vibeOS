//! Música: uma grelha de dezasseis passos que se repete. Cada linha é uma nota ou uma
//! parte da bateria. Fica guardada em texto, que `play` também sabe tocar.

use alloc::string::String;
use alloc::vec::Vec;

use super::{draw_button, STATUS};
use crate::abi::{Tone, SOUND_RATE, WAVE_DRUM, WAVE_NOISE, WAVE_SAW, WAVE_SINE, WAVE_SQUARE, WAVE_TRIANGLE};
use crate::canvas::{blend, Canvas, Color, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::keys::Key;
use crate::{files, scheduler, sound};

const STEPS: usize = 16;
const ROWS: usize = 11;
const FIRST: &str = "/batida.musica";
const TOP: i32 = 52;
const LEFT: i32 = 64;
/// Quantos milissegundos se marca de avanço. O que se muda ouve-se quase logo.
const AHEAD_MS: u64 = 100;

/// Nome, tom em milésimos de hertz e cor. As três últimas são a bateria.
const NOTES: [(&str, u32, Color); ROWS] = [
    ("mi5", 659_255, 0xff8fc7),
    ("re5", 587_329, 0xdf8bff),
    ("do5", 523_251, 0xb388ff),
    ("la4", 440_000, 0x8c8cff),
    ("sol4", 391_995, 0x6c9cff),
    ("mi4", 329_627, 0x5bbcf5),
    ("re4", 293_664, 0x53d3d9),
    ("do4", 261_625, 0x4fd18b),
    ("ts", 24_000_000, 0xffe08a),
    ("tac", 9_000_000, 0xffb45c),
    ("bum", 150_000, 0xff6b6b),
];
const DRUMS: usize = 8;
const WAVES: [(&str, &str, u32); 4] =
    [("Suave", "triangle", WAVE_TRIANGLE), ("Flauta", "sine", WAVE_SINE), ("Consola", "square", WAVE_SQUARE), ("Metal", "saw", WAVE_SAW)];

struct Song {
    on: [[bool; STEPS]; ROWS],
    /// Tempos por minuto; cada um são quatro passos.
    speed: u32,
    wave: usize,
}

impl Song {
    /// Uma batida para começar.
    fn new() -> Self {
        let mut song = Self { on: [[false; STEPS]; ROWS], speed: 110, wave: 0 };
        for (row, steps) in [(10, &[0, 6, 8][..]), (9, &[4, 12]), (8, &[0, 2, 4, 6, 8, 10, 12, 14]), (7, &[0, 3]), (5, &[6]), (4, &[8, 11]), (3, &[14])] {
            steps.iter().for_each(|step| song.on[row][*step] = true);
        }
        song
    }

    fn step_frames(&self) -> u64 {
        u64::from(SOUND_RATE) * 60 / u64::from(self.speed) / 4
    }

    fn tones(&self, step: usize) -> Vec<Tone> {
        let length = 60_000 / self.speed / 4;
        let mut tones: Vec<Tone> = (0..ROWS)
            .filter(|row| self.on[*row][step])
            .map(|row| {
                let (wave, volume, duration) = match row {
                    10 => (WAVE_DRUM, 100, 260),
                    9 => (WAVE_NOISE, 70, 140),
                    8 => (WAVE_NOISE, 35, 50),
                    _ => (WAVES[self.wave].2, 60, length * 3 / 2),
                };
                Tone { wave, volume, frequency: NOTES[row].1, delay: 0, duration }
            })
            .collect();
        // Um som que não se ouve: sem nada para tocar, a placa parava e o tempo com ela.
        tones.push(Tone { wave: WAVE_SINE, volume: 0, frequency: 0, delay: 0, duration: length * 2 });
        tones
    }

    fn text(&self) -> String {
        let mut text = alloc::format!("# Uma batida da app Música. Também se ouve com play.\n@{}bpm\n", self.speed);
        for (row, steps) in self.on.iter().enumerate() {
            // A bateria não liga ao som escolhido, mas assim as linhas são todas iguais.
            text.push_str(&alloc::format!("@{} @:0.25", WAVES[self.wave].1));
            for on in steps {
                text.push_str(&alloc::format!(" {:<4}", if *on { NOTES[row].0 } else { "-" }));
            }
            text.push('\n');
        }
        text
    }

    /// Só lê o que `text` escreve. O resto é para o editor.
    fn parse(text: &str) -> Option<Self> {
        let mut song = Self { on: [[false; STEPS]; ROWS], speed: 110, wave: 0 };
        let mut lines = text.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty());
        song.speed = lines.next()?.strip_prefix('@')?.strip_suffix("bpm")?.parse().ok().filter(|speed| (40..=240).contains(speed))?;
        for (row, on) in song.on.iter_mut().enumerate() {
            let mut words = lines.next()?.split_whitespace();
            let wave = words.next()?.strip_prefix('@')?;
            song.wave = WAVES.iter().position(|(_, name, _)| *name == wave)?;
            words.next().filter(|word| *word == "@:0.25")?;
            for on in on.iter_mut() {
                let note = words.next()?;
                *on = note == NOTES[row].0;
                if !*on && note != "-" {
                    return None;
                }
            }
        }
        lines.next().is_none().then_some(song)
    }
}

struct State {
    song: Song,
    path: String,
    /// Desde quando se toca: o som do primeiro passo, e o próximo a marcar.
    playing: Option<(u64, u64)>,
    message: &'static str,
}

/// Colcheias.
pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
    for (dx, dy) in [(-8, 9), (9, 6)] {
        canvas.circle(x + dx, y + dy, 5, 0xffffff);
        canvas.fill(Rect::new(x + dx + 3, y + dy - 20, 3, 20), 0xffffff);
    }
    for step in 0..5 {
        canvas.line((x - 5, y - 11 + step), (x + 14, y - 14 + step), 0xffffff);
    }
}

fn buttons(state: &State) -> [(Rect, String); 5] {
    let place = |x, w| Rect::new(x, 10, w, 30);
    [
        (place(12, 80), String::from(if state.playing.is_some() { "Parar" } else { "Tocar" })),
        (place(100, 80), String::from("Limpar")),
        (place(188, 96), String::from(WAVES[state.song.wave].0)),
        (place(300, 30), String::from("-")),
        (place(424, 30), String::from("+")),
    ]
}

/// O quadrado de um passo, para uma janela deste tamanho.
fn cell(bounds: Rect, row: usize, step: usize) -> Rect {
    let (w, h) = ((bounds.w - LEFT - 12) / STEPS as i32, (bounds.h - TOP - STATUS - 14) / ROWS as i32);
    let gap = if row >= DRUMS { 8 } else { 0 };
    Rect::new(LEFT + step as i32 * w, TOP + row as i32 * h + gap, w, h)
}

fn cell_at(bounds: Rect, x: i32, y: i32) -> Option<(usize, usize)> {
    (0..ROWS).flat_map(|row| (0..STEPS).map(move |step| (row, step))).find(|(row, step)| cell(bounds, *row, *step).contains(x, y))
}

impl State {
    fn step_now(&self) -> Option<usize> {
        let (start, _) = self.playing?;
        Some((sound::now().checked_sub(start)? / self.song.step_frames()) as usize % STEPS)
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        let now = self.step_now();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            for (index, (area, label)) in buttons(self).iter().enumerate() {
                let color = if index == 0 { theme::ACCENT } else { theme::BUTTON };
                draw_button(canvas, &mut glyphs, *area, label, color, false, 16);
            }
            canvas.centered(&mut glyphs, Rect::new(330, 10, 94, 30), &alloc::format!("{} bpm", self.song.speed), Style::new(16, theme::TEXT));
            for (row, (name, _, color)) in NOTES.iter().enumerate() {
                let first = cell(bounds, row, 0);
                canvas.text(&mut glyphs, 14, first.y + (first.h - 16) / 2, name, Style::new(16, theme::DIM));
                for step in 0..STEPS {
                    let area = cell(bounds, row, step).grow(-2);
                    let on = self.song.on[row][step];
                    // Cada tempo começa numa casa mais clara.
                    let empty = if step % 4 == 0 { 0x363b4e } else { 0x2a2e3d };
                    let mut color = if on { *color } else { empty };
                    if now == Some(step) {
                        color = blend(color, 0xffffff, if on { 130 } else { 40 });
                    }
                    canvas.rounded(area, 5, color, 255);
                }
            }
            super::draw_status(canvas, &mut glyphs, self.message, &self.path, theme::DIM);
        }
        window.show();
    }

    fn start(&mut self) {
        if !sound::is_working() {
            self.message = "Este computador não tem som";
            return;
        }
        let start = sound::now() + u64::from(SOUND_RATE) / 20;
        self.playing = Some((start, start));
        self.schedule();
    }

    fn stop(&mut self) {
        self.playing = None;
        sound::silence(scheduler::current_id());
    }

    /// Marca os passos que estão quase a chegar.
    fn schedule(&mut self) {
        let Some((start, mut next)) = self.playing else { return };
        let frames = self.song.step_frames();
        while next < sound::now() + AHEAD_MS * u64::from(SOUND_RATE) / 1_000 {
            let step = ((next - start) / frames) as usize % STEPS;
            if sound::play(scheduler::current_id(), Some(next), &self.song.tones(step)).is_err() {
                self.playing = None;
                self.message = "O som parou";
                return;
            }
            next += frames;
        }
        self.playing = Some((start, next));
    }

    /// O ritmo mudou: continua do passo onde ia, já à velocidade nova.
    fn set_speed(&mut self, speed: u32) {
        let step = self.playing.map(|(start, next)| ((next - start) / self.song.step_frames(), next));
        self.song.speed = speed.clamp(40, 240);
        if let Some((step, next)) = step {
            let frames = self.song.step_frames();
            // Se ainda não passou tempo que chegue, conta-se a partir de uma volta antes.
            self.playing = Some((next.saturating_sub(step % STEPS as u64 * frames), next));
        }
    }

    fn save(&mut self) {
        let saved = files::with(|fs| fs.write(&self.path, self.song.text().as_bytes()));
        self.message = if saved.is_ok() { "Guardado" } else { "Não deu para guardar" };
    }
}

pub extern "C" fn run(argument: usize) {
    let path = super::take_path(argument);
    let Some(mut window) = Window::open("Música", 640, 420) else { return };
    let path = path.unwrap_or_else(|| String::from(FIRST));
    let found = files::with(|fs| fs.read(&path)).ok().map(|data| Song::parse(&String::from_utf8_lossy(&data)));
    let mut state = State { song: Song::new(), path, playing: None, message: "Espaço toca e para. Clica nos quadrados." };
    match found {
        Some(Some(song)) => state.song = song,
        // Uma música escrita à mão não cabe na grelha: não se guarda por cima dela.
        Some(None) => {
            desktop::notify(format_args!("Essa musica so se ouve com play"));
            return;
        }
        None => {}
    }
    // O que se está a pintar ao arrastar: notas, ou apagá-las.
    let mut painting = None;
    let mut changed = false;
    loop {
        state.schedule();
        state.draw(&mut window);
        let step = state.step_now();
        // Só se pinta outra vez quando a marca avançar.
        let event = loop {
            let event = window.wait(state.playing.map(|_| 15));
            state.schedule();
            if event.is_some() || state.step_now() != step || state.playing.is_none() {
                break event;
            }
        };
        let bounds = window.canvas.bounds();
        match event {
            Some(Event::Close) => {
                if changed {
                    state.save();
                }
                return state.stop();
            }
            Some(Event::Press(x, y)) => {
                if let Some((row, step)) = cell_at(bounds, x, y) {
                    let on = !state.song.on[row][step];
                    (state.song.on[row][step], painting, changed) = (on, Some(on), true);
                    if on && state.playing.is_none() {
                        let mut tones = state.song.tones(step);
                        tones.retain(|tone| tone.frequency == NOTES[row].1);
                        let _ = sound::play(scheduler::current_id(), None, &tones);
                    }
                }
                let button = buttons(&state).iter().position(|(area, _)| area.contains(x, y));
                changed |= button.is_some_and(|button| button > 0);
                match button {
                    Some(0) if state.playing.is_some() => state.stop(),
                    Some(0) => state.start(),
                    Some(1) => state.song.on = [[false; STEPS]; ROWS],
                    Some(2) => state.song.wave = (state.song.wave + 1) % WAVES.len(),
                    Some(3) => state.set_speed(state.song.speed - 5),
                    Some(4) => state.set_speed(state.song.speed + 5),
                    _ => {}
                }
            }
            Some(Event::Drag(x, y)) => {
                if let (Some(on), Some((row, step))) = (painting, cell_at(bounds, x, y)) {
                    state.song.on[row][step] = on;
                }
            }
            Some(Event::Release(..)) => painting = None,
            Some(Event::Key(Key::Char(' '), _)) if state.playing.is_some() => state.stop(),
            Some(Event::Key(Key::Char(' '), _)) => state.start(),
            Some(Event::Key(Key::Ctrl('s'), _)) => {
                state.save();
                changed = false;
            }
            _ => {}
        }
    }
}
