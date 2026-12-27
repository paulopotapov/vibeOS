//! Os ficheiros do disco, as versões guardadas para onde se pode voltar, e a pasta
//! partilhada com o computador onde a VM corre.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::editor::draw_scroll_bar;
use super::field::{Answer, Field};
use super::peek::Peek;
use super::{draw_status, draw_toolbar, open_file, pinned, toolbar_hit, Clicks, STATUS, TOOLBAR};
use crate::calendar::Date;
use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::{archives, clipboard, files, rights, search};
use crate::fs::{self, Entry, Error, Kind, Version};
use crate::keys::Key;
use crate::share::{self, Item};

const BUTTONS: [&str; 7] = ["↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões", "Lixeira"];
const SHARING_BUTTONS: [&str; 8] = ["↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões", "Computador", "Lixeira"];
const COMPUTER_BUTTONS: [&str; 4] = ["Ficheiros", "↑", "Trazer", "Mandar"];
const VERSION_BUTTONS: [&str; 3] = ["Ficheiros", "Guardar agora", "Voltar a esta"];
const TRASH_BUTTONS: [&str; 3] = ["Ficheiros", "Restaurar", "Esvaziar"];
/// Só aparece um destes, conforme o que está escolhido.
const ZIP: &str = "Fazer .zip";
const RUN: &str = "Correr";
const PEEK: &str = "Espreitar";
const EDIT: &str = "Mudar o programa";
const PIN: &str = "Pôr na barra";
const UNPIN: &str = "Tirar da barra";
const ROW: i32 = 28;

/// O que se está a ver.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Files,
    Versions,
    Computer,
    Trash,
}

#[derive(PartialEq)]
enum Asking {
    Filter,
    NewDirectory,
    NewFile,
    Rename(String),
    SaveVersion,
}

struct State {
    directory: String,
    entries: Vec<Entry>,
    versions: Vec<Version>,
    trash_items: Vec<crate::trash::Item>,
    place: Place,
    /// Há uma pasta partilhada com o computador.
    sharing: bool,
    /// O que há na pasta partilhada, em que parte dela se está, e o caminho do que se
    /// escolheu nos ficheiros antes de lá ir.
    items: Vec<Item>,
    far: String,
    to_send: Option<String>,
    selected: Option<usize>,
    sort_by_size: bool,
    filter: String,
    top: usize,
    /// O que se escolheu é novo: tem de ficar à vista.
    reveal: bool,
    /// O ficheiro escolhido está a ser mostrado por cima da lista.
    peeking: bool,
    peek: Option<Peek>,
    asking: Option<(Asking, Field)>,
    /// Um aviso para a faixa do fundo, e se é mau.
    message: Option<(String, bool)>,
    /// Como estava o disco quando se leu isto.
    generation: u32,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    canvas.rounded(Rect::new(area.x + 10, area.y + 12, 15, 10), 3, 0xdcebff, 255);
    canvas.rounded(Rect::new(area.x + 10, area.y + 16, area.w - 20, area.h - 28), 4, 0xffffff, 255);
}

/// Uma pasta ou uma folha, pequenas, ao lado do nome.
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

fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => alloc::format!("{bytes} B"),
        1024..=1_048_575 => alloc::format!("{} KiB", bytes.div_ceil(1024)),
        _ => alloc::format!("{} MiB", bytes.div_ceil(1 << 20)),
    }
}

fn copy_entry<D: fs::Disk>(disk: &mut fs::Fs<D>, from: &str, to: &str) -> Result<(), Error> {
    let node = disk.stat(from)?;
    match node.kind {
        Kind::File => {
            let data = disk.read(from)?;
            disk.write(to, &data)
        }
        Kind::Directory => {
            disk.make_directory(to)?;
            for entry in disk.list(from)? {
                let source = alloc::format!("{}/{}", from.trim_end_matches('/'), entry.name);
                let destination = alloc::format!("{}/{}", to.trim_end_matches('/'), entry.name);
                copy_entry(disk, &source, &destination)?;
            }
            Ok(())
        }
    }
}

fn rows(bounds: Rect) -> usize {
    ((bounds.h - TOOLBAR - STATUS - 8) / ROW).max(1) as usize
}

