//! Desenho: pincel, borracha, linhas, formas e balde. Guarda em BMP.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::field::{Answer, Field};
use super::{draw_status, draw_toolbar, take_path, toolbar_hit, STATUS, TOOLBAR};
use crate::bitmap::{self, Bitmap};
use crate::canvas::{Canvas, Color, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::fs::Error;
use crate::keys::Key;
use crate::{files, maths};

const BUTTONS: [&str; 5] = ["Limpar", "Guardar", "Guardar como", "Desfazer", "Refazer"];
const TOOLS: [&str; 6] = ["Pincel", "Borracha", "Linha", "Retângulo", "Oval", "Balde"];
const COLORS: [Color; 16] = [
    0x15171f, 0x6b7188, 0xc9cede, 0xffffff, 0xe5484d, 0xf76b15, 0xffc53d, 0x46a758, 0x12a594, 0x0090ff, 0x3e63dd, 0x8e4ec6,
    0xe93d82, 0xad7f58, 0x8fd6a0, 0x9cc8ff,
];
const SIZES: [i32; 4] = [2, 5, 11, 23];
const SIDE: i32 = 108;
const PAPER: Color = 0xffffff;
/// Cada passo guarda a imagem toda; mais do que isto gastava memória a mais.
const MAX_UNDO: usize = 12;

struct State {
    image: Canvas,
    undo: Vec<Vec<Color>>,
    redo: Vec<Vec<Color>>,
    tool: usize,
    color: usize,
    size: usize,
    /// Onde começou o risco e por onde vai.
    stroke: Option<((i32, i32), (i32, i32))>,
    path: Option<String>,
    changed: bool,
    asking: Option<Field>,
    message: Option<(String, bool)>,
    /// Já se avisou que se ia perder algo; à segunda faz-se mesmo.
    warned: bool,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    for (x, y, color) in [(15, 18, 0xe5484d), (26, 13, 0xffc53d), (35, 21, 0x46a758), (31, 33, 0x0090ff)] {
        canvas.circle(area.x + x, area.y + y, 5, color);
    }
    canvas.circle(area.x + 18, area.y + 32, 5, 0x8e4ec6);
}

/// Um traço grosso com pontas redondas.
fn draw_stroke(canvas: &mut Canvas, from: (i32, i32), to: (i32, i32), size: i32, color: Color) {
    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
    for step in 0..=steps {
        let (x, y) = (from.0 + (to.0 - from.0) * step / steps, from.1 + (to.1 - from.1) * step / steps);
        canvas.rounded(Rect::new(x - size / 2, y - size / 2, size, size), size / 2, color, 255);
    }
}

fn between(a: (i32, i32), b: (i32, i32)) -> Rect {
    Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs() + 1, (a.1 - b.1).abs() + 1)
}

fn draw_oval(canvas: &mut Canvas, area: Rect, size: i32, color: Color) {
    let (cx, cy) = (area.x as f32 + area.w as f32 / 2.0, area.y as f32 + area.h as f32 / 2.0);
    let (rx, ry) = (area.w as f32 / 2.0, area.h as f32 / 2.0);
    let steps = ((area.w + area.h) / 4).clamp(16, 400);
    let at = |step: i32| {
        let angle = core::f64::consts::TAU * f64::from(step) / f64::from(steps);
        ((cx + rx * maths::cos(angle) as f32) as i32, (cy + ry * maths::sin(angle) as f32) as i32)
    };
    (0..steps).for_each(|step| draw_stroke(canvas, at(step), at(step + 1), size, color));
}

impl State {
    fn new(path: Option<String>) -> Self {
        let mut image = Canvas::new(640, 420);
        image.fill(image.bounds(), PAPER);
        let mut state = Self {
            image,
            undo: Vec::new(),
            redo: Vec::new(),
            tool: 0,
            color: 0,
            size: 1,
            stroke: None,
            path: None,
            changed: false,
            asking: None,
            message: None,
            warned: false,
        };
        if let Some(path) = path {
            match files::with(|fs| fs.read(&path)).map(|data| bitmap::decode(&data)) {
                Ok(Some(picture)) => {
                    state.image = Canvas::from_pixels(picture.width as i32, picture.height as i32, picture.pixels);
                    state.path = Some(path);
                }
                Ok(None) => state.complain("Não consigo ler esta imagem."),
                Err(error) => state.complain(files::explain(error)),
            }
        }
        state
    }

    fn complain(&mut self, text: &str) {
        self.message = Some((text.to_string(), true));
    }

    /// Onde fica a folha dentro da janela.
    fn sheet(&self) -> (i32, i32) {
        (SIDE + 10, TOOLBAR + 10)
    }

    fn remember(&mut self) {
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(self.image.pixels().to_vec());
        self.redo.clear();
        self.changed = true;
        self.warned = false;
    }

    /// Volta uma vez atrás, ou à frente.
    fn go(&mut self, back: bool) {
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(pixels) = from.pop() else { return };
        let bounds = self.image.bounds();
        let old = core::mem::replace(&mut self.image, Canvas::from_pixels(bounds.w, bounds.h, pixels));
        let old = old.into_pixels();
        if back { self.redo.push(old) } else { self.undo.push(old) }
        self.changed = true;
    }

