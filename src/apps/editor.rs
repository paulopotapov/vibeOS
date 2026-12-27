//! O editor em janela.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::checker::Checker;
use super::field::{Answer, Field};
use super::knob::{Change, Knob};
use super::walker::{self, Button};
use super::{draw_status, draw_toolbar, ink_color, store, take_path, toolbar_hit, Clicks, STATUS, TOOLBAR};
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::debug::{self, Order, Stopped};
use crate::desktop::{self, theme, Event, Window, WindowId};
use crate::editor::{self, Editor, Ink, Place};
use crate::fs::Node;
use crate::keys::Key;
use crate::assembly;
use crate::completion::{self, Definition, Suggestion};
use crate::profile::{self, Profile};
use crate::{clipboard, clock, files, literal, registers, rights, scheduler, tidy};

const BUTTONS: [&str; 6] = ["Novo", "Guardar", "Guardar como", "Desfazer", "Refazer", "Procurar"];
const HTML_BUTTONS: [&str; 7] = ["Pré-visualizar", "Novo", "Guardar", "Guardar como", "Desfazer", "Refazer", "Procurar"];
const PROGRAM_BUTTONS: [&str; 8] = ["Correr", "Uma linha", "Novo", "Guardar", "Guardar como", "Desfazer", "Refazer", "Procurar"];
const LETTER: i32 = 8;
const LINE: i32 = 19;
/// De quanto em quanto se vê como vai o programa que se pôs a correr, em milissegundos, e
/// quanto se espera que ele comece.
const GLANCE: u64 = 300;
/// A cor do que valem as variáveis, ao lado da linha onde se fizeram.
const VALUE: Color = 0x4aa3a8;
const START: u64 = 4000;
/// Durante este tempo depois de o lançar, outra ordem para andar não o lança outra vez.
const PATIENCE: u64 = 1500;
/// O fundo da linha onde o programa parou.
const HERE: Color = 0x1c3a2e;
/// O número de uma linha onde ele deve parar.
const STOP: Color = 0xc2413b;
/// De quanto em quanto o programa a correr vê o número por que se puxa, em milissegundos.
const PULL: u64 = 120;