impl State {
    fn count(&self) -> usize {
        match self.place {
            Place::Files => self.entries.len(),
            Place::Versions => self.versions.len(),
            Place::Computer => self.items.len(),
            Place::Trash => self.trash_items.len(),
        }
    }

    fn buttons(&self) -> Vec<&'static str> {
        let mut buttons = match self.place {
            Place::Files if self.sharing => SHARING_BUTTONS.to_vec(),
            Place::Files => BUTTONS.to_vec(),
            Place::Versions => VERSION_BUTTONS.to_vec(),
            Place::Computer => COMPUTER_BUTTONS.to_vec(),
            Place::Trash => TRASH_BUTTONS.to_vec(),
        };
        if let Some(path) = self.program() {
            buttons.push(if pinned::is_pinned(&path) { UNPIN } else { PIN });
        } else if self.name().is_some() {
            buttons.push(ZIP);
        }
        buttons
    }

    /// O que se pode fazer ao que está debaixo do rato.
    fn menu(&self) -> Vec<(&'static str, Event)> {
        let mut names = Vec::new();
        if let Some(path) = self.program() {
            names.extend([RUN, EDIT, if pinned::is_pinned(&path) { UNPIN } else { PIN }]);
        } else if self.name().is_some() {
            names.push("Abrir");
        }
        if let Some(index) = self.selected.filter(|_| self.place == Place::Files) {
            if let Some(entry) = self.entries.get(index) {
                match entry.node.kind {
                    Kind::Directory => names.extend(["Abrir no Terminal", PEEK, "Copiar", "", "Mudar nome", ZIP, "Apagar", ""]),
                    Kind::File => names.extend([PEEK, "Duplicar", "Copiar", "", "Mudar nome", ZIP, "Apagar", ""]),
                }
            }
        }
        names.extend(["Copiar", "Colar", "", if self.sort_by_size { "Ordenar por Nome" } else { "Ordenar por Tamanho" }, "", "Nova pasta", "Novo ficheiro"]);
        names.into_iter().map(|name| (name, Event::Chosen(name))).collect()
    }

    /// O caminho do que está escolhido, se for um programa.
    fn program(&self) -> Option<String> {
        self.name().map(|name| self.path(&name)).filter(|path| rights::language(path).is_some())
    }

    /// Escolhe o que se acabou de fazer nesta pasta, ou diz porque não deu.
    fn finish(&mut self, made: Result<(String, &str), &str>) {
        self.reload();
        match made {
            Ok((path, text)) => {
                self.select_name(&share::last_name(&path));
                self.reveal = true;
                self.say(text);
            }
            Err(reason) => self.message = Some((reason.to_string(), true)),
        }
    }

    fn pin(&mut self, wanted: bool) {
        let Some(path) = self.program() else { return };
        let done = if wanted { pinned::pin(&path) } else { pinned::unpin(&path) };
        self.message = Some(match done {
            Ok(()) if wanted => ("Já está na barra de baixo, ao pé das apps.".to_string(), false),
            Ok(()) => ("Tirei-o da barra. O ficheiro continua aqui.".to_string(), false),
            Err(reason) => (reason.to_string(), true),
        });
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    /// Faz algo aos ficheiros e lê a pasta outra vez. Devolve se correu bem.
    fn change(&mut self, action: impl FnOnce() -> Result<(), Error>) -> bool {
        let result = action();
        self.message = result.err().map(|error| (files::explain(error).to_string(), true));
        self.reload();
        result.is_ok()
    }

    fn reload(&mut self) {
        let before = self.name();
        self.generation = files::generation();
        let read = files::with(|fs| Ok((fs.list(&self.directory)?, fs.versions().cloned().collect::<Vec<_>>())));
        match read {
            Ok((mut entries, versions)) => {
                if self.directory == "/" {
                    entries.retain(|entry| entry.name != ".lixeira" && entry.name != crate::shell::HISTORY_NAME && entry.name != crate::shell::ALIASES_NAME && entry.name != crate::shell::ENV_NAME);
                }
                entries.sort_by(|a, b| {
                    match (a.node.kind, b.node.kind) {
                        (Kind::Directory, Kind::Directory) => a.name.cmp(&b.name),
                        (Kind::Directory, Kind::File) => core::cmp::Ordering::Less,
                        (Kind::File, Kind::Directory) => core::cmp::Ordering::Greater,
                        (Kind::File, Kind::File) if self.sort_by_size => b.node.size.cmp(&a.node.size).then_with(|| a.name.cmp(&b.name)),
                        (Kind::File, Kind::File) => a.name.cmp(&b.name),
                    }
                });
                let filter = search::plain_string(&self.filter);
                if !filter.is_empty() {
                    entries.retain(|entry| search::plain_string(&entry.name).contains(&filter));
                }
                (self.entries, self.versions) = (entries, versions);
            }
            Err(error) => {
                self.entries.clear();
                self.message = Some((files::explain(error).to_string(), true));
                // A pasta pode ter desaparecido: volta-se ao princípio.
                if self.directory != "/" {
                    self.directory = "/".to_string();
                    return self.reload();
                }
            }
        }
        self.versions.reverse();
        self.trash_items = crate::trash::list().unwrap_or_default();
        match before {
            Some(name) if self.place == Place::Files => self.select_name(&name),
            _ => self.selected = self.selected.filter(|index| *index < self.count()),
        }
    }

    /// Nome do que está selecionado.
    fn name(&self) -> Option<String> {
        let index = self.selected.filter(|_| self.place == Place::Files)?;
        self.entries.get(index).map(|entry| entry.name.clone())
    }

    fn select_name(&mut self, name: &str) {
        self.selected = self.entries.iter().position(|entry| entry.name == name);
    }

    fn path(&self, name: &str) -> String {
        alloc::format!("{}/{name}", self.directory.trim_end_matches('/'))
    }

    fn go_to(&mut self, directory: String) {
        self.directory = directory;
        (self.selected, self.top, self.message, self.peeking) = (None, 0, None, false);
        self.reload();
    }

    fn go_up(&mut self) {
        if self.place == Place::Computer {
            if let Some((parent, _)) = self.far.rsplit_once('/') {
                self.look_far(parent.to_string());
            }
            return;
        }
        let parts = fs::split(&self.directory);
        if let Some((last, parents)) = parts.split_last() {
            let (last, parent) = (last.to_string(), alloc::format!("/{}", parents.join("/")));
            self.go_to(parent);
            self.select_name(&last);
        }
    }

    fn open(&mut self) {
        self.peeking = false;
        if self.place == Place::Computer {
            match self.selected.and_then(|index| self.items.get(index)) {
                Some(item) if item.is_directory => {
                    self.look_far(alloc::format!("{}/{}", self.far, item.name));
                }
                Some(_) => self.say("Trazer copia-o para o vibeOS, e lá já se pode abrir."),
                None => {}
            }
            return;
        }
        let Some(entry) = self.selected.and_then(|index| self.entries.get(index)) else { return };
        let path = self.path(&entry.name);
        match entry.node.kind {
            Kind::Directory => self.go_to(path),
            Kind::File if path.to_lowercase().ends_with(".zip") => {
                self.finish(archives::unpack(&path, None).map(|(path, _)| (path, "O que lá estava ficou nesta pasta.")));
            }
            Kind::File => open_file(&path),
        }
    }

    fn show(&mut self, place: Place) {
        self.to_send = self.name().map(|name| self.path(&name));
        self.place = place;
        (self.selected, self.top, self.message) = (None, 0, None);
        match place {
            Place::Computer => {
                if self.look_far(String::new()) {
                    if let Some(path) = &self.to_send {
                        self.say(&alloc::format!("Mandar põe aqui {}.", share::last_name(path)));
                    }
                }
            }
            _ => self.reload(),
        }
    }

    /// Lê uma pasta do computador. Se não der, fica-se onde se estava.
    fn look_far(&mut self, path: String) -> bool {
        match share::list(&path) {
            Ok(items) => {
                (self.items, self.far) = (items, path);
                (self.selected, self.top, self.message) = (None, 0, None);
                true
            }
            Err(reason) => {
                self.message = Some((reason.to_string(), true));
                false
            }
        }
    }

    fn bring(&mut self) {
        let Some(item) = self.selected.and_then(|index| self.items.get(index)) else {
            return self.say("Escolhe primeiro o que queres trazer.");
        };
        let name = item.name.clone();
        self.message = Some(match share::bring(&alloc::format!("{}/{name}", self.far), &self.path(&name)) {
            Ok(_) => (alloc::format!("{name} está agora em {}.", self.directory), false),
            Err(reason) => (reason.to_string(), true),
        });
    }

    fn send(&mut self) {
        let Some(from) = self.to_send.clone() else {
            return self.say("Escolhe primeiro nos Ficheiros o que queres mandar.");
        };
        let name = share::last_name(&from);
        let sent = share::send(&from, &alloc::format!("{}/{name}", self.far), false);
        if self.look_far(self.far.clone()) {
            self.selected = self.items.iter().position(|item| item.name == name);
            self.message = Some(match sent {
                Ok(_) => (alloc::format!("{name} já está no computador."), false),
                Err(reason) => (alloc::format!("{name}: {reason}"), true),
            });
        }
    }

    fn copy_selected(&mut self) {
        let Some(path) = self.name().map(|name| self.path(&name)) else {
            return self.say("Escolhe primeiro o ficheiro ou pasta.");
        };
        clipboard::open().clone_from(&path);
        self.say("Copiado. Usa Colar noutra pasta.");
    }

    fn paste(&mut self) {
        let source = clipboard::get();
        if source.is_empty() {
            return self.say("Copiar primeiro guarda aqui o caminho a colar.");
        }
        let result = files::with(|fs| {
            let node = fs.stat(&source)?;
            let name = share::last_name(&source);
            let (base, extension) = match name.rsplit_once('.') {
                Some((base, extension)) if node.kind == Kind::File => (base, alloc::format!(".{extension}")),
                _ => (name.as_str(), String::new()),
            };
            let first = alloc::format!("{base}{extension}");
            let candidate = if fs.stat(&self.path(&first)).is_err() {
                first
            } else {
                let mut found = None;
                for number in 1..1_000 {
                    let candidate = if number == 1 {
                        alloc::format!("{base} - copia{extension}")
                    } else {
                        alloc::format!("{base} - copia {number}{extension}")
                    };
                    if fs.stat(&self.path(&candidate)).is_err() {
                        found = Some(candidate);
                        break;
                    }
                }
                found.ok_or(Error::AlreadyExists)?
            };
            let destination = self.path(&candidate);
            copy_entry(fs, &source, &destination)?;
            Ok(candidate)
        });
        match result {
            Ok(candidate) => {
                self.reload();
                self.select_name(&candidate);
                self.reveal = true;
                self.say(&alloc::format!("Colado como {candidate}."));
            }
            Err(error) => self.message = Some((files::explain(error).to_string(), true)),
        }
    }

    fn duplicate(&mut self) {
        let Some(name) = self.name() else { return self.say("Escolhe primeiro o ficheiro que queres duplicar.") };
        let source = self.path(&name);
        let (base, extension) = match name.rsplit_once('.') {
            Some((base, extension)) => (base, alloc::format!(".{extension}")),
            None => (name.as_str(), String::new()),
        };
        let result = files::with(|fs| {
            if fs.stat(&source)?.kind != Kind::File {
                return Err(Error::IsDirectory);
            }
            let data = fs.read(&source)?;
            let first = alloc::format!("{base} - cópia{extension}");
            match fs.stat(&self.path(&first)) {
                Err(Error::NotFound) => {
                    fs.write(&self.path(&first), &data)?;
                    return Ok(first);
                }
                Ok(_) => {}
                Err(error) => return Err(error),
            }
            for number in 2..usize::MAX {
                let candidate = alloc::format!("{base} - cópia {number}{extension}");
                match fs.stat(&self.path(&candidate)) {
                    Err(Error::NotFound) => {
                        let destination = self.path(&candidate);
                        fs.write(&destination, &data)?;
                        return Ok(candidate);
                    }
                    Ok(_) => continue,
                    Err(error) => return Err(error),
                }
            }
            unreachable!()
        });
        match result {
            Ok(candidate) => {
                self.reload();
                self.select_name(&candidate);
                self.reveal = true;
                self.say(&alloc::format!("Duplicado como {candidate}."));
            }
            Err(error) => self.message = Some((files::explain(error).to_string(), true)),
        }
    }

    fn button(&mut self, label: &str) {
        (self.asking, self.message, self.peeking) = (None, None, label == PEEK);
        match label {
            "↑" => self.go_up(),
            "Copiar" => self.copy_selected(),
            "Colar" => self.paste(),
            "Duplicar" => self.duplicate(),
            "Abrir no Terminal" => {
                if let Some(name) = self.name() {
                    let path = self.path(&name);
                    super::open_terminal_folder(&path);
                }
            }
            "Ordenar por Tamanho" => {
                self.sort_by_size = true;
                self.reload();
            }
            "Ordenar por Nome" => {
                self.sort_by_size = false;
                self.reload();
            }
            "Nova pasta" => self.asking = Some((Asking::NewDirectory, Field::new("Nome da pasta", ""))),
            "Novo ficheiro" => self.asking = Some((Asking::NewFile, Field::new("Nome do ficheiro", ""))),
            "Mudar nome" => match self.name() {
                Some(name) => self.asking = Some((Asking::Rename(name.clone()), Field::new("Nome novo", &name))),
                None => self.say("Escolhe primeiro o que queres mudar."),
            },
            "Apagar" => match self.name() {
                Some(name) => {
                    let path = self.path(&name);
                    if crate::trash::is_inside(&path) {
                        let done = self.change(|| {
                            files::with(|fs| {
                                fs.ensure_version(&alloc::format!("antes de apagar {name}"))?;
                                fs.remove(&path, true)
                            })
                        });
                        if done {
                            self.say(&alloc::format!("Apaguei {name}. Em Versões podes voltar atrás."));
                        }
                    } else {
                        let result = crate::trash::put(&path);
                        self.reload();
                        match result {
                            Ok(item) => self.say(&alloc::format!("Movido para a lixeira (#{}). Usa lixeira restaurar {} para recuperar.", item.id, item.id)),
                            Err(reason) => self.message = Some((reason.to_string(), true)),
                        }
                    }
                }
                None => self.say("Escolhe primeiro o que queres apagar."),
            },
            ZIP => {
                let Some(name) = self.name() else { return };
                let path = self.path(&name);
                self.finish(archives::pack(&[path], None).map(|path| (path, "Aqui está.")));
            }
            PIN => self.pin(true),
            UNPIN => self.pin(false),
            "Versões" => self.show(Place::Versions),
            "Ficheiros" => self.show(Place::Files),
            "Computador" => self.show(Place::Computer),
            "Lixeira" => self.show(Place::Trash),
            "Restaurar" => match self.selected.and_then(|index| self.trash_items.get(index)) {
                Some(item) => {
                    let id = item.id;
                    let result = crate::trash::restore(id);
                    self.reload();
                    match result {
                        Ok(path) => self.say(&alloc::format!("Restaurado para {path}")),
                        Err(reason) => self.message = Some((reason.to_string(), true)),
                    }
                }
                None => self.say("Escolhe primeiro o que queres restaurar."),
            },
            "Esvaziar" => {
                let result = crate::trash::empty();
                self.reload();
                match result {
                    Ok(count) => self.say(&alloc::format!("Lixeira esvaziada ({count} itens)")),
                    Err(reason) => self.message = Some((reason.to_string(), true)),
                }
            },
            "Trazer" => self.bring(),
            "Mandar" => self.send(),
            "Guardar agora" => self.asking = Some((Asking::SaveVersion, Field::new("Nome da versão", ""))),
            "Voltar a esta" => match self.selected.and_then(|index| self.versions.get(index)) {
                Some(version) => {
                    let (number, label) = (version.generation, version.label.clone());
                    if self.change(|| files::with(|fs| fs.restore(number))) {
                        self.selected = None;
                        self.say(&alloc::format!("O disco voltou a \"{label}\". O que havia antes também ficou guardado."));
                    }
                }
                None => self.say("Escolhe primeiro uma versão."),
            },
            _ => {}
        }
    }

    fn answered(&mut self, asking: Asking, text: &str) {
        let text = text.trim();
        if matches!(asking, Asking::SaveVersion) {
            let label = if text.is_empty() { "guardada à mão" } else { text };
            self.change(|| files::with(|fs| fs.save_version(label)));
            return;
        }
        // Um nome só: com uma barra, iria parar a outra pasta.
        if text.is_empty() || text.contains('/') {
            self.message = Some((files::explain(Error::BadName).to_string(), true));
            return;
        }
        let path = self.path(text);
        let done = match asking {
            Asking::NewDirectory => self.change(|| files::with(|fs| fs.make_directory(&path))),
            Asking::NewFile => self.change(|| {
                files::with(|fs| match fs.stat(&path) {
                    Err(Error::NotFound) => fs.write(&path, b""),
                    Err(error) => Err(error),
                    Ok(_) => Err(Error::AlreadyExists),
                })
            }),
            Asking::Rename(old) if old == text => true,
            Asking::Rename(old) => {
                let old = self.path(&old);
                let done = self.change(|| files::with(|fs| fs.rename(&old, &path)));
                if done {
                    pinned::renamed(&old, &path);
                }
                done
            }
            Asking::SaveVersion | Asking::Filter => true,
        };
        if done {
            self.select_name(text);
            self.reveal = true;
        }
    }

    fn key(&mut self, key: Key, page: usize) {
        if let Some((asking, mut field)) = self.asking.take() {
            if asking == Asking::Filter {
                match field.press(key) {
                    Answer::Waiting => {
                        self.filter = field.text().trim().to_string();
                        self.reload();
                        self.asking = Some((asking, field));
                    }
                    Answer::Done(text) => {
                        self.filter = text.trim().to_string();
                        self.reload();
                        self.asking = None;
                    }
                    Answer::GivenUp => {
                        self.filter.clear();
                        self.reload();
                        self.asking = None;
                    }
                }
                return;
            }
            match field.press(key) {
                Answer::Waiting => self.asking = Some((asking, field)),
                Answer::Done(text) => self.answered(asking, &text),
                Answer::GivenUp => {}
            }
            return;
        }
        let step = |selected: Option<usize>, by: isize, count: usize| match selected {
            _ if count == 0 => None,
            None => Some(if by > 0 { 0 } else { count - 1 }),
            Some(index) => Some(index.saturating_add_signed(by).min(count - 1)),
        };
        match key {
            Key::Char(' ') if self.name().is_some() => (self.peeking, self.message) = (!self.peeking, None),
            Key::Escape if self.peeking => self.peeking = false,
            Key::Up => self.selected = step(self.selected, -1, self.count()),
            Key::Down => self.selected = step(self.selected, 1, self.count()),
            Key::PageUp => self.selected = step(self.selected, -(page as isize), self.count()),
            Key::PageDown => self.selected = step(self.selected, page as isize, self.count()),
            Key::Home => self.selected = step(None, 1, self.count()),
            Key::End => self.selected = step(None, -1, self.count()),
            Key::Escape if self.place != Place::Files => self.show(Place::Files),
            Key::Enter if matches!(self.place, Place::Files | Place::Computer) => self.open(),
            Key::Backspace | Key::Left if matches!(self.place, Place::Files | Place::Computer) => self.go_up(),
            Key::Delete if self.place == Place::Files => self.button("Apagar"),
            Key::Ctrl('c') if self.place == Place::Files => self.copy_selected(),
            Key::Ctrl('v') if self.place == Place::Files => self.paste(),
            Key::Ctrl('f') if self.place == Place::Files => {
                self.asking = Some((Asking::Filter, Field::new("Filtrar", &self.filter)));
            }
            Key::Escape if self.place == Place::Files && !self.filter.is_empty() => {
                self.filter.clear();
                self.reload();
            }
            // Uma letra salta para o próximo nome que comece por ela.
            Key::Char(letter) if self.place == Place::Files => {
                let starts = |entry: &Entry| entry.name.chars().next().is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()));
                let from = self.selected.map_or(0, |index| index + 1);
                let found = (from..self.entries.len()).chain(0..from.min(self.entries.len())).find(|index| starts(&self.entries[*index]));
                self.selected = found.or(self.selected);
            }
            _ => {}
        }
        if let Some(index) = self.selected {
            self.top = self.top.clamp((index + 1).saturating_sub(page), index);
        }
    }

    fn draw(&mut self, window: &mut Window) {
        let title = match self.place {
            Place::Files => alloc::format!("Ficheiros · {}", self.directory),
            Place::Versions => "Ficheiros · versões".to_string(),
            Place::Computer => alloc::format!("Ficheiros · no computador{}", self.far),
            Place::Trash => "Ficheiros · lixeira".to_string(),
        };
        window.set_title(&title);
        let bounds = window.canvas.bounds();
        let rows = rows(bounds);
        if let (true, Some(index)) = (core::mem::take(&mut self.reveal), self.selected) {
            self.top = self.top.clamp((index + 1).saturating_sub(rows), index);
        }
        self.top = self.top.min(self.count().saturating_sub(rows));
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            for index in self.top..self.count().min(self.top + rows) {
                let y = TOOLBAR + 4 + (index - self.top) as i32 * ROW;
                if self.selected == Some(index) {
                    canvas.rounded(Rect::new(6, y, bounds.w - 18, ROW), 7, theme::ACCENT, 120);
                }
                match self.place {
                    Place::Files => {
                        let Entry { name, node } = &self.entries[index];
                        draw_entry(canvas, &mut glyphs, name, node.kind, node.size, node.modified, y);
                    }
                    Place::Versions => draw_version(canvas, &mut glyphs, &self.versions[index], y),
                    Place::Computer => {
                        let Item { name, is_directory, size, modified } = &self.items[index];
                        let kind = if *is_directory { Kind::Directory } else { Kind::File };
                        draw_entry(canvas, &mut glyphs, name, kind, *size, *modified, y);
                    }
                    Place::Trash => draw_trash_item(canvas, &mut glyphs, &self.trash_items[index], y),
                }
            }
            let area = Rect::new(0, TOOLBAR, bounds.w, bounds.h - TOOLBAR - STATUS);
            let peeked = self.name().filter(|_| self.peeking).map(|name| self.path(&name));
            self.peeking = peeked.is_some();
            self.peek = peeked.map(|path| match self.peek.take() {
                Some(peek) if peek.is_fresh(&path, area) => peek,
                _ => Peek::new(&path, area),
            });
            if self.count() == 0 {
                let empty = match self.place {
                    Place::Trash => "A lixeira está vazia.",
                    _ => "Não há nada nesta pasta.",
                };
                canvas.centered(&mut glyphs, area, empty, Style::new(16, theme::DIM));
            }
            match &self.peek {
                Some(peek) => peek.draw(canvas, &mut glyphs, area),
                None => draw_scroll_bar(canvas, canvas.bounds().w, self.top, rows, self.count()),
            }
            draw_toolbar(canvas, &mut glyphs, &self.buttons());
            let space = files::with(|fs| Ok(fs.usage())).map_or(String::new(), |(used, total)| alloc::format!("{} livres", size(total - used)));
            match (&self.asking, &self.message) {
                (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
                (None, None) if self.peeking => {
                    let name = self.name().unwrap_or_default();
                    let details = self.peek.as_ref().map_or("", Peek::details);
                    draw_status(canvas, &mut glyphs, &alloc::format!("{name}   {details}"), "Espaço fecha, Enter abre", theme::TEXT);
                }
                (None, None) => {
                    let bytes: u64 = if self.place == Place::Files {
                        self.entries.iter().filter(|entry| entry.node.kind == Kind::File).map(|entry| entry.node.size).sum()
                    } else { 0 };
                    let what = match (self.place, self.count()) {
                        (Place::Versions, 1) => "versão guardada",
                        (Place::Versions, _) => "versões guardadas",
                        (Place::Trash, 1) => "item na lixeira",
                        (Place::Trash, _) => "itens na lixeira",
                        (_, 1) => "coisa aqui",
                        _ => "coisas aqui",
                    };
                    let total = if self.place == Place::Files { alloc::format!("{} {what} · {}", self.count(), size(bytes)) } else { alloc::format!("{} {what}", self.count()) };
                    draw_status(canvas, &mut glyphs, &total, &space, theme::DIM);
                }
            }
        }
        window.show();
    }
}

