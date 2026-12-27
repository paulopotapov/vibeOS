//! Definições: o fundo, o som, o teclado, a hora, a rede e o que se deixou cada programa
//! fazer.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::field::{Answer, Field};
use super::{draw_button, draw_status, STATUS};
use crate::calendar::{Date, ZONES};
use crate::canvas::{Canvas, Rect, Style};
use crate::desktop::{self, theme, Event, ThemeMode, Window};
use crate::keyboard::Layout;
use crate::keys::Key;
use crate::wallpaper::{self, SCENES};
use crate::{clock, files, memory, network, permissions, scheduler, settings, sound};

const LEFT: i32 = 150;
const ROW: i32 = 26;
const LIST: i32 = 354;
const THEME_ROW_H: i32 = 40;

#[derive(Clone, Copy, PartialEq)]
enum Tab { Geral, Sistema }

enum Asking {
    Picture,
    Dns,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Scene(usize),
    Picture,
    Volume,
    Mute,
    Portuguese,
    American,
    Zone,
    Dns,
    Forget(usize),
    Dark,
    Light,
    Contrast,
}

struct State {
    tab: Tab,
    /// Os fundos em ponto pequeno.
    scenes: Vec<Canvas>,
    wallpaper: String,
    asking: Option<(Asking, Field)>,
    message: Option<(String, bool)>,
    /// O que os programas podem fazer, e a primeira linha que se vê.
    rights: Vec<String>,
    top: usize,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    for (row, knob) in [28, 16, 24].into_iter().enumerate() {
        let y = area.y + 14 + row as i32 * 10;
        canvas.rounded(Rect::new(area.x + 11, y - 1, 26, 3), 1, 0xffffff, 200);
        canvas.circle(area.x + knob, y, 4, 0xffffff);
    }
}

impl State {
    fn rows(&self, bounds: Rect) -> usize {
        ((bounds.h - STATUS - THEME_ROW_H - LIST - 6) / ROW).max(1) as usize
    }

    fn theme_y(bounds: Rect) -> i32 {
        bounds.h - STATUS - 38
    }