fn is_html(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

enum Asking {
    SaveAs,
    Find,
    GoToLine,
}

struct State {
    window: WindowId,
    editor: Editor,
    /// Onde se guarda; `None` se ainda não tem nome.
    path: Option<String>,
    /// Como estava o ficheiro quando se leu ou guardou, para notar se alguém
    /// mexeu nele entretanto.
    known: Option<Node>,
    asking: Option<(Asking, Field)>,
    wanted: String,
    /// Um aviso para a faixa do fundo, e se é mau.
    message: Option<(String, bool)>,
    /// De onde se saltou para outros sítios, para se poder voltar.
    trail: Vec<Place>,
    /// Já se avisou que se ia perder algo; à segunda faz-se mesmo.
    warned: bool,
    checker: Checker,
    /// O que se pode estar a querer escrever, e qual está escolhido.
    suggestions: Vec<Suggestion>,
    /// Os ficheiros que um programa em Assembly junta, e as linhas deles.
    included: (Vec<String>, Vec<String>),
    chosen: usize,
    /// Mostra-se quanto tempo gastou cada linha da última vez que o programa correu.
    timing: bool,
    /// Até quando se espera por um programa acabado de lançar, e o que o fez parar.
    launched: u64,
    failure: Option<(usize, String)>,
    /// Para mudar com o rato o número em que se carregou.
    knob: Option<Knob>,
    /// Quando se guardou o que o rato mudou, se há um programa a correr que o mostre já.
    live: Option<u64>,
    /// As linhas em que o programa deve parar, a contar do zero.
    stops: Vec<usize>,
    /// Quantas vezes o programa tinha parado ou seguido da última vez que se viu.
    seen: u32,
    /// Fecha-se a janela assim que ficar guardado.
    closing: bool,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let paper = Rect::new(area.x + 12, area.y + 9, area.w - 24, area.h - 18);
    canvas.rounded(paper, 4, 0xffffff, 255);
    for (row, width) in [14, 10, 14, 7].into_iter().enumerate() {
        canvas.rounded(Rect::new(paper.x + 5, paper.y + 6 + row as i32 * 6, width, 2), 1, 0x6a4be0, 255);
    }
}

impl State {
    fn new(path: Option<String>) -> Self {
        let mut state = Self {
            window: 0,
            editor: Editor::new(""),
            path: None,
            known: None,
            asking: None,
            wanted: String::new(),
            message: None,
            trail: Vec::new(),
            warned: false,
            checker: Checker::default(),
            suggestions: Vec::new(),
            included: Default::default(),
            chosen: 0,
            timing: false,
            launched: 0,
            failure: None,
            knob: None,
            live: None,
            stops: Vec::new(),
            seen: 0,
            closing: false,
        };
        // Pode vir com uma linha, a contar do zero, a seguir ao nome.
        let (path, line) = match path {
            Some(path) => path.split_once('\n').map_or((Some(path.clone()), 0), |(path, line)| (Some(path.to_string()), line.parse().unwrap_or(0))),
            None => (None, 0),
        };
        if let Some(path) = path {
            match files::with(|fs| Ok((fs.read(&path)?, fs.stat(&path)?))).map(|(data, node)| (String::from_utf8(data), node)) {
                Ok((Ok(text), node)) => {
                    state.editor = Editor::new(&text);
                    state.editor.point(line, 0, false);
                    (state.path, state.known) = (Some(path), Some(node));
                }
                Ok((Err(_), _)) => state.complain("Este ficheiro não é texto."),
                Err(error) => state.complain(files::explain(error)),
            }
        }
        state
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    fn complain(&mut self, text: &str) {
        self.message = Some((text.to_string(), true));
    }

    fn title(&self) -> String {
        let name = self.path.as_deref().unwrap_or("sem nome");
        alloc::format!("Editor · {name}{}", if self.editor.is_changed() { " •" } else { "" })
    }

    /// O que se vê do texto: colunas e linhas.
    fn view(&self, bounds: Rect) -> (usize, usize) {
        let width = bounds.w - self.gutter() - 8 - if self.walked().is_some() { walker::WIDTH } else { 0 };
        ((width / LETTER).max(1) as usize, ((bounds.h - TOOLBAR - STATUS - 8) / LINE).max(1) as usize)
    }

    /// Largura da coluna com os números das linhas.
    fn gutter(&self) -> i32 {
        (self.editor.lines().len().ilog10().max(1) as i32 + 1) * LETTER + 24
    }

    /// O que se sabe da última vez que isto correu, se o texto ainda é o mesmo.
    fn profile(&self) -> Option<Arc<Profile>> {
        (!self.editor.is_changed()).then(|| profile::of(self.path.as_deref()?)).flatten()
    }

    /// Isto é um programa, dos que se podem correr e parar em cada linha?
    fn is_program(&self) -> bool {
        self.path.as_deref().is_some_and(|path| rights::language(path).is_some())
    }

    fn buttons(&self) -> &'static [&'static str] {
        if self.path.as_deref().is_some_and(is_html) {
            &HTML_BUTTONS
        } else if self.is_program() {
            &PROGRAM_BUTTONS
        } else {
            &BUTTONS
        }
    }

    /// O programa que está a correr, mesmo que entretanto se tenha mudado o texto.
    fn running(&self) -> Option<Arc<Profile>> {
        let path = self.path.as_deref().filter(|_| self.is_program())?;
        profile::of(path).filter(|profile| profile.is_running())
    }

    /// O mesmo, se já se andou nele linha a linha.
    fn walked(&self) -> Option<Arc<Profile>> {
        self.running().filter(|profile| profile.session.is_used())
    }

    fn stopped(&self) -> Option<(Arc<Profile>, Arc<Stopped>)> {
        let profile = self.walked()?;
        let stopped = profile.session.stopped()?;
        Some((profile, stopped))
    }

    /// O texto é o do programa que está a correr?
    fn is_same(&self, profile: &Profile) -> bool {
        !self.editor.is_changed() && self.path.as_deref().is_some_and(|path| profile.is_same(path, self.known))
    }

    /// Onde parou, se foi neste ficheiro e ele ainda está igual.
    fn here(&self) -> Option<usize> {
        let (profile, stopped) = self.stopped()?;
        let (path, line) = profile.place(stopped.line)?;
        (self.path.as_deref() == Some(path) && self.is_same(&profile)).then_some(line)
    }

    /// O programa acabou de parar? Então vai-se ter com a linha.
    fn arrive(&mut self) -> bool {
        let changes = self.walked().map_or(0, |profile| profile.session.changes());
        if changes == self.seen {
            return false;
        }
        self.seen = changes;
        let Some(line) = self.here() else { return false };
        self.message = None;
        self.editor.point(line, 0, false);
        true
    }

    /// Diz em que linhas o programa deve parar.
    fn tell_stops(&self, hold: bool) {
        if let Some(path) = self.path.as_deref().filter(|_| self.is_program()) {
            debug::follow(self.window, path, &self.stops, hold);
        }
    }

    fn toggle_stop(&mut self, line: usize) {
        match self.stops.iter().position(|stop| *stop == line) {
            Some(index) => drop(self.stops.remove(index)),
            None => self.stops.push(line),
        }
        // Se o texto mudou, as linhas do programa que está a correr são outras.
        if !self.editor.is_changed() {
            self.tell_stops(false);
        }
    }

    /// Anda uma linha. Se o programa ainda não corre, começa-o e para logo no princípio.
    fn step(&mut self, order: Order) {
        if !self.is_program() {
            return self.complain("Só sei andar linha a linha em programas acabados em .vibe, .s ou .py.");
        }
        match self.running().filter(|profile| self.is_same(profile)) {
            Some(profile) if profile.session.stopped().is_some() => profile.session.order(order),
            Some(profile) if !profile.session.is_stepping() => profile.session.pause(),
            // A linha ainda não acabou: quem deixa a tecla em baixo não quer mais nada.
            Some(_) => {}
            // Ainda está a começar.
            None if clock::milliseconds() + START < self.launched + PATIENCE => {}
            None => self.run(true),
        }
    }

    /// Carregou-se na coluna com os registos? E em que botão?
    fn panel(&self, bounds: Rect, x: i32, y: i32) -> Option<Option<Button>> {
        let profile = self.walked()?;
        walker::hit(bounds, profile.session.stopped().is_some(), x, y)
    }

    fn walk(&mut self, button: Button) {
        let Some(profile) = self.walked() else { return };
        match button {
            Button::Step => profile.session.order(Order::Step),
            Button::Over => profile.session.order(Order::Over),
            Button::Continue => profile.session.order(Order::Continue),
            Button::Pause => profile.session.pause(),
            Button::End => drop(scheduler::kill(profile.session.task)),
            Button::Until if !self.is_same(&profile) => self.complain("O texto já não é o do programa que está a correr."),
            Button::Until => {
                let line = self.editor.cursor().line;
                if let Some(line) = self.path.as_deref().and_then(|path| profile.line_in(path, line)) {
                    profile.session.order(Order::Until(line));
                }
            }
        }
    }

    /// Vê se o programa que se lançou já parou com um erro, e vai ter com ele.
    fn glance(&mut self) {
        let failure = self.profile().and_then(|profile| profile.failure(self.path.as_deref()?, self.known));
        if failure != self.failure {
            if let Some((line, _)) = &failure {
                self.editor.point(*line, 0, false);
                self.launched = 0;
            }
            self.failure = failure;
        }
    }

    /// Quanto se pode dormir sem perder nada do que o programa faz.
    fn pause(&self) -> Option<u64> {
        let busy = clock::milliseconds() < self.launched || self.profile().is_some_and(|profile| profile.is_running());
        self.checker.pause().into_iter().chain(busy.then_some(GLANCE)).min()
    }

    fn draw(&mut self, window: &mut Window) {
        window.set_title(&self.title());
        self.follow_includes();
        let heat = self.profile().filter(|_| self.timing).and_then(|profile| profile.heat(self.path.as_deref()?, self.known));
        let values = self.profile().filter(|_| !self.timing).and_then(|profile| Some(profile.values(self.path.as_deref()?, self.known))).unwrap_or_default();
        let bounds = window.canvas.bounds();
        let (columns, rows) = self.view(bounds);
        let gutter = self.gutter();
        let (walked, here) = (self.walked(), self.here());
        let full = bounds;
        // O texto acaba onde começa a coluna com os registos.
        let bounds = Rect { w: bounds.w - if walked.is_some() { walker::WIDTH } else { 0 }, ..bounds };
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(full, theme::PAPER);
            let cursor = self.editor.cursor();
            let selection = self.editor.selection();
            let mistake = self.checker.mistake();
            let program = self.path.as_deref().filter(|path| editor::is_program(path));
            for (index, line) in self.editor.lines().iter().enumerate().skip(self.editor.top).take(rows) {
                let y = TOOLBAR + 4 + (index - self.editor.top) as i32 * LINE;
                if index == cursor.line {
                    canvas.fill(Rect::new(0, y, bounds.w, LINE), 0x1b1e2a);
                }
                if let Some((heat, time)) = heat.as_ref().and_then(|heat| Some((heat, heat.lines.iter().find(|(line, _)| *line == index)?.1))) {
                    // Quanto mais demora, mais a linha aquece.
                    let share = heat.percent(time) as i32;
                    canvas.rounded(Rect::new(gutter - 4, y, bounds.w - gutter - 8, LINE), 4, 0xf76b15, (20 + share * 2).min(150) as u32);
                    let label = alloc::format!("{share}%");
                    let style = Style::new(16, theme::WARNING);
                    canvas.text(&mut glyphs, bounds.w - 18 - style.width(&label), y + 1, &label, style);
                }
                let is_wrong = mistake.is_some_and(|mistake| mistake.line == Some(index)) || self.failure.as_ref().is_some_and(|(line, _)| *line == index);
                if is_wrong {
                    canvas.fill(Rect::new(0, y, bounds.w, LINE), 0x3a1f2b);
                    canvas.fill(Rect::new(0, y, 4, LINE), theme::BAD);
                }
                if here == Some(index) {
                    canvas.fill(Rect::new(0, y, bounds.w, LINE), HERE);
                    canvas.fill(Rect::new(0, y, 4, LINE), theme::GOOD);
                }
                let is_stop = self.is_program() && self.stops.contains(&index);
                if is_stop {
                    canvas.rounded(Rect::new(5, y + 1, gutter - 14, LINE - 2), 5, STOP, 255);
                }
                let number = Style::new(16, if is_stop { theme::TEXT } else if is_wrong { theme::BAD } else if index == cursor.line { theme::TEXT } else { 0x555b72 });
                let label = (index + 1).to_string();
                canvas.text(&mut glyphs, gutter - 14 - number.width(&label), y + 1, &label, number);
                let x = |column: usize| gutter + (column as i32 - self.editor.left as i32) * LETTER;
                if let Some((from, to)) = selection.filter(|(from, to)| from.line <= index && index <= to.line) {
                    // Uma linha selecionada até ao fim mostra um bocadinho a mais.
                    let end = if index == to.line { x(to.column) } else { x(line.chars().count()) + 5 };
                    let start = if index == from.line { x(from.column) } else { gutter };
                    canvas.fill(Rect::new(start.max(gutter), y, end - start.max(gutter), LINE), 0x3f3a78);
                }
                let is_vibe = program.is_some_and(|path| path.ends_with(".vibe"));
                let mut colors = literal::literals(line);
                colors.retain(|literal| is_vibe && literal.color.is_some());
                for color in &colors {
                    let start = x(color.from).max(gutter);
                    canvas.rounded(Rect::new(start, y + LINE - 3, x(color.to) - start, 3), 1, color.color.unwrap_or(0), 255);
                }
                let inks = program.map_or_else(alloc::vec::Vec::new, |path| editor::inks(path, line));
                for (column, letter) in line.chars().enumerate().skip(self.editor.left).take(columns) {
                    let (letter, replaced) = editor::shown(letter);
                    let ink = if replaced { 0x3d4359 } else { ink_color(inks.get(column).copied().unwrap_or(Ink::Plain)) };
                    canvas.text(&mut glyphs, x(column), y + 1, letter.encode_utf8(&mut [0; 4]), Style::new(16, ink));
                }
                if let Some((_, value)) = values.iter().find(|(line, _)| *line == index).filter(|(_, value)| colors.is_empty() && !line.ends_with(value.as_str())) {
                    let start = x(line.chars().count() + 2).max(gutter);
                    let room = ((bounds.w - 14 - start) / LETTER).max(0) as usize;
                    let value: String = "→ ".chars().chain(value.chars()).take(room).map(|letter| editor::shown(letter).0).collect();
                    canvas.text(&mut glyphs, start, y + 1, &value, Style::new(16, VALUE));
                }
            }
            let visible = cursor.line >= self.editor.top && cursor.line < self.editor.top + rows && cursor.column >= self.editor.left;
            if visible && self.asking.is_none() {
                let x = gutter + (cursor.column - self.editor.left) as i32 * LETTER;
                canvas.fill(Rect::new(x - 1, TOOLBAR + 4 + (cursor.line - self.editor.top) as i32 * LINE, 2, LINE), 0xa99cff);
            }
            draw_scroll_bar(canvas, bounds.w, self.editor.top, rows, self.editor.lines().len());
            if let Some(profile) = &walked {
                let stopped = profile.session.stopped();
                let place = match stopped.as_ref().and_then(|stopped| profile.place(stopped.line)) {
                    _ if !self.is_same(profile) => "Este é o de antes de mudares.".to_string(),
                    None => "A correr...".to_string(),
                    Some((path, line)) if self.path.as_deref() == Some(path) => match stopped.as_ref().map_or("", |stopped| &stopped.function) {
                        "" => alloc::format!("Vai fazer a linha {}", line + 1),
                        function => alloc::format!("Linha {}, em {function}", line + 1),
                    },
                    Some((path, line)) => alloc::format!("Linha {} de {}", line + 1, path.rsplit('/').next().unwrap_or(path)),
                };
                walker::draw(canvas, &mut glyphs, stopped.as_ref(), &place, &registers::aliases(self.editor.lines()));
            }
            draw_toolbar(canvas, &mut glyphs, self.buttons());
            if visible && !self.suggestions.is_empty() {
                let start = cursor.column - self.prefix();
                let x = gutter + (start as i32 - self.editor.left as i32) * LETTER;
                draw_suggestions(canvas, &mut glyphs, &self.suggestions, self.chosen, x, TOOLBAR + 4 + (cursor.line - self.editor.top) as i32 * LINE);
            }
            if let Some(knob) = &mut self.knob {
                let x = gutter + (knob.column() as i32 - self.editor.left as i32) * LETTER;
                let limits = Rect::new(8, TOOLBAR + 4, bounds.w - 16, bounds.h - TOOLBAR - STATUS - 8);
                knob.draw(canvas, x, TOOLBAR + 4 + (knob.line as i32 - self.editor.top as i32) * LINE, LINE, limits);
            }
            let reminder = self.is_vibe().then(|| completion::enclosing(self.editor.lines(), cursor.line, cursor.column)).flatten();
            // Com o programa parado, interessa a linha que ele vai fazer.
            let explained = self.is_assembly().then(|| assembly::explain(self.program(), here.unwrap_or(cursor.line))).flatten();
            let place = alloc::format!("linha {}, coluna {}", cursor.line + 1, cursor.column + 1);
            match (&self.asking, &self.message) {
                (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => {
                    draw_status(canvas, &mut glyphs, text, &place, if *bad { theme::WARNING } else { theme::GOOD });
                }
                (None, None) if mistake.is_some_and(|mistake| !mistake.text.is_empty()) => {
                    let text = mistake.map_or_else(String::new, |mistake| match mistake.line {
                        // Quem está a meio de uma função quer saber o que falta escrever.
                        Some(line) if reminder.is_some() => {
                            alloc::format!("{}   linha {}: {}", reminder.as_deref().unwrap_or_default(), line + 1, mistake.text)
                        }
                        Some(line) => alloc::format!("Linha {}: {}", line + 1, mistake.text),
                        None => mistake.text.clone(),
                    });
                    draw_status(canvas, &mut glyphs, &text, &place, theme::BAD);
                }
                (None, None) if self.failure.is_some() => {
                    let text = self.failure.as_ref().map_or_else(String::new, |(line, reason)| alloc::format!("Parou na linha {}: {reason}", line + 1));
                    draw_status(canvas, &mut glyphs, &text, &place, theme::BAD);
                }
                (None, None) if self.timing => {
                    let seconds = |time: u64| alloc::format!("{},{} s", time / 1000, time / 100 % 10);
                    let text = heat.as_ref().map_or_else(
                        || "Ctrl+R corre o programa e mostra onde ele gasta o tempo.".to_string(),
                        |heat| alloc::format!("A trabalhar {} em {}. Ctrl+T esconde.", seconds(heat.busy), seconds(heat.elapsed)),
                    );
                    draw_status(canvas, &mut glyphs, &text, &place, theme::WARNING);
                }
                (None, None) if reminder.is_some() || explained.is_some() => {
                    draw_status(canvas, &mut glyphs, reminder.or(explained).as_deref().unwrap_or_default(), &place, theme::ACCENT);
                }
                (None, None) => {
                    let name = self.path.as_deref().unwrap_or("Ainda não tem nome. Ctrl+S guarda.");
                    draw_status(canvas, &mut glyphs, name, &place, theme::DIM);
                }
            }
        }
        window.show();
    }

    fn is_vibe(&self) -> bool {
        self.path.as_deref().is_some_and(|path| path.ends_with(".vibe"))
    }

    fn is_assembly(&self) -> bool {
        self.path.as_deref().is_some_and(assembly::is_assembly)
    }

    fn program(&self) -> assembly::Program<'_> {
        assembly::Program { lines: self.editor.lines(), included: &self.included.1 }
    }

    /// As linhas de outro ficheiro, a contar da pasta deste. Nenhuma, se não existir.
    fn lines_of(&self, other: &str) -> (String, Vec<String>) {
        let folder = self.path.as_deref().and_then(|path| path.rsplit_once('/')).map_or("", |(folder, _)| folder);
        let path = crate::fs::clean(&if other.starts_with('/') { other.to_string() } else { alloc::format!("{folder}/{other}") });
        let text = files::with(|fs| fs.read(&path)).map(|data| String::from_utf8_lossy(&data).into_owned()).unwrap_or_default();
        (path, text.lines().map(String::from).collect())
    }

    /// Lê os ficheiros que este junta, se já não forem os mesmos.
    fn follow_includes(&mut self) {
        let names = if self.is_assembly() { assembly::includes(self.editor.lines()) } else { Vec::new() };
        if names != self.included.0 {
            let lines = names.iter().flat_map(|name| self.lines_of(name).1).collect();
            self.included = (names, lines);
        }
    }

    /// Quantas letras já tem a palavra que se está a escrever.
    fn prefix(&self) -> usize {
        let Place { line, column } = self.editor.cursor();
        let line = &self.editor.lines()[line];
        if self.is_assembly() { assembly::prefix(line, column) } else { completion::prefix(line, column) }
    }

    /// As teclas que servem para escolher uma sugestão. Falso se não era nenhuma.
    fn choose(&mut self, key: Key) -> bool {
        let count = self.suggestions.len();
        match key {
            _ if count == 0 => return false,
            Key::Down => self.chosen = (self.chosen + 1) % count,
            Key::Up => self.chosen = (self.chosen + count - 1) % count,
            Key::Escape => self.suggestions.clear(),
            Key::Tab => {
                let Place { line, column } = self.editor.cursor();
                let start = column - self.prefix();
                self.editor.point(line, start, false);
                self.editor.point(line, column, true);
                let word = self.suggestions.swap_remove(self.chosen).word;
                self.editor.insert(&word);
                self.suggestions.clear();
            }
            _ => return false,
        }
        true
    }

    fn ask(&mut self, asking: Asking) {
        let field = match asking {
            Asking::SaveAs => Field::new("Guardar como", self.path.as_deref().unwrap_or("/")),
            Asking::Find => {
                // O que está selecionado é um bom palpite.
                let selected = self.editor.selected().filter(|text| !text.contains('\n'));
                Field::new("Procurar", selected.as_deref().unwrap_or(&self.wanted))
            }
            Asking::GoToLine => Field::new("Ir para linha", ""),
        };
        self.asking = Some((asking, field));
    }

    fn save(&mut self) {
        let Some(path) = self.path.clone() else { return self.ask(Asking::SaveAs) };
        let text = self.editor.text();
        let known = self.known;
        let sure = core::mem::take(&mut self.warned);
        match store(&path, text.as_bytes(), known, sure) {
            Ok(Some(node)) => {
                self.known = Some(node);
                self.editor.mark_saved();
                // Quem tem uma janela aberta apanha a mudança a meio.
                let live = self.is_vibe() && self.checker.mistake().is_none() && profile::of(&path).is_some_and(|profile| profile.is_running());
                self.say(if live { "Guardado. O programa a correr muda já." } else { "Guardado." });
            }
            Ok(None) => {
                self.warned = true;
                let what = if known.is_some() { "O ficheiro mudou entretanto." } else { "Já existe um ficheiro com esse nome." };
                self.complain(&alloc::format!("{what} Ctrl+S outra vez grava por cima."));
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    fn preview(&mut self) {
        let Some(path) = self.path.clone() else {
            return self.complain("Guarda primeiro o ficheiro dentro do projeto.");
        };
        let page = if is_html(&path) {
            path
        } else {
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            let page = alloc::format!("{folder}/index.html");
            if !files::with(|fs| fs.stat(&page)).is_ok_and(|node| node.kind == crate::fs::Kind::File) {
                return self.complain("Abre uma página HTML ou põe um index.html ao lado deste ficheiro.");
            }
            page
        };
        if self.editor.is_changed() {
            self.save();
            if self.editor.is_changed() {
                return;
            }
        }
        super::preview_html(&page);
    }

    /// Guarda e corre, para se ver sempre o que está escrito. Com `hold`, para logo no princípio.
    fn run(&mut self, hold: bool) {
        if !self.is_program() {
            return self.complain("Só corro programas guardados com um nome acabado em .vibe, .s ou .py.");
        }
        if let Some((profile, _)) = self.stopped() {
            if self.is_same(&profile) {
                return profile.session.order(Order::Continue);
            }
            // Ficou parado a meio e já não é este.
            scheduler::kill(profile.session.task);
        }
        if self.editor.is_changed() {
            self.save();
        }
        if self.editor.is_changed() {
            return;
        }
        // Com um erro à vista, mais vale ir ter com ele do que abrir um terminal.
        for _ in 0..200 {
            self.check();
            if self.checker.is_done() {
                break;
            }
            self.checker.hurry();
            scheduler::sleep_ms(10);
        }
        if self.go_to_mistake() {
            // Em vez de "Guardado", vê-se o que está mal.
            self.message = None;
            return;
        }
        self.tell_stops(hold);
        if let Some(path) = self.path.as_deref() {
            self.launched = clock::milliseconds() + START;
            super::run_program(path);
        }
    }

    fn check(&mut self) {
        let editor = &self.editor;
        self.checker.follow(self.path.as_deref(), editor.revision(), || editor.text());
    }

    /// Põe o cursor na linha do erro. Falso se não houver nenhum neste ficheiro.
    fn go_to_mistake(&mut self) -> bool {
        let Some(line) = self.checker.mistake().and_then(|mistake| mistake.line) else { return false };
        let column = self.editor.lines().get(line).map_or(0, |line| line.chars().take_while(|letter| *letter == ' ').count());
        self.editor.point(line, column, false);
        true
    }

    /// Vai ter com o sítio onde se escreveu o que está debaixo do cursor.
    fn go_to_definition(&mut self) {
        let here = self.editor.cursor();
        let find = if self.is_assembly() { assembly::definition } else { completion::definition };
        let (name, others) = match find(self.editor.lines(), here.line, here.column) {
            Some(Definition::Here(line, column)) => {
                self.trail.push(here);
                return self.editor.point(line, column, false);
            }
            Some(Definition::Elsewhere(name, others)) => (name, others),
            None => return self.complain("Põe o cursor em cima de um nome."),
        };
        let find = if self.is_assembly() { assembly::find_name } else { completion::find_global };
        for other in others {
            let (path, lines) = self.lines_of(&other);
            if let Some((line, _)) = find(&lines, &name) {
                return super::start(super::EDITOR, Some(&alloc::format!("{path}\n{line}")));
            }
        }
        let own = completion::FUNCTIONS.iter().find(|(other, _)| *other == name && !self.is_assembly());
        let known = own.map(|(name, usage)| alloc::format!("{name}{usage} já vem com a linguagem."));
        self.message = Some(match known.or_else(|| assembly::built_in(&name).filter(|_| self.is_assembly())) {
            Some(known) => (known, false),
            None => (alloc::format!("Não encontrei onde se escreveu {name}."), true),
        });
    }

    fn find(&mut self) {
        if !self.editor.find(&self.wanted) {
            self.complain("Não encontrei.");
        } else {
            self.message = Some(("Ctrl+G procura o seguinte.".to_string(), false));
        }
    }

    fn answered(&mut self, asking: Asking, text: String) {
        match asking {
            Asking::SaveAs => {
                let path = crate::fs::clean(&text);
                if self.path.as_deref() != Some(&path) {
                    (self.path, self.known) = (Some(path), None);
                }
                self.save();
            }
            Asking::Find => {
                self.wanted = text;
                self.find();
            }
            Asking::GoToLine => {
                let Some(number) = text.trim().parse::<usize>().ok().filter(|number| *number > 0) else {
                    return self.complain("Número de linha inválido.");
                };
                let count = self.editor.lines().len();
                if number > count {
                    return self.complain(&alloc::format!("O ficheiro tem apenas {count} linhas."));
                }
                self.editor.point(number - 1, 0, false);
                self.say(&alloc::format!("Linha {number}."));
            }
        }
    }

    fn key(&mut self, key: Key, shift: bool, rows: usize) {
        if let Some((asking, mut field)) = self.asking.take() {
            match field.press(key) {
                Answer::Waiting => self.asking = Some((asking, field)),
                Answer::Done(text) => self.answered(asking, text),
                Answer::GivenUp => {}
            }
            return;
        }
        self.message = None;
        self.knob = None;
        if self.choose(key) {
            return;
        }
        self.suggestions.clear();
        match key {
            Key::Ctrl('s') if shift => self.ask(Asking::SaveAs),
            Key::Ctrl('s') => self.save(),
            Key::Ctrl('f') => self.ask(Asking::Find),
            Key::Ctrl('j') => self.ask(Asking::GoToLine),
            Key::Ctrl('g') => self.find(),
            Key::Ctrl('r') if shift || self.path.as_deref().is_some_and(is_html) => self.preview(),
            Key::Ctrl('r') => self.run(false),
            Key::Ctrl('p') => self.step(if shift { Order::Over } else { Order::Step }),
            Key::Ctrl('l') if self.is_program() => self.toggle_stop(self.editor.cursor().line),
            Key::Ctrl('k') => self.walk(Button::Until),
            Key::Ctrl('e') => drop(self.go_to_mistake()),
            Key::Ctrl('b') if shift => {
                if let Some(place) = self.trail.pop() {
                    self.editor.point(place.line, place.column, false);
                }
            }
            Key::Ctrl('b') => self.go_to_definition(),
            Key::Ctrl('i') => self.tidy(),
            Key::Ctrl('t') => self.timing = !self.timing,
            Key::Ctrl('n') => super::launch(super::EDITOR),
            key => {
                self.warned = false;
                let (before, count) = (self.editor.cursor().line, self.editor.lines().len());
                self.editor.press(key, shift, rows, &mut clipboard::open());
                self.move_stops(before, count);
                // Só se sugere enquanto se escreve: andar pelo texto não mostra nada.
                if matches!(key, Key::Char(_) | Key::Backspace) {
                    let Place { line, column } = self.editor.cursor();
                    self.chosen = 0;
                    if self.is_vibe() {
                        self.suggestions = completion::suggest(self.editor.lines(), line, column);
                    } else if self.is_assembly() {
                        self.suggestions = assembly::suggest(self.program(), line, column);
                    }
                }
            }
        }
    }

    /// As linhas onde se para seguem o texto, quando se escreve ou apaga por cima delas.
    fn move_stops(&mut self, before: usize, count: usize) {
        let change = self.editor.lines().len() as isize - count as isize;
        if change != 0 {
            let first = before.min(self.editor.cursor().line);
            let moved = self.stops.iter().map(|stop| if *stop > first { stop.saturating_add_signed(change).max(first) } else { *stop });
            self.stops = moved.collect();
            self.stops.dedup();
        }
    }

    /// Arruma os espaços do programa. O cursor fica na mesma linha, mesmo que ela suba.
    fn tidy(&mut self) {
        if !self.is_vibe() {
            return self.complain("Só sei arrumar programas .vibe.");
        }
        let old = self.editor.text();
        let Some(new) = tidy::tidy(&old) else { return self.complain("Há aspas por fechar: arranja isso primeiro.") };
        if new == old {
            return self.say("Já está arrumado.");
        }
        let cursor = self.editor.cursor();
        // As linhas vazias podem desaparecer; as outras ficam pela mesma ordem.
        let full = |line: &&String| !line.trim().is_empty();
        let before = self.editor.lines()[..cursor.line].iter().filter(full).count();
        self.editor.replace_all(&new);
        let line = self.editor.lines().iter().enumerate().filter(|(_, line)| full(line)).nth(before).map_or(0, |(index, _)| index);
        self.editor.point(line, cursor.column, false);
        self.say("Arrumado. Ctrl+Z volta atrás.");
    }

    fn button(&mut self, label: &str, rows: usize) {
        self.asking = None;
        self.suggestions.clear();
        match label {
            "Pré-visualizar" => self.preview(),
            "Correr" => self.key(Key::Ctrl('r'), false, rows),
            "Novo" => self.key(Key::Ctrl('n'), false, rows),
            "Guardar" => self.key(Key::Ctrl('s'), false, rows),
            "Guardar como" => self.key(Key::Ctrl('s'), true, rows),
            "Desfazer" => self.key(Key::Ctrl('z'), false, rows),
            "Refazer" => self.key(Key::Ctrl('y'), false, rows),
            "Uma linha" => self.key(Key::Ctrl('p'), false, rows),
            "Tempo" => self.key(Key::Ctrl('t'), false, rows),
            _ => self.key(Key::Ctrl('f'), false, rows),
        }
    }

    /// Pega no que está ao pé do número. Falso se não se carregou lá.
    fn hold(&mut self, x: i32, y: i32) -> bool {
        let Some(knob) = self.knob.as_mut().filter(|knob| knob.contains(x, y)) else { return false };
        let change = knob.press(x, y);
        // Só se guarda sozinho o que já estava guardado: o resto pode estar a meio.
        self.live = self.profile().filter(|profile| profile.is_running()).map(|_| 0);
        self.change(change);
        true
    }

    /// O que muda o número debaixo deste ponto da janela, se lá houver um.
    fn number(&self, x: i32, y: i32) -> Option<Knob> {
        let place = self.place(x - LETTER / 2, y);
        Knob::at(place.line, self.editor.lines().get(place.line)?, place.column)
    }

    fn change(&mut self, change: Option<Change>) {
        let (Some(change), Some(knob)) = (change, &self.knob) else { return };
        self.message = None;
        self.editor.adjust(knob.line, change.from, change.to, &change.text, change.again);
        if self.live.is_some_and(|last| clock::milliseconds() - last > PULL) {
            self.show_live();
        }
    }

    fn show_live(&mut self) {
        self.live = Some(clock::milliseconds());
        if self.editor.is_changed() {
            self.save();
        }
    }

    fn let_go(&mut self) {
        if let Some(knob) = &mut self.knob {
            knob.release();
        }
        if self.live.is_some() {
            self.show_live();
            self.live = None;
        }
    }

    /// O sítio do texto debaixo deste ponto da janela.
    fn place(&self, x: i32, y: i32) -> Place {
        let line = (y - TOOLBAR - 4).div_euclid(LINE) as isize;
        let column = (x - self.gutter() + LETTER / 2).div_euclid(LETTER) as isize;
        Place { line: self.editor.top.saturating_add_signed(line), column: self.editor.left.saturating_add_signed(column) }
    }
}

/// As sugestões, por baixo da palavra que se escreve ou, se não couberem, por cima.
fn draw_suggestions(canvas: &mut Canvas, glyphs: &mut Glyphs, suggestions: &[Suggestion], chosen: usize, x: i32, line: i32) {
    let bounds = canvas.bounds();
    let letters = |suggestion: &Suggestion| (suggestion.word.chars().count() + suggestion.usage.chars().count()) as i32;
    let width = (suggestions.iter().map(letters).max().unwrap_or(0) * LETTER + 24).min(bounds.w - 16);
    let height = suggestions.len() as i32 * (LINE + 3) + 8;
    let below = line + LINE + 2;
    let y = if below + height < bounds.h - STATUS { below } else { line - height - 2 };
    let area = Rect::new((x - 12).clamp(8, (bounds.w - width - 8).max(8)), y, width, height);
    canvas.shadow(area, 10, 110);
    canvas.rounded(area, 8, theme::PANEL, 255);
    for (index, suggestion) in suggestions.iter().enumerate() {
        let row = Rect::new(area.x + 4, area.y + 4 + index as i32 * (LINE + 3), width - 8, LINE + 3);
        if index == chosen {
            canvas.rounded(row, 5, 0x4a4680, 255);
        }
        let end = canvas.text(glyphs, row.x + 8, row.y + 2, &suggestion.word, Style::new(16, theme::TEXT));
        let room = ((area.right() - end - 8) / LETTER).max(0) as usize;
        let usage: String = suggestion.usage.chars().take(room).collect();
        canvas.text(glyphs, end, row.y + 2, &usage, Style::new(16, theme::DIM));
    }
}

/// Uma barra fina à direita, com o tamanho e o sítio da parte que se vê.
pub fn draw_scroll_bar(canvas: &mut Canvas, right: i32, top: usize, rows: usize, total: usize) {
    if total <= rows {
        return;
    }
    let track = canvas.bounds().h - TOOLBAR - STATUS - 8;
    let height = (track * rows as i32 / total as i32).max(24);
    let y = (track - height) * top.min(total - rows) as i32 / (total - rows) as i32;
    canvas.rounded(Rect::new(right - 8, TOOLBAR + 4 + y, 4, height), 2, 0x555b72, 255);
}

pub extern "C" fn run(argument: usize) {
    let mut state = State::new(take_path(argument));
    let Some(mut window) = Window::open(&state.title(), 760, 520) else { return };
    state.window = window.id();
    let mut clicks = Clicks::default();
    loop {
        state.check();
        state.glance();
        let arrived = state.arrive();
        let (columns, rows) = state.view(window.canvas.bounds());
        if arrived {
            state.editor.follow(columns, rows);
        }
        state.draw(&mut window);
        let (program, seen) = (state.running(), state.seen);
        let has_changed = || program.as_ref().is_some_and(|profile| profile.session.changes() != seen);
        match window.wait_unless(state.pause(), has_changed) {
            // Só passou o tempo: pode já haver resposta sobre o programa.
            None => continue,
            Some(Event::Close) => {
                if !state.editor.is_changed() || state.closing {
                    debug::forget(state.window);
                    if let Some((profile, _)) = state.stopped() {
                        // Já ninguém lhe pode dizer para seguir.
                        scheduler::kill(profile.session.task);
                    }
                    return;
                }
                window.stay_open();
                state.closing = true;
                state.complain("Há coisas por guardar. Ctrl+S guarda; fechar outra vez deita-as fora.");
                continue;
            }
            Some(Event::Key(key, shift)) => {
                state.key(key, shift, rows);
                state.editor.follow(columns, rows);
            }
            Some(Event::Menu(x, y)) if state.is_vibe() => {
                let key = |key| Event::Key(Key::Ctrl(key), false);
                let own = [("Correr", key('r')), ("Andar uma linha", key('p')), ("Correr até ao cursor", key('k')), ("Parar sempre nesta linha", key('l')), ("Ver o tempo", key('t')), ("", Event::Chosen("")), ("Arrumar o código", key('i')), ("Ir ter com este nome", key('b')), ("Ir para linha", Event::Chosen("Ir para linha")), ("", Event::Chosen(""))];
                window.menu(x, y, &[&own[..], &desktop::TEXT_MENU].concat());
            }
            Some(Event::Chosen("Ir para linha")) => state.ask(Asking::GoToLine),
            Some(Event::Menu(x, y)) => {
                let key = |key| Event::Key(Key::Ctrl(key), false);
                let run = ("Correr", key('r'));
                let line = ("", Event::Chosen(""));
                let line_menu = ("Ir para linha", Event::Chosen("Ir para linha"));
                let plain = [line_menu];
                let walk = [run, ("Andar uma linha", key('p')), ("Correr até ao cursor", key('k')), ("Parar sempre nesta linha", key('l')), ("Ver o tempo", key('t')), line, line_menu];
                window.menu(x, y, &[if state.is_program() { &walk[..] } else { &plain[..] }, &desktop::TEXT_MENU].concat());
            }
            Some(Event::Press(x, y)) if state.hold(x, y) => {}
            Some(Event::Drag(x, y)) if state.knob.as_ref().is_some_and(Knob::is_held) => {
                let change = state.knob.as_mut().and_then(|knob| knob.drag(x, y));
                state.change(change);
            }
            Some(Event::Release(..)) => state.let_go(),
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                state.knob = None;
                if let Some(label) = toolbar_hit(state.buttons(), x, y) {
                    state.button(label, rows);
                    state.editor.follow(columns, rows);
                }
            }
            Some(Event::Press(x, y)) if state.panel(window.canvas.bounds(), x, y).is_some() => {
                if let Some(button) = state.panel(window.canvas.bounds(), x, y).flatten() {
                    state.walk(button);
                }
            }
            // Os números das linhas.
            Some(Event::Press(x, y)) if y < window.canvas.bounds().h - STATUS && x < state.gutter() - 8 && state.is_program() => {
                let line = state.place(x, y).line;
                if line < state.editor.lines().len() {
                    state.toggle_stop(line);
                }
            }
            Some(Event::Press(x, y)) if y < window.canvas.bounds().h - STATUS => {
                let place = state.place(x, y);
                state.suggestions.clear();
                state.editor.point(place.line, place.column, false);
                state.knob = None;
                if clicks.is_double(x, y) {
                    state.editor.select_word();
                } else if state.is_vibe() {
                    state.knob = state.number(x, y);
                }
            }
            // Um clique no erro leva até ele.
            Some(Event::Press(..)) => {
                state.go_to_mistake();
                state.editor.follow(columns, rows);
            }
            Some(Event::Drag(x, y)) if y >= TOOLBAR => {
                let place = state.place(x, y);
                if place != state.editor.cursor() {
                    state.knob = None;
                }
                state.editor.point(place.line, place.column, true);
                state.editor.follow(columns, rows);
            }
            Some(Event::Wheel(steps)) => {
                state.knob = None;
                state.editor.scroll(steps as isize * -3);
            }
            Some(Event::Resized) => {
                let (columns, rows) = state.view(window.canvas.bounds());
                state.editor.follow(columns, rows);
                continue;
            }
            _ => {}
        }
        state.closing = false;
    }
}