    fn ink(&self) -> Color {
        if self.tool == 1 { PAPER } else { COLORS[self.color] }
    }

    fn draw_shape(&self, canvas: &mut Canvas, from: (i32, i32), to: (i32, i32)) {
        let (size, color) = (SIZES[self.size], self.ink());
        let area = between(from, to);
        match self.tool {
            2 => draw_stroke(canvas, from, to, size, color),
            3 => {
                let (right, bottom) = (area.right() - 1, area.bottom() - 1);
                let corners = [(area.x, area.y), (right, area.y), (right, bottom), (area.x, bottom), (area.x, area.y)];
                corners.windows(2).for_each(|side| draw_stroke(canvas, side[0], side[1], size, color));
            }
            4 => draw_oval(canvas, area, size, color),
            _ => {}
        }
    }

    /// Pinta tudo o que está ligado a este ponto e tem a mesma cor.
    fn pour(&mut self, (x, y): (i32, i32)) {
        let bounds = self.image.bounds();
        let (old, new) = (self.image.pixels()[(y * bounds.w + x) as usize], self.ink());
        if old == new {
            return;
        }
        self.remember();
        let width = bounds.w as usize;
        let mut pixels = core::mem::replace(&mut self.image, Canvas::new(1, 1)).into_pixels();
        // Linha a linha: de cada ponto pinta para os lados e aponta onde
        // continuar em cima e em baixo.
        let mut waiting = alloc::vec![(x as usize, y as usize)];
        while let Some((x, y)) = waiting.pop() {
            let row = y * width;
            if pixels[row + x] != old {
                continue;
            }
            let start = (0..x).rev().take_while(|x| pixels[row + x] == old).last().unwrap_or(x);
            let end = (x..width).take_while(|x| pixels[row + x] == old).last().unwrap_or(x);
            pixels[row + start..=row + end].fill(new);
            for next in [y.checked_sub(1), Some(y + 1).filter(|y| *y < bounds.h as usize)].into_iter().flatten() {
                let row = next * width;
                let mut inside = false;
                for x in start..=end {
                    let same = pixels[row + x] == old;
                    if same && !inside {
                        waiting.push((x, next));
                    }
                    inside = same;
                }
            }
        }
        self.image = Canvas::from_pixels(bounds.w, bounds.h, pixels);
    }

    fn press(&mut self, x: i32, y: i32) {
        self.message = None;
        if x < SIDE {
            if let Some(tool) = (0..TOOLS.len()).find(|index| tool_area(*index).contains(x, y)) {
                self.tool = tool;
            } else if let Some(size) = (0..SIZES.len()).find(|index| size_area(*index).contains(x, y)) {
                self.size = size;
            } else if let Some(color) = (0..COLORS.len()).find(|index| color_area(*index).contains(x, y)) {
                self.color = color;
            }
            return;
        }
        let sheet = self.sheet();
        let point = (x - sheet.0, y - sheet.1);
        if !self.image.bounds().contains(point.0, point.1) {
            return;
        }
        if self.tool == 5 {
            return self.pour(point);
        }
        self.remember();
        self.stroke = Some((point, point));
        if self.tool < 2 {
            let color = self.ink();
            draw_stroke(&mut self.image, point, point, SIZES[self.size], color);
        }
    }

    fn drag(&mut self, x: i32, y: i32) {
        let sheet = self.sheet();
        let point = (x - sheet.0, y - sheet.1);
        let color = self.ink();
        if let Some((_, last)) = &mut self.stroke {
            if self.tool < 2 {
                draw_stroke(&mut self.image, *last, point, SIZES[self.size], color);
            }
            *last = point;
        }
    }

    fn release(&mut self) {
        if let Some((from, to)) = self.stroke.take() {
            let mut image = core::mem::replace(&mut self.image, Canvas::new(1, 1));
            self.draw_shape(&mut image, from, to);
            self.image = image;
        }
    }