    /// Tudo em que se pode carregar.
    fn parts(&self, bounds: Rect) -> Vec<(Rect, Part)> {
        let mut parts: Vec<(Rect, Part)> = (0..SCENES.len()).map(|index| (Rect::new(16 + index as i32 * 90, 42, 80, 50), Part::Scene(index))).collect();
        let theme_y = Self::theme_y(bounds);
        parts.extend([
            (Rect::new(LEFT, 128, 170, 28), Part::Picture),
            (Rect::new(LEFT, 168, 220, 28), Part::Volume),
            (Rect::new(LEFT + 290, 168, 80, 28), Part::Mute),
            (Rect::new(LEFT, 208, 110, 28), Part::Portuguese),
            (Rect::new(LEFT + 120, 208, 110, 28), Part::American),
            (Rect::new(LEFT, 248, 170, 28), Part::Zone),
            (Rect::new(LEFT, 288, 170, 28), Part::Dns),
            (Rect::new(LEFT, theme_y, 100, 28), Part::Dark),
            (Rect::new(LEFT + 110, theme_y, 100, 28), Part::Light),
            (Rect::new(LEFT + 220, theme_y, 110, 28), Part::Contrast),
        ]);
        let shown = self.rights.len().saturating_sub(self.top).min(self.rows(bounds));
        parts.extend((0..shown).map(|row| (Rect::new(bounds.w - 104, LIST + row as i32 * ROW, 88, ROW - 4), Part::Forget(self.top + row))));
        parts
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            let dim = Style::new(16, theme::DIM);
            let geral = Rect::new(16, 8, 90, 26);
            let sistema = Rect::new(112, 8, 90, 26);
            draw_button(canvas, &mut glyphs, geral, "Geral", if self.tab == Tab::Geral { theme::ACCENT } else { theme::BUTTON }, false, 16);
            draw_button(canvas, &mut glyphs, sistema, "Sistema", if self.tab == Tab::Sistema { theme::ACCENT } else { theme::BUTTON }, false, 16);
            if self.tab == Tab::Sistema {
                let ram = memory::usage();
                let disk = files::with(|fs| Ok(fs.usage())).unwrap_or((0, 0));
                let active = scheduler::list().filter(|task| !task.is_idle).count();
                let network_status = network::status();
                let network_text = match network_status {
                    Some(status) if status.address.is_some() => "rede ligada".to_string(),
                    Some(_) => "rede sem endereço".to_string(),
                    None => "rede indisponível".to_string(),
                };
                let used_disk = (disk.0 >> 20).to_string();
                let total_disk = (disk.1 >> 20).to_string();
                let used_ram = (ram.used >> 20).to_string();
                let free_ram = (ram.capacity.saturating_sub(ram.used) >> 20).to_string();
                let total_ram = (ram.capacity >> 20).to_string();
                let rows = [("Disco", alloc::format!("{used_disk} MiB usados de {total_disk} MiB")), ("RAM", alloc::format!("{used_ram} MiB usados · {free_ram} MiB livres de {total_ram} MiB")), ("Tarefas", alloc::format!("{active} tarefas ativas")), ("Rede", network_text)];
                for (index, (label, value)) in rows.into_iter().enumerate() {
                    let y = 72 + index as i32 * 58;
                    canvas.text(&mut glyphs, 16, y, label, Style::new(16, theme::TEXT).bold());
                    canvas.text(&mut glyphs, 16, y + 26, &value, dim);
                }
                draw_button(canvas, &mut glyphs, Rect::new(16, 326, 120, 28), "Atualizar", theme::BUTTON, false, 16);
                match (&self.asking, &self.message) {
                    (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                    (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
                    (None, None) => draw_status(canvas, &mut glyphs, "Informação do sistema atualizada", "", theme::DIM),
                }
                window.show();
                return;
            }
            canvas.text(&mut glyphs, 218, 14, "Fundo", Style::new(16, theme::TEXT).bold());
            for (y, name) in [(174, "Som"), (214, "Teclado"), (254, "Hora"), (294, "Nomes da rede"), (Self::theme_y(bounds) + 6, "Tema")] {
                canvas.text(&mut glyphs, 16, y, name, Style::new(16, theme::TEXT).bold());
            }
            canvas.text(&mut glyphs, 16, LIST - 24, "O que cada programa pode fazer sem perguntar", Style::new(16, theme::TEXT).bold());
            let (volume, muted) = sound::volume();
            let american = desktop::layout() == Layout::American;
            let mode = desktop::theme_mode();
            for (area, part) in self.parts(bounds) {
                match part {
                    Part::Scene(index) => {
                        if SCENES[index].name == self.wallpaper {
                            canvas.rounded(area.grow(3), 6, theme::ACCENT, 255);
                        }
                        canvas.copy(&self.scenes[index], area.x, area.y);
                        canvas.text(&mut glyphs, area.x, area.bottom() + 6, SCENES[index].name, dim);
                    }
                    Part::Picture => {
                        draw_button(canvas, &mut glyphs, area, "Escolher imagem", theme::BUTTON, false, 16);
                        if self.wallpaper.starts_with('/') {
                            let room = ((bounds.w - area.right() - 24) / 8).max(0) as usize;
                            let name: String = self.wallpaper.chars().skip(self.wallpaper.chars().count().saturating_sub(room)).collect();
                            canvas.text(&mut glyphs, area.right() + 12, area.y + 6, &name, dim);
                        }
                    }
                    Part::Volume => {
                        let track = Rect::new(area.x, area.y + 11, area.w, 6);
                        canvas.rounded(track, 3, theme::BUTTON, 255);
                        let at = area.w * volume as i32 / 100;
                        canvas.rounded(Rect { w: at.max(6), ..track }, 3, if muted { theme::DIM } else { theme::ACCENT }, 255);
                        canvas.circle(area.x + at, area.y + 14, 8, theme::TEXT);
                        canvas.text(&mut glyphs, area.right() + 20, area.y + 6, &volume.to_string(), dim);
                    }
                    Part::Mute => draw_button(canvas, &mut glyphs, area, "Calar", if muted { theme::ACCENT } else { theme::BUTTON }, false, 16),
                    Part::Portuguese => draw_button(canvas, &mut glyphs, area, "Português", if american { theme::BUTTON } else { theme::ACCENT }, false, 16),
                    Part::American => draw_button(canvas, &mut glyphs, area, "Americano", if american { theme::ACCENT } else { theme::BUTTON }, false, 16),
                    Part::Zone => {
                        draw_button(canvas, &mut glyphs, area, clock::zone().name, theme::BUTTON, false, 16);
                        canvas.text(&mut glyphs, area.right() + 12, area.y + 6, &Date(clock::local()).to_string(), dim);
                    }
                    Part::Dns => {
                        let label = settings::get("dns").filter(|dns| dns != "auto").unwrap_or_else(|| "Automático".to_string());
                        draw_button(canvas, &mut glyphs, area, &label, theme::BUTTON, false, 16);
                        let address = network::status().and_then(|status| status.address).map_or("sem rede".to_string(), |address| alloc::format!("este é o {}", network::show_ip(address.ip)));
                        canvas.text(&mut glyphs, area.right() + 12, area.y + 6, &address, dim);
                    }
                    Part::Forget(index) => {
                        let room = ((area.x - 30) / 8).max(0) as usize;
                        let line: String = self.rights[index].chars().take(room).collect();
                        canvas.text(&mut glyphs, 16, area.y + 3, &line, dim);
                        draw_button(canvas, &mut glyphs, area, "Esquecer", theme::BUTTON, false, 16);
                    }
                    Part::Dark => draw_button(canvas, &mut glyphs, area, "Escuro", if mode == ThemeMode::Dark { theme::ACCENT } else { theme::BUTTON }, false, 16),
                    Part::Light => draw_button(canvas, &mut glyphs, area, "Claro", if mode == ThemeMode::Light { theme::ACCENT } else { theme::BUTTON }, false, 16),
                    Part::Contrast => draw_button(canvas, &mut glyphs, area, "Contraste", if mode == ThemeMode::HighContrast { theme::ACCENT } else { theme::BUTTON }, false, 16),
                }
            }
            if self.rights.is_empty() {
                canvas.text(&mut glyphs, 16, LIST + 3, "Ainda não deixaste nenhum fazer nada de especial.", dim);
            }
            match (&self.asking, &self.message) {
                (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
                (None, None) => draw_status(canvas, &mut glyphs, "Fica tudo guardado em /definicoes.txt", "", theme::DIM),
            }
        }
        window.show();
    }

    fn save(&mut self, name: &str, value: &str) {
        if let Err(error) = settings::set(name, value) {
            self.message = Some((files::explain(error).to_string(), true));
        }
    }

    fn use_wallpaper(&mut self, name: &str) {
        match desktop::set_wallpaper(name) {
            Ok(()) => self.wallpaper = name.to_string(),
            Err(reason) => self.message = Some((alloc::format!("Não consigo usar essa imagem: {reason}."), true)),
        }
    }

    fn press(&mut self, part: Part, area: Rect, x: i32) {
        match part {
            Part::Scene(index) => self.use_wallpaper(SCENES[index].name),
            Part::Picture => self.asking = Some((Asking::Picture, Field::new("Imagem", if self.wallpaper.starts_with('/') { &self.wallpaper } else { "/" }))),
            Part::Volume => sound::set_volume(((x - area.x) * 100 / area.w).clamp(0, 100) as u32, false),
            Part::Mute => {
                let (volume, muted) = sound::volume();
                sound::set_volume(volume, !muted);
            }
            Part::Portuguese | Part::American => {
                let (layout, name) = if part == Part::American { (Layout::American, "us") } else { (Layout::Portuguese, "pt") };
                desktop::set_layout(layout);
                self.save("teclado", name);
            }
            Part::Zone => {
                let next = (ZONES.iter().position(|zone| zone.name == clock::zone().name).unwrap_or(0) + 1) % ZONES.len();
                clock::set_zone(next);
                self.save("hora", ZONES[next].name);
            }
            Part::Dns => self.asking = Some((Asking::Dns, Field::new("Servidor, ou auto", &settings::get("dns").unwrap_or_else(|| "auto".to_string())))),
            Part::Forget(index) => {
                if let Err(error) = permissions::forget_line(&self.rights[index]) {
                    self.message = Some((files::explain(error).to_string(), true));
                }
            }
            Part::Dark | Part::Light | Part::Contrast => {
                let name = match part {
                    Part::Light => "claro",
                    Part::Contrast => "contraste",
                    _ => "escuro",
                };
                desktop::set_theme(name);
                self.save("tema", name);
            }
        }
    }

    fn answered(&mut self, asking: Asking, text: &str) {
        match asking {
            Asking::Picture => self.use_wallpaper(&crate::fs::clean(text)),
            Asking::Dns if network::set_dns(text) => self.save("dns", text),
            Asking::Dns => self.message = Some(("Escreve um endereço, como 1.1.1.1, ou auto.".to_string(), true)),
        }
    }

    fn key(&mut self, key: Key) {
        let Some((asking, mut field)) = self.asking.take() else { return };
        match field.press(key) {
            Answer::Waiting => self.asking = Some((asking, field)),
            Answer::Done(text) => self.answered(asking, &text),
            Answer::GivenUp => {}
        }
    }
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Definições", 564, 560) else { return };
    let small = |scene: &wallpaper::Scene| {
        let mut canvas = Canvas::new(80, 50);
        scene.paint(&mut canvas, Rect::new(0, 0, 80, 50));
        canvas
    };
    let mut state = State { tab: Tab::Geral, scenes: SCENES.iter().map(small).collect(), wallpaper: wallpaper::chosen(), asking: None, message: None, rights: Vec::new(), top: 0 };
    let mut sliding = None;
    loop {
        // Podem mudar enquanto isto está aberto.
        state.rights = permissions::saved().lines().map(String::from).collect();
        let bounds = window.canvas.bounds();
        state.top = state.top.min(state.rights.len().saturating_sub(state.rows(bounds)));
        state.draw(&mut window);
        match window.wait(Some(1_000)) {
            Some(Event::Close) => return,
            Some(Event::Key(key, _)) => state.key(key),
            Some(Event::Press(x, y)) if y < bounds.h - STATUS => {
                if Rect::new(16, 8, 90, 26).contains(x, y) { state.tab = Tab::Geral; continue; }
                if Rect::new(112, 8, 90, 26).contains(x, y) { state.tab = Tab::Sistema; continue; }
                if state.tab == Tab::Sistema {
                    if Rect::new(16, 326, 120, 28).contains(x, y) {
                        state.message = Some(("Informação do sistema atualizada.".to_string(), false));
                    }
                    continue;
                }
                (state.message, state.asking) = (None, None);
                if let Some((area, part)) = state.parts(bounds).into_iter().find(|(area, _)| area.contains(x, y)) {
                    state.press(part, area, x);
                    sliding = (part == Part::Volume).then_some(area);
                }
            }
            Some(Event::Drag(x, _)) => {
                if let Some(area) = sliding {
                    state.press(Part::Volume, area, x);
                }
            }
            Some(Event::Release(..)) if sliding.take().is_some() => sound::chirp(crate::abi::WAVE_SINE, &[(660, 0, 80)]),
            Some(Event::Wheel(steps)) => state.top = state.top.saturating_add_signed(steps as isize * -2),
            _ => {}
        }
    }
}
