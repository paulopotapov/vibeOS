//! A app Projetos: importa repositórios remotos por HTTPS para `/projetos`,
//! mostra alterações locais, diferenças unificadas, revisões guardadas e
//! exporta patches (opcionalmente para a pasta partilhada do computador).

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::field::{Answer, Field};
use super::{draw_status, draw_toolbar, open_file, open_folder, take_path, toolbar_hit, STATUS, TOOLBAR};
use crate::calendar::Date;
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::diff::{Change, ChangeKind};
use crate::fs::{Entry, Kind};
use crate::keys::Key;
use crate::project::{self, Progress, ProjectInfo, RevisionInfo};
use crate::{clock, files, share};

const BUTTONS: [&str; 8] = ["Projetos", "Importar", "Correr", "Ficheiros", "Diff", "Guardar rev", "Histórico", "Exportar"];
const ROW: i32 = 28;
const DIFF_ROW: i32 = 19;
const HEADER: i32 = 50;
const SUB_HEADER: i32 = 34;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Projects,
    Changes,
    Diff,
    History,
}

enum Asking {
    ImportUrl,
    CommitMessage,
}

enum ChangeRow {
    Header(&'static str, usize),
    Note(&'static str),
    Change(usize),
    Entry(usize),
}

struct State {
    view: View,
    projects: Vec<ProjectInfo>,
    active_path: Option<String>,
    active: Option<ProjectInfo>,
    changes: Vec<Change>,
    entries: Vec<Entry>,
    diff_lines: Vec<String>,
    revisions: Vec<RevisionInfo>,
    selected: Option<usize>,
    top: usize,
    left: usize,
    asking: Option<(Asking, Field)>,
    message: Option<(String, bool)>,
    generation: u32,
}

/// Ícone de ramo de projeto para a doca, sobre o gradiente desenhado por `App::draw_icon`.
pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let sx = |n: i32| area.x + area.w * n / 48;
    let sy = |n: i32| area.y + area.h * n / 48;
    let stroke = (area.w * 4 / 48).max(2);
    let half = stroke / 2;
    let radius = (area.w * 5 / 48).max(3);

    let x0 = sx(16);
    let x1 = sx(32);
    let y_top = sy(14);
    let y_bot = sy(34);
    let y_branch = sy(18);
    let y_join = sy(28);

    // Tronco principal e ramo lateral com canto arredondado.
    canvas.rounded(Rect::new(x0 - half, y_top, stroke, y_bot - y_top), half, 0xffffff, 220);
    canvas.rounded(Rect::new(x0 - half, y_join - half, x1 - x0 + stroke, stroke), half, 0xffffff, 220);
    canvas.rounded(Rect::new(x1 - half, y_branch, stroke, y_join - y_branch + half), half, 0xffffff, 220);

    // Nós do histórico.
    canvas.circle(x0, y_top, radius, 0xffffff);
    canvas.circle(x0, y_bot, radius, 0xffffff);
    canvas.circle(x1, y_branch, radius, 0xffffff);
}

fn format_size(bytes: u64) -> String {
    match bytes {
        0..=1023 => alloc::format!("{bytes} B"),
        1024..=1_048_575 => alloc::format!("{} KiB", bytes.div_ceil(1024)),
        _ => alloc::format!("{} MiB", bytes.div_ceil(1 << 20)),
    }
}

fn format_date(timestamp: u64) -> String {
    if timestamp == 0 {
        String::new()
    } else {
        Date(timestamp).to_string()
    }
}

fn truncate(text: &str, room: usize) -> String {
    text.chars().take(room).collect()
}

fn draw_kind(canvas: &mut Canvas, kind: Kind, x: i32, y: i32) {
    match kind {
        Kind::Directory => {
            canvas.rounded(Rect::new(x, y + 1, 9, 6), 2, 0x4f86d9, 255);
            canvas.rounded(Rect::new(x, y + 3, 18, 12), 3, 0x6fb1ff, 255);
        }
        Kind::File => {
            canvas.rounded(Rect::new(x + 2, y, 13, 16), 2, 0xc9cede, 255);
            for row in 0..3 {
                canvas.fill(Rect::new(x + 5, y + 4 + row * 3, 7, 1), 0x6b7188);
            }
        }
    }
}

fn draw_scroll(canvas: &mut Canvas, area: Rect, top: usize, rows: usize, total: usize) {
    if total <= rows || area.h <= 8 {
        return;
    }
    let track = area.h - 8;
    let height = (track * rows as i32 / total as i32).max(24).min(track);
    let y = (track - height) * top.min(total - rows) as i32 / (total - rows) as i32;
    canvas.rounded(Rect::new(area.right() - 8, area.y + 4 + y, 4, height), 2, 0x555b72, 255);
}

fn list_area(bounds: Rect, view: View) -> Rect {
    let header = match view {
        View::Projects => 0,
        View::Changes => HEADER,
        View::Diff | View::History => SUB_HEADER,
    };
    let y = TOOLBAR + header;
    Rect::new(0, y, bounds.w, (bounds.h - y - STATUS).max(0))
}

fn row_height(view: View) -> i32 {
    if view == View::Diff { DIFF_ROW } else { ROW }
}

fn visible_rows(bounds: Rect, view: View) -> usize {
    let area = list_area(bounds, view);
    let top_pad = if view == View::Diff { 4 } else { 8 };
    ((area.h - top_pad) / row_height(view)).max(1) as usize
}

fn clean_diff_line(line: &str) -> String {
    let line = line.trim_end_matches('\r');
    let mut out = String::with_capacity(line.len());
    for ch in line.chars() {
        if ch == '\t' {
            out.push_str("    ");
        } else {
            out.push(ch);
        }
    }
    out
}

fn progress_text(progress: &Progress) -> String {
    match progress {
        Progress::Connecting => "A ligar...".to_string(),
        Progress::Downloading { bytes, total: Some(total) } if *total > 0 => {
            alloc::format!("A transferir: {} KiB / {} KiB (Esc cancela)", bytes / 1024, total.div_ceil(1024))
        }
        Progress::Downloading { bytes, .. } => {
            alloc::format!("A transferir: {} KiB (Esc cancela)", bytes / 1024)
        }
        Progress::Unpacking { done, total } => alloc::format!("A extrair: {done}/{total}..."),
        Progress::SavingBaseline => "A guardar base...".to_string(),
    }
}

fn draw_import_progress(window: &mut Window, url: &str, text: &str) {
    let bounds = window.canvas.bounds();
    {
        let mut glyphs = desktop::glyphs();
        let canvas = &mut window.canvas;
        canvas.fill(bounds, theme::WINDOW);
        let body = Rect::new(0, TOOLBAR, bounds.w, (bounds.h - TOOLBAR - STATUS).max(0));
        let card_w = (bounds.w - 80).clamp(240, 560);
        let card_h = 112;
        let card = Rect::new((bounds.w - card_w) / 2, body.y + (body.h - card_h) / 2, card_w, card_h);
        canvas.rounded(card, 12, theme::PANEL, 255);
        let room = ((card.w - 40) / 8).max(8) as usize;
        let title_style = Style::new(16, theme::TEXT).bold();
        let dim = Style::new(16, theme::DIM);
        let accent = Style::new(16, theme::ACCENT);
        canvas.text(&mut glyphs, card.x + 20, card.y + 18, "A importar projeto...", title_style);
        canvas.text(&mut glyphs, card.x + 20, card.y + 46, &truncate(url, room), dim);
        canvas.text(&mut glyphs, card.x + 20, card.y + 74, &truncate(text, room), accent);
        draw_toolbar(canvas, &mut glyphs, &BUTTONS);
        draw_status(canvas, &mut glyphs, text, "Esc cancela", theme::TEXT);
    }
    window.show();
}

/// Corre `project::import`, atualizando o progresso e ouvindo Esc/Fechar sem bloquear.
fn run_import(window: &mut Window, url: &str) -> (Result<ProjectInfo, String>, bool) {
    let cancelled = Cell::new(false);
    let closed = Cell::new(false);
    let resized = Cell::new(false);
    let last_draw = Cell::new(0u64);
    let last_text = RefCell::new(String::new());
    let win = RefCell::new(window);

    let poll = |win: &RefCell<&mut Window>| {
        if let Ok(mut w) = win.try_borrow_mut() {
            while let Some(event) = w.wait(Some(0)) {
                match event {
                    Event::Close => {
                        cancelled.set(true);
                        closed.set(true);
                        break;
                    }
                    Event::Key(Key::Escape, _) => {
                        cancelled.set(true);
                    }
                    Event::Resized => {
                        resized.set(true);
                    }
                    _ => {}
                }
            }
        }
    };

    if let Ok(mut w) = win.try_borrow_mut() {
        draw_import_progress(&mut **w, url, "A ligar...");
    }
    last_draw.set(clock::milliseconds());
    *last_text.borrow_mut() = "A ligar...".to_string();

    let mut on_progress = |progress: Progress| {
        poll(&win);
        if closed.get() {
            return;
        }
        let text = progress_text(&progress);
        let now = clock::milliseconds();
        let phase_changed = matches!(progress, Progress::Connecting | Progress::SavingBaseline)
            || matches!(progress, Progress::Unpacking { done, total } if done == 0 || done == total);
        let text_changed = *last_text.borrow() != text;
        if phase_changed || resized.replace(false) || (text_changed && now.saturating_sub(last_draw.get()) >= 100) {
            if let Ok(mut w) = win.try_borrow_mut() {
                draw_import_progress(&mut **w, url, &text);
            }
            last_draw.set(now);
            *last_text.borrow_mut() = text;
        }
    };

    let is_cancelled = || {
        poll(&win);
        if !closed.get() && resized.replace(false) {
            let text = last_text.borrow().clone();
            if let Ok(mut w) = win.try_borrow_mut() {
                draw_import_progress(&mut **w, url, &text);
            }
        }
        cancelled.get()
    };

    let result = project::import(url, None, &mut on_progress, &is_cancelled);
    (result, closed.get())
}

impl State {
    fn new() -> Self {
        Self {
            view: View::Projects,
            projects: Vec::new(),
            active_path: None,
            active: None,
            changes: Vec::new(),
            entries: Vec::new(),
            diff_lines: Vec::new(),
            revisions: Vec::new(),
            selected: None,
            top: 0,
            left: 0,
            asking: None,
            message: None,
            generation: 0,
        }
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    fn warn(&mut self, text: &str) {
        self.message = Some((text.to_string(), true));
    }

    fn change_rows(&self) -> Vec<ChangeRow> {
        let mut rows = Vec::new();
        rows.push(ChangeRow::Header("Alterações locais", self.changes.len()));
        if self.changes.is_empty() {
            rows.push(ChangeRow::Note("Sem alterações locais desde a última revisão."));
        } else {
            for index in 0..self.changes.len() {
                rows.push(ChangeRow::Change(index));
            }
        }
        rows.push(ChangeRow::Header("Ficheiros no projeto", self.entries.len()));
        if self.entries.is_empty() {
            rows.push(ChangeRow::Note("Pasta vazia."));
        } else {
            for index in 0..self.entries.len() {
                rows.push(ChangeRow::Entry(index));
            }
        }
        rows
    }

    fn count(&self) -> usize {
        match self.view {
            View::Projects => self.projects.len(),
            View::Changes => self.change_rows().len(),
            View::Diff => self.diff_lines.len(),
            View::History => self.revisions.len(),
        }
    }

    fn reload_projects(&mut self) {
        self.generation = files::generation();
        match project::list_projects() {
            Ok(list) => self.projects = list,
            Err(err) => {
                self.projects.clear();
                self.warn(&err);
            }
        }
    }

    fn reload_active(&mut self) {
        let Some(path) = self.active_path.clone() else {
            self.active = None;
            self.changes.clear();
            self.entries.clear();
            self.diff_lines.clear();
            self.revisions.clear();
            return;
        };
        if !project::is_project(&path) {
            self.active_path = None;
            self.active = None;
            self.changes.clear();
            self.entries.clear();
            self.diff_lines.clear();
            self.revisions.clear();
            self.view = View::Projects;
            self.warn("O projeto deixou de existir no disco.");
            return;
        }
        match project::status(&path) {
            Ok(report) => {
                self.active = Some(report.project);
                self.changes = report.changes;
            }
            Err(err) => self.warn(&err),
        }
        match files::with(|fs| fs.list(&path)) {
            Ok(entries) => self.entries = entries,
            Err(err) => {
                self.entries.clear();
                self.warn(files::explain(err));
            }
        }
        if self.view == View::Diff {
            self.load_diff(&path);
        }
        if self.view == View::History {
            self.load_history(&path);
        }
        let count = self.count();
        self.selected = self.selected.filter(|index| *index < count);
    }

    fn load_diff(&mut self, path: &str) {
        match project::diff(path, None) {
            Ok(text) => {
                self.diff_lines = text.lines().map(clean_diff_line).collect();
            }
            Err(err) => {
                self.diff_lines.clear();
                self.warn(&err);
            }
        }
    }

    fn load_history(&mut self, path: &str) {
        match project::history(path) {
            Ok(revs) => self.revisions = revs,
            Err(err) => {
                self.revisions.clear();
                self.warn(&err);
            }
        }
    }

    fn refresh(&mut self) {
        self.reload_projects();
        self.reload_active();
    }

    fn open_project(&mut self, path: String) {
        self.active_path = Some(path);
        self.view = View::Changes;
        self.selected = None;
        self.top = 0;
        self.left = 0;
        self.message = None;
        self.generation = files::generation();
        self.reload_active();
    }

    fn open_diff(&mut self) {
        let Some(path) = self.active_path.clone() else {
            return self.warn("Abre primeiro um projeto.");
        };
        self.view = View::Diff;
        self.selected = None;
        self.top = 0;
        self.left = 0;
        self.message = None;
        self.load_diff(&path);
    }

    fn open_history(&mut self) {
        let Some(path) = self.active_path.clone() else {
            return self.warn("Abre primeiro um projeto.");
        };
        self.view = View::History;
        self.selected = None;
        self.top = 0;
        self.left = 0;
        self.message = None;
        self.load_history(&path);
    }

    fn join_project_path(&self, rel: &str) -> Option<String> {
        let base = self.active_path.as_deref()?.trim_end_matches('/');
        let rel = rel.trim_start_matches('/');
        Some(alloc::format!("{base}/{rel}"))
    }

    fn activate_change_row(&mut self, index: usize) {
        let rows = self.change_rows();
        match rows.get(index) {
            Some(ChangeRow::Change(change_index)) => {
                let Some(change) = self.changes.get(*change_index) else { return };
                if matches!(change.kind, ChangeKind::Deleted) {
                    self.warn("Ficheiro apagado — usa Diff ou Histórico para ver.");
                    return;
                }
                if let Some(full) = self.join_project_path(&change.path) {
                    open_file(&full);
                }
            }
            Some(ChangeRow::Entry(entry_index)) => {
                let Some(entry) = self.entries.get(*entry_index) else { return };
                let Some(full) = self.join_project_path(&entry.name) else { return };
                match entry.node.kind {
                    Kind::Directory => open_folder(&full),
                    Kind::File => open_file(&full),
                }
            }
            _ => {}
        }
    }

    fn restore_revision(&mut self, index: usize) {
        let Some(path) = self.active_path.clone() else { return };
        let Some(rev_id) = self.revisions.get(index).map(|rev| rev.id) else { return };
        match project::restore(&path, rev_id) {
            Ok(result) => {
                self.generation = files::generation();
                self.reload_projects();
                self.reload_active();
                match result.backup_rev {
                    Some(backup) => self.say(&alloc::format!("Voltou para r{} (backup: r{}).", result.restored, backup)),
                    None => self.say(&alloc::format!("Voltou para r{}.", result.restored)),
                }
            }
            Err(err) => self.warn(&err),
        }
    }

    fn activate_row(&mut self, index: usize) {
        match self.view {
            View::Projects => {
                if let Some(path) = self.projects.get(index).map(|p| p.path.clone()) {
                    self.open_project(path);
                }
            }
            View::Changes => self.activate_change_row(index),
            View::History => self.restore_revision(index),
            View::Diff => {}
        }
    }

    fn export_patch(&mut self) {
        let Some(path) = self.active_path.clone() else {
            return self.warn("Abre primeiro um projeto.");
        };
        let to_share = share::is_open();
        match project::export_patch(&path, None, to_share) {
            Ok(result) => {
                self.generation = files::generation();
                if let Some(share_path) = result.share_path {
                    let shown = if share_path.starts_with("partilha/") {
                        share_path
                    } else {
                        alloc::format!("partilha/{share_path}")
                    };
                    self.say(&alloc::format!("Patch: {} ({shown})", result.local_path));
                } else {
                    self.say(&alloc::format!("Patch guardado: {} ({} B)", result.local_path, result.bytes));
                }
            }
            Err(err) => self.warn(&err),
        }
    }

    fn commit(&mut self, message: &str) {
        let Some(path) = self.active_path.clone() else {
            return self.warn("Abre primeiro um projeto.");
        };
        let trimmed = message.trim();
        let label = if trimmed.is_empty() { "revisão local" } else { trimmed };
        match project::commit(&path, label) {
            Ok(rev) => {
                self.generation = files::generation();
                self.reload_projects();
                self.reload_active();
                self.say(&alloc::format!("Guardada r{} — {}", rev.id, rev.message));
            }
            Err(err) => self.warn(&err),
        }
    }

    fn button(&mut self, label: &str) {
        self.asking = None;
        self.message = None;
        match label {
            "Projetos" => {
                self.view = View::Projects;
                self.selected = None;
                self.top = 0;
                self.left = 0;
                self.reload_projects();
            }
            "Importar" => {
                self.asking = Some((Asking::ImportUrl, Field::new("URL HTTPS", "")));
            }
            "Ficheiros" => {
                if let Some(path) = self.active_path.clone() {
                    open_folder(&path);
                } else if files::with(|fs| fs.stat(project::ROOT).map(|_| ())).is_ok() {
                    open_folder(project::ROOT);
                } else {
                    self.warn("Abre primeiro um projeto.");
                }
            }
            "Correr" => {
                if let Some(path) = self.active_path.as_deref() {
                    match project::preview_entry(path) {
                        Ok(entry) => super::preview_html(&entry),
                        Err(reason) => self.warn(&reason),
                    }
                } else {
                    self.warn("Abre primeiro um projeto.");
                }
            }
            "Diff" => self.open_diff(),
            "Guardar rev" => {
                if self.active_path.is_some() {
                    self.asking = Some((Asking::CommitMessage, Field::new("Mensagem", "")));
                } else {
                    self.warn("Abre primeiro um projeto.");
                }
            }
            "Histórico" => self.open_history(),
            "Exportar" => self.export_patch(),
            _ => {}
        }
    }

    fn key(&mut self, window: &mut Window, key: Key, page: usize) -> bool {
        if let Some((asking, mut field)) = self.asking.take() {
            match field.press(key) {
                Answer::Waiting => self.asking = Some((asking, field)),
                Answer::GivenUp => {}
                Answer::Done(text) => match asking {
                    Asking::ImportUrl => {
                        let url = text.trim();
                        if url.is_empty() {
                            self.warn("Indica um URL HTTPS para importar.");
                        } else {
                            let (result, closed) = run_import(window, url);
                            if closed {
                                return true;
                            }
                            self.generation = files::generation();
                            self.reload_projects();
                            match result {
                                Ok(info) => {
                                    let (path, name) = (info.path, info.name);
                                    self.open_project(path);
                                    self.say(&alloc::format!("Projeto {name} importado."));
                                }
                                Err(err) => self.warn(&err),
                            }
                        }
                    }
                    Asking::CommitMessage => self.commit(&text),
                },
            }
            return false;
        }

        let count = self.count();
        let step = |selected: Option<usize>, by: isize| match selected {
            _ if count == 0 => None,
            None => Some(if by > 0 { 0 } else { count - 1 }),
            Some(index) => Some(index.saturating_add_signed(by).min(count - 1)),
        };

        if self.view == View::Diff {
            match key {
                Key::Up => self.top = self.top.saturating_sub(1),
                Key::Down => self.top = self.top.saturating_add(1),
                Key::PageUp => self.top = self.top.saturating_sub(page),
                Key::PageDown => self.top = self.top.saturating_add(page),
                Key::Home => (self.top, self.left) = (0, 0),
                Key::End => self.top = count.saturating_sub(page),
                Key::Left => self.left = self.left.saturating_sub(4),
                Key::Right => self.left = self.left.saturating_add(4),
                Key::Escape => {
                    self.view = if self.active_path.is_some() { View::Changes } else { View::Projects };
                    self.selected = None;
                    self.top = 0;
                    self.left = 0;
                    self.reload_active();
                }
                _ => {}
            }
            return false;
        }

        match key {
            Key::Up => self.selected = step(self.selected, -1),
            Key::Down => self.selected = step(self.selected, 1),
            Key::PageUp => self.selected = step(self.selected, -(page as isize)),
            Key::PageDown => self.selected = step(self.selected, page as isize),
            Key::Home => self.selected = step(None, 1),
            Key::End => self.selected = step(None, -1),
            Key::Enter => {
                if let Some(index) = self.selected {
                    self.activate_row(index);
                }
            }
            Key::Escape if self.view == View::History => {
                self.view = if self.active_path.is_some() { View::Changes } else { View::Projects };
                self.selected = None;
                self.top = 0;
                self.reload_active();
            }
            Key::Escape if self.view == View::Changes => {
                self.view = View::Projects;
                self.selected = None;
                self.top = 0;
                self.reload_projects();
            }
            _ => {}
        }
        if let Some(index) = self.selected {
            self.top = self.top.clamp((index + 1).saturating_sub(page), index);
        }
        false
    }

    fn draw_projects(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, rows: usize) {
        if self.projects.is_empty() {
            let msg = alloc::format!("Nenhum projeto em {}. Carrega em Importar.", project::ROOT);
            canvas.centered(glyphs, area, &msg, Style::new(16, theme::DIM));
            return;
        }
        let text = Style::new(16, theme::TEXT);
        let bold = text.bold();
        let dim = Style::new(16, theme::DIM);
        let accent = Style::new(16, theme::ACCENT);

        for index in self.top..self.projects.len().min(self.top + rows) {
            let info = &self.projects[index];
            let y = area.y + 4 + (index - self.top) as i32 * ROW;
            if self.selected == Some(index) || self.active_path.as_deref() == Some(info.path.as_str()) {
                let alpha = if self.selected == Some(index) { 120 } else { 55 };
                canvas.rounded(Rect::new(6, y, area.w - 18, ROW), 7, theme::ACCENT, alpha);
            }
            draw_kind(canvas, Kind::Directory, 18, y + 6);
            let rev_label = alloc::format!("r{}", info.head);
            let date_label = format_date(info.imported_at);
            let right_edge = area.w - 24;
            let date_x = right_edge - dim.width(&date_label);
            let rev_x = date_x - accent.width(&rev_label) - 16;
            let name_x = 46;
            let name_room = ((rev_x - name_x - 16) / 8).max(4) as usize;
            let shown_name = truncate(&info.name, name_room);
            let name_end = canvas.text(glyphs, name_x, y + 6, &shown_name, bold);
            let url_room = ((rev_x - name_end - 24) / 8).max(0) as usize;
            if url_room > 8 {
                let url_text = if info.reference.is_empty() {
                    info.url.clone()
                } else {
                    alloc::format!("{} ({})", info.url, info.reference)
                };
                canvas.text(glyphs, name_end + 12, y + 6, &truncate(&url_text, url_room), dim);
            }
            canvas.text(glyphs, rev_x, y + 6, &rev_label, accent);
            if !date_label.is_empty() {
                canvas.text(glyphs, date_x, y + 6, &date_label, dim);
            }
        }
        draw_scroll(canvas, area, self.top, rows, self.projects.len());
    }

    fn draw_changes_header(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, bounds: Rect) {
        let header = Rect::new(0, TOOLBAR, bounds.w, HEADER);
        canvas.fill(header, theme::TITLE_BACK);
        canvas.fill(Rect::new(0, header.bottom() - 1, bounds.w, 1), theme::PANEL);
        let Some(info) = &self.active else { return };

        let room = ((bounds.w - 32) / 8).max(8) as usize;
        let rev_label = if info.head == info.latest {
            alloc::format!("r{}", info.head)
        } else {
            alloc::format!("r{} / r{}", info.head, info.latest)
        };
        let rev_style = Style::new(16, theme::ACCENT).bold();
        let rev_x = bounds.w - rev_style.width(&rev_label) - 18;
        let name_end = canvas.text(glyphs, 14, header.y + 6, &truncate(&info.name, room), Style::new(16, theme::TEXT).bold());
        let ref_room = ((rev_x - name_end - 24) / 8).max(0) as usize;
        if ref_room > 3 && !info.reference.is_empty() {
            canvas.text(glyphs, name_end + 12, header.y + 6, &truncate(&info.reference, ref_room), Style::new(16, theme::DIM));
        }
        canvas.text(glyphs, rev_x, header.y + 6, &rev_label, rev_style);

        let sub = alloc::format!("{}  ·  {}", info.path, info.url);
        canvas.text(glyphs, 14, header.y + 27, &truncate(&sub, room), Style::new(16, theme::DIM));
    }

    fn draw_changes(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, rows: usize) {
        let items = self.change_rows();
        let text = Style::new(16, theme::TEXT);
        let dim = Style::new(16, theme::DIM);
        let section = Style::new(16, theme::DIM).bold();

        for index in self.top..items.len().min(self.top + rows) {
            let y = area.y + 4 + (index - self.top) as i32 * ROW;
            if self.selected == Some(index) {
                canvas.rounded(Rect::new(6, y, area.w - 18, ROW), 7, theme::ACCENT, 120);
            }
            match &items[index] {
                ChangeRow::Header(title, count) => {
                    canvas.text(glyphs, 14, y + 6, &alloc::format!("{title} ({count})"), section);
                    canvas.fill(Rect::new(14, y + ROW - 3, area.w - 36, 1), theme::PANEL);
                }
                ChangeRow::Note(note) => {
                    canvas.text(glyphs, 22, y + 6, note, dim);
                }
                ChangeRow::Change(change_index) => {
                    let change = &self.changes[*change_index];
                    let (tag, color) = match change.kind {
                        ChangeKind::Added => ("A", theme::GOOD),
                        ChangeKind::Modified => ("M", theme::WARNING),
                        ChangeKind::Deleted => ("D", theme::BAD),
                    };
                    canvas.rounded(Rect::new(16, y + 4, 22, 20), 4, color, 45);
                    canvas.centered(glyphs, Rect::new(16, y + 4, 22, 20), tag, Style::new(16, color).bold());
                    let room = ((area.w - 72) / 8).max(4) as usize;
                    let name_style = if matches!(change.kind, ChangeKind::Deleted) {
                        Style::new(16, theme::BAD)
                    } else {
                        text
                    };
                    canvas.text(glyphs, 46, y + 6, &truncate(&change.path, room), name_style);
                }
                ChangeRow::Entry(entry_index) => {
                    let entry = &self.entries[*entry_index];
                    draw_kind(canvas, entry.node.kind, 18, y + 6);
                    let right_edge = area.w - 24;
                    let size_label = if entry.node.kind == Kind::File {
                        format_size(entry.node.size)
                    } else {
                        String::new()
                    };
                    let name_end = right_edge - dim.width(&size_label) - 16;
                    let room = ((name_end - 46) / 8).max(4) as usize;
                    canvas.text(glyphs, 46, y + 6, &truncate(&entry.name, room), text);
                    if !size_label.is_empty() {
                        canvas.text(glyphs, right_edge - dim.width(&size_label), y + 6, &size_label, dim);
                    }
                }
            }
        }
        draw_scroll(canvas, area, self.top, rows, items.len());
    }

    fn draw_sub_header(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, bounds: Rect, title: &str, right: &str) {
        let header = Rect::new(0, TOOLBAR, bounds.w, SUB_HEADER);
        canvas.fill(header, theme::TITLE_BACK);
        canvas.fill(Rect::new(0, header.bottom() - 1, bounds.w, 1), theme::PANEL);
        let dim = Style::new(16, theme::DIM);
        let right_x = bounds.w - dim.width(right) - 16;
        let room = ((right_x - 26) / 8).max(4) as usize;
        canvas.text(glyphs, 14, header.y + 9, &truncate(title, room), Style::new(16, theme::TEXT).bold());
        canvas.text(glyphs, right_x, header.y + 9, right, dim);
    }

    fn draw_diff(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, rows: usize) {
        if self.diff_lines.is_empty() {
            canvas.centered(glyphs, area, "Sem diferenças em relação à revisão atual.", Style::new(16, theme::DIM));
            return;
        }
        let room = ((area.w - 28) / 8).max(1) as usize;
        for index in self.top..self.diff_lines.len().min(self.top + rows) {
            let line = &self.diff_lines[index];
            let y = area.y + 2 + (index - self.top) as i32 * DIFF_ROW;
            let (color, bg, bold): (Color, Option<Color>, bool) = if line.starts_with("+++ ")
                || line.starts_with("--- ")
                || line.starts_with("diff ")
                || line.starts_with("index ")
            {
                (theme::DIM, Some(0x232734), true)
            } else if line.starts_with("@@") {
                (theme::ACCENT, Some(0x25243b), true)
            } else if line.starts_with('+') {
                (theme::GOOD, Some(0x162b22), false)
            } else if line.starts_with('-') {
                (theme::BAD, Some(0x2f1a20), false)
            } else {
                (theme::TEXT, None, false)
            };
            if let Some(bg) = bg {
                canvas.fill(Rect::new(0, y, area.w - 10, DIFF_ROW), bg);
            }
            let style = if bold {
                Style::new(16, color).bold()
            } else {
                Style::new(16, color)
            };
            let shown: String = line.chars().skip(self.left).take(room).collect();
            canvas.text(glyphs, 10, y + 1, &shown, style);
        }
        draw_scroll(canvas, area, self.top, rows, self.diff_lines.len());
    }

    fn draw_history(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, rows: usize) {
        if self.revisions.is_empty() {
            canvas.centered(glyphs, area, "Sem revisões guardadas.", Style::new(16, theme::DIM));
            return;
        }
        let head = self.active.as_ref().map(|info| info.head);
        let text = Style::new(16, theme::TEXT);
        let dim = Style::new(16, theme::DIM);
        let accent = Style::new(16, theme::ACCENT).bold();

        for index in self.top..self.revisions.len().min(self.top + rows) {
            let rev = &self.revisions[index];
            let y = area.y + 4 + (index - self.top) as i32 * ROW;
            let is_head = head == Some(rev.id);
            if self.selected == Some(index) {
                canvas.rounded(Rect::new(6, y, area.w - 18, ROW), 7, theme::ACCENT, 120);
            } else if is_head {
                canvas.rounded(Rect::new(6, y, area.w - 18, ROW), 7, theme::GOOD, 35);
            }
            let tag = if is_head {
                alloc::format!("r{} *", rev.id)
            } else {
                alloc::format!("r{}", rev.id)
            };
            let tag_x = 16;
            let msg_x = canvas.text(glyphs, tag_x, y + 6, &tag, accent) + 8;
            let date_label = format_date(rev.timestamp);
            let date_x = area.w - dim.width(&date_label) - 24;
            let msg_room = ((date_x - msg_x - 20) / 8).max(4) as usize;
            let label = alloc::format!("— {}", rev.message);
            canvas.text(glyphs, msg_x, y + 6, &truncate(&label, msg_room), text);
            if !date_label.is_empty() {
                canvas.text(glyphs, date_x, y + 6, &date_label, dim);
            }
        }
        draw_scroll(canvas, area, self.top, rows, self.revisions.len());
    }

    fn draw(&mut self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        let rows = visible_rows(bounds, self.view);
        self.top = self.top.min(self.count().saturating_sub(rows));
        let area = list_area(bounds, self.view);

        let project_name = self.active.as_ref().map(|info| info.name.as_str()).unwrap_or("");
        let title = match self.view {
            View::Projects => "Projetos".to_string(),
            View::Changes => alloc::format!("Projetos · {project_name}"),
            View::Diff => alloc::format!("Projetos · {project_name} · Diff"),
            View::History => alloc::format!("Projetos · {project_name} · Histórico"),
        };
        window.set_title(&title);

        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            match self.view {
                View::Projects => self.draw_projects(canvas, &mut glyphs, area, rows),
                View::Changes => {
                    self.draw_changes_header(canvas, &mut glyphs, bounds);
                    self.draw_changes(canvas, &mut glyphs, area, rows);
                }
                View::Diff => {
                    let count = self.diff_lines.len();
                    let label = alloc::format!("Diff · {project_name}");
                    let right = alloc::format!("{count} linhas · ←/→ rola");
                    self.draw_sub_header(canvas, &mut glyphs, bounds, &label, &right);
                    self.draw_diff(canvas, &mut glyphs, area, rows);
                }
                View::History => {
                    let label = alloc::format!("Histórico · {project_name}");
                    self.draw_sub_header(canvas, &mut glyphs, bounds, &label, "Clique/Enter restaura");
                    self.draw_history(canvas, &mut glyphs, area, rows);
                }
            }
            draw_toolbar(canvas, &mut glyphs, &BUTTONS);
            match (&self.asking, &self.message) {
                (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => {
                    draw_status(canvas, &mut glyphs, text, "", if *bad { theme::BAD } else { theme::GOOD });
                }
                (None, None) => {
                    let (left, right) = match self.view {
                        View::Projects => (alloc::format!("{} projetos", self.projects.len()), project::ROOT.to_string()),
                        View::Changes => {
                            let n = self.changes.len();
                            let what = if n == 1 { "alteração" } else { "alterações" };
                            (alloc::format!("{n} {what}"), "Clique abre ficheiro".to_string())
                        }
                        View::Diff => (
                            alloc::format!("Linha {}/{}", (self.top + 1).min(self.diff_lines.len()), self.diff_lines.len()),
                            "Esc volta".to_string(),
                        ),
                        View::History => (alloc::format!("{} revisões", self.revisions.len()), "Esc volta".to_string()),
                    };
                    draw_status(canvas, &mut glyphs, &left, &right, theme::DIM);
                }
            }
        }
        window.show();
    }
}

/// Ponto de entrada da app Projetos. Aceita opcionalmente o caminho de um projeto.
pub extern "C" fn run(argument: usize) {
    let initial = take_path(argument);
    let Some(mut window) = Window::open("Projetos", 800, 520) else { return };
    let mut state = State::new();
    state.reload_projects();
    if let Some(path) = initial {
        if project::is_project(&path) {
            state.open_project(path);
        } else {
            state.warn("Essa pasta não é um projeto.");
        }
    } else if state.projects.len() == 1 {
        let path = state.projects[0].path.clone();
        state.open_project(path);
    }

    loop {
        state.draw(&mut window);
        let bounds = window.canvas.bounds();
        let event = loop {
            match window.wait(Some(1_000)) {
                None if state.generation == files::generation() => {}
                event => break event,
            }
        };
        match event {
            Some(Event::Close) => return,
            None => state.refresh(),
            Some(Event::Key(key, _)) => {
                if state.key(&mut window, key, visible_rows(bounds, state.view)) {
                    return;
                }
            }
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                if let Some(label) = toolbar_hit(&BUTTONS, x, y) {
                    state.button(label);
                }
            }
            Some(Event::Press(_, y)) if y < bounds.h - STATUS => {
                let area = list_area(bounds, state.view);
                if y >= area.y && state.view != View::Diff {
                    let index = state.top + ((y - area.y - 4).max(0) / row_height(state.view)) as usize;
                    if index < state.count() {
                        state.selected = Some(index);
                        state.message = None;
                        state.activate_row(index);
                    }
                }
            }
            Some(Event::Wheel(steps)) => {
                state.top = state.top.saturating_add_signed(steps as isize * -2);
            }
            _ => {}
        }
    }
}