    fn save(&mut self) {
        let Some(path) = self.path.clone() else {
            self.asking = Some(Field::new("Guardar como", "/desenho.bmp"));
            return;
        };
        let bounds = self.image.bounds();
        let picture = Bitmap { width: bounds.w as usize, height: bounds.h as usize, pixels: self.image.pixels().to_vec() };
        match files::with(|fs| fs.write(&path, &bitmap::encode(&picture))) {
            Ok(()) => {
                self.changed = false;
                self.message = Some((alloc::format!("Guardado em {path}"), false));
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    fn save_as(&mut self, name: &str) {
        let mut path = crate::fs::clean(name);
        if !path.to_lowercase().ends_with(".bmp") {
            path.push_str(".bmp");
        }
        let taken = files::with(|fs| match fs.stat(&path) {
            Ok(_) => Ok(true),
            Err(Error::NotFound) => Ok(false),
            Err(error) => Err(error),
        });
        match taken {
            Ok(true) if self.path.as_ref() != Some(&path) && !self.warned => {
                self.warned = true;
                self.complain("Já existe um ficheiro com esse nome. Pede outra vez para gravar por cima.");
            }
            Ok(_) => {
                self.path = Some(path);
                self.save();
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    fn button(&mut self, label: &str) {
        self.asking = None;
        self.message = None;
        match label {
            "Limpar" => {
                self.remember();
                self.image.fill(self.image.bounds(), PAPER);
            }
            "Guardar" => self.save(),
            "Guardar como" => self.asking = Some(Field::new("Guardar como", self.path.as_deref().unwrap_or("/desenho.bmp"))),
            "Desfazer" => self.go(true),
            _ => self.go(false),
        }
    }

    fn key(&mut self, key: Key, shift: bool) {
        if let Some(mut field) = self.asking.take() {
            match field.press(key) {
                Answer::Waiting => self.asking = Some(field),
                Answer::Done(name) => self.save_as(&name),
                Answer::GivenUp => {}
            }
            return;
        }
        match key {
            Key::Ctrl('s') if shift => self.button("Guardar como"),
            Key::Ctrl('s') => self.button("Guardar"),
            Key::Ctrl('z') => self.go(!shift),
            Key::Ctrl('y') => self.go(false),
            _ => {}
        }
    }

    fn draw(&self, window: &mut Window) {
        let name = self.path.as_deref().unwrap_or("sem nome");
        window.set_title(&alloc::format!("Desenho · {name}{}", if self.changed { " •" } else { "" }));
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::PAPER);
            let sheet = self.sheet();
            canvas.copy(&self.image, sheet.0, sheet.1);
            if let (Some((from, to)), true) = (self.stroke, self.tool >= 2) {
                // A forma ainda não está decidida: mostra-se por cima da folha.
                let moved = |(x, y): (i32, i32)| (x + sheet.0, y + sheet.1);
                canvas.set_clip(self.image.bounds().moved(sheet.0, sheet.1));
                self.draw_shape(canvas, moved(from), moved(to));
                canvas.set_clip(bounds);
            }
            canvas.fill(Rect::new(0, TOOLBAR, SIDE, bounds.h), theme::WINDOW);
            for (index, name) in TOOLS.iter().enumerate() {
                let area = tool_area(index);
                if index == self.tool {
                    canvas.rounded(area, 7, theme::ACCENT, 255);
                }
                canvas.text(&mut glyphs, area.x + 10, area.y + 5, name, Style::new(16, theme::TEXT));
            }
            for (index, size) in SIZES.iter().enumerate() {
                let area = size_area(index);
                canvas.rounded(area, 6, if index == self.size { theme::ACCENT } else { theme::BUTTON }, 255);
                let dot = (*size).min(16);
                canvas.rounded(Rect::new(area.x + (area.w - dot) / 2, area.y + (area.h - dot) / 2, dot, dot), dot / 2, 0xffffff, 255);
            }
            for (index, color) in COLORS.iter().enumerate() {
                let area = color_area(index);
                if index == self.color {
                    canvas.rounded(area.grow(2), 7, 0xffffff, 255);
                    canvas.rounded(area.grow(1), 6, theme::WINDOW, 255);
                }
                canvas.rounded(area, 5, *color, 255);
            }
            draw_toolbar(canvas, &mut glyphs, &BUTTONS);
            let size = alloc::format!("{}×{}", self.image.bounds().w, self.image.bounds().h);
            match (&self.asking, &self.message) {
                (Some(field), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, &size, if *bad { theme::WARNING } else { theme::GOOD }),
                (None, None) => draw_status(canvas, &mut glyphs, TOOLS[self.tool], &size, theme::DIM),
            }
        }
        window.show();
    }
}

fn tool_area(index: usize) -> Rect {
    Rect::new(8, TOOLBAR + 8 + index as i32 * 30, SIDE - 16, 27)
}

fn size_area(index: usize) -> Rect {
    Rect::new(8 + index as i32 * 24, TOOLBAR + 200, 21, 24)
}

fn color_area(index: usize) -> Rect {
    Rect::new(10 + (index % 4) as i32 * 23, TOOLBAR + 240 + (index / 4) as i32 * 23, 19, 19)
}

pub extern "C" fn run(argument: usize) {
    let mut state = State::new(take_path(argument));
    let size = state.image.bounds();
    let Some(mut window) = Window::open("Desenho", size.w.max(500) + SIDE + 20, size.h.max(340) + TOOLBAR + STATUS + 20) else { return };
    let mut closing = false;
    loop {
        state.draw(&mut window);
        match window.wait(None) {
            Some(Event::Close) => {
                if !state.changed || closing {
                    return;
                }
                window.stay_open();
                closing = true;
                state.complain("Há coisas por guardar. Ctrl+S guarda; fechar outra vez deita-as fora.");
                continue;
            }
            Some(Event::Key(key, shift)) => state.key(key, shift),
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                if let Some(label) = toolbar_hit(&BUTTONS, x, y) {
                    state.button(label);
                }
            }
            Some(Event::Press(x, y)) if y < window.canvas.bounds().h - STATUS => state.press(x, y),
            Some(Event::Drag(x, y)) => state.drag(x, y),
            Some(Event::Release(..)) => state.release(),
            _ => continue,
        }
        closing = false;
    }
}