fn draw_entry(canvas: &mut Canvas, glyphs: &mut Glyphs, name: &str, kind: Kind, bytes: u64, modified: u64, y: i32) {
    let (text, dim) = (Style::new(16, theme::TEXT), Style::new(16, theme::DIM));
    let width = canvas.bounds().w;
    draw_kind(canvas, kind, 18, y + 6);
    let date = Date(modified).to_string();
    let date_x = width - dim.width(&date) - 24;
    let room = ((date_x - 100 - 48) / 8).max(4) as usize;
    let name: String = name.chars().take(room).collect();
    canvas.text(glyphs, 48, y + 6, &name, text);
    if kind == Kind::File {
        let size = size(bytes);
        canvas.text(glyphs, date_x - dim.width(&size) - 20, y + 6, &size, dim);
    }
    canvas.text(glyphs, date_x, y + 6, &date, dim);
}

fn draw_version(canvas: &mut Canvas, glyphs: &mut Glyphs, version: &Version, y: i32) {
    let x = canvas.text(glyphs, 18, y + 6, &Date(version.time).to_string(), Style::new(16, theme::DIM));
    canvas.text(glyphs, x + 20, y + 6, &version.label, Style::new(16, theme::TEXT));
}

fn draw_trash_item(canvas: &mut Canvas, glyphs: &mut Glyphs, item: &crate::trash::Item, y: i32) {
    let (text, dim) = (Style::new(16, theme::TEXT), Style::new(16, theme::DIM));
    let kind = if item.is_dir { Kind::Directory } else { Kind::File };
    draw_kind(canvas, kind, 18, y + 6);
    let width = canvas.bounds().w;
    let max_origin_chars = ((width - 24 - 160) / 8).max(4) as usize;
    let origin: String = alloc::format!("de {}", item.original).chars().take(max_origin_chars).collect();
    let origin_x = width - dim.width(&origin) - 24;
    let room = ((origin_x - 20 - 48) / 8).max(4) as usize;
    let name: String = item.name.chars().take(room).collect();
    canvas.text(glyphs, 48, y + 6, &name, text);
    canvas.text(glyphs, origin_x, y + 6, &origin, dim);
}

/// Pode vir com a pasta por onde começar.
pub extern "C" fn run(argument: usize) {
    let directory = super::take_path(argument).unwrap_or_else(|| "/".to_string());
    // Cabem os botões todos, também o que aparece com um programa escolhido.
    let width = if share::is_open() { 940 } else { 820 };
    let Some(mut window) = Window::open("Ficheiros", width, 460) else { return };
    let mut state = State {
        directory,
        entries: Vec::new(),
        versions: Vec::new(),
        trash_items: Vec::new(),
        place: Place::Files,
        sharing: share::is_open(),
        items: Vec::new(),
        far: String::new(),
        to_send: None,
        selected: None,
        sort_by_size: false,
        filter: String::new(),
        top: 0,
        reveal: false,
        peeking: false,
        peek: None,
        asking: None,
        message: None,
        generation: 0,
    };
    state.reload();
    let mut clicks = Clicks::default();
    loop {
        state.draw(&mut window);
        let bounds = window.canvas.bounds();
        // Uma vez por segundo vê se alguém mexeu no disco.
        let event = loop {
            let pause = state.peek.as_ref().map_or(1_000, |peek| peek.pause().min(1_000));
            match window.wait(Some(pause)) {
                None if state.generation == files::generation() => {
                    if state.peek.as_mut().is_some_and(Peek::roll) {
                        state.draw(&mut window);
                    }
                }
                event => break event,
            }
        };
        match event {
            Some(Event::Close) => return,
            None => state.reload(),
            Some(Event::Key(key, _)) => state.key(key, rows(bounds)),
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                if let Some(label) = toolbar_hit(&state.buttons(), x, y) {
                    state.button(label);
                }
            }
            Some(Event::Press(_, y)) if state.peeking && y < bounds.h - STATUS => state.peeking = false,
            Some(Event::Press(x, y)) if y < bounds.h - STATUS => {
                let index = state.top + ((y - TOOLBAR - 4).max(0) / ROW) as usize;
                state.selected = (index < state.count()).then_some(index);
                state.message = None;
                if clicks.is_double(x, y) && matches!(state.place, Place::Files | Place::Computer) {
                    state.open();
                }
            }
            Some(Event::Menu(x, y)) if y >= TOOLBAR && y < bounds.h - STATUS && state.place == Place::Files && !state.peeking => {
                let index = state.top + ((y - TOOLBAR - 4).max(0) / ROW) as usize;
                state.selected = (index < state.count()).then_some(index);
                state.message = None;
                state.draw(&mut window);
                window.menu(x, y, &state.menu());
            }
            Some(Event::Chosen("Abrir")) => state.open(),
            Some(Event::Chosen(EDIT)) => {
                if let Some(path) = state.program() {
                    open_file(&path);
                }
            }
            Some(Event::Chosen(RUN)) => {
                if let Some(path) = state.program() {
                    pinned::launch(&path);
                }
            }
            Some(Event::Chosen(label)) => state.button(label),
            Some(Event::Wheel(steps)) => state.top = state.top.saturating_add_signed(steps as isize * -2),
            _ => {}
        }
    }
}
