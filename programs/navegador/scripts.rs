//! Os programas que as páginas trazem: quando correm, e o que o navegador faz do que eles
//! pedem.

use alloc::collections::VecDeque;
use core::cell::{Cell, RefCell};

use super::css::moves::Told;
use super::dom::{self, Wish, World};
use super::js::machine::Machine;
use super::js::value::{Answer, Ref, Value as Thing};
use super::transfers;
use super::workers::{self, Letter};
use super::*;

/// A pilha que tem de sobrar para o que se faz fora dos programas da página.
const SPARE_STACK: usize = 96 << 10;
/// Um programa pode estar tanto tempo seguido a correr antes de se olhar para a janela.
const PATIENCE: u64 = 1500;
/// Quanto tempo se dá aos temporizadores antes de ver se há mais que fazer, em milésimos.
const TURN: u64 = 12;
/// O que um site quer guardar espera isto antes de ir para o disco.
const SAVE_AFTER: u64 = 1_000;

pub struct Script {
    pub machine: Machine,
    pub bridge: Ref,
    /// Quando toca o próximo temporizador.
    pub due: Option<u64>,
    /// O que ainda falta para a página estar pronta, por ordem.
    pub tasks: VecDeque<Task>,
    /// Os pedidos de dados.
    pub hub: transfers::Hub,
    pub is_complete: bool,
    /// O que os programas já sabem do que a pessoa fez.
    seen: (i32, i32, i32),
    /// Os programas ao lado que esta página criou.
    pub crew: workers::Crew,
    /// Se esta máquina é ela um deles.
    pub beside: Option<Box<workers::Beside>>,
}

pub enum Task {
    /// Um `<script>`.
    Program(usize),
    Stage(&'static str),
    Import { name: String, from: String, promise: Ref },
    /// Chegou a folha de estilo que este nó pedia.
    Sheet(usize, bool),
    PreloadStyle(usize, Place),
    /// Arrancar um programa ao lado.
    Boot { is_module: bool, source: Option<String> },
    /// Um recado de outra máquina.
    Letter { from: f64, letter: Letter },
}

impl Script {
    /// A máquina de um programa que corre ao lado: não tem fases de página para passar.
    pub fn beside(machine: Machine, bridge: Ref, beside: Box<workers::Beside>) -> Self {
        Script { machine, bridge, due: None, tasks: VecDeque::new(), hub: Default::default(), is_complete: true, seen: (0, 0, 0), crew: Default::default(), beside: Some(beside) }
    }
}

/// Para onde um programa quer ir. Quem não conta como passo novo toma o lugar da página.
pub struct Trip {
    pub place: Place,
    pub form: Option<String>,
    pub fragment: String,
    pub is_new: bool,
}

/// O que se passa na janela enquanto um programa não a larga. Só há um fio de execução.
struct Meanwhile {
    since: Cell<u64>,
    asked: Cell<u64>,
    events: RefCell<VecDeque<system::Event>>,
    /// O tamanho da janela.
    size: Cell<(i32, i32)>,
}

unsafe impl Sync for Meanwhile {}

static MEANWHILE: Meanwhile = Meanwhile { since: Cell::new(0), asked: Cell::new(0), events: RefCell::new(VecDeque::new()), size: Cell::new((0, 0)) };

/// A máquina pergunta isto de vez em quando: é para parar?
pub fn is_enough() -> bool {
    speakers::feed();
    let now = system::time();
    if now < MEANWHILE.since.get() + PATIENCE || now < MEANWHILE.asked.get() + 100 {
        return false;
    }
    if MEANWHILE.asked.replace(now) == 0 {
        let (width, height) = MEANWHILE.size.get();
        let window = Window { width, height };
        draw_status(&window, "Os programas desta página estão a demorar. Escape para os parar.");
        window.show();
    }
    while let Some(event) = system::next_event(0) {
        let is_end = event.0 == abi::EVENT_CLOSE;
        if is_end || event.0 == abi::EVENT_KEY && event.1 as u32 == abi::KEY_ESCAPE {
            if is_end {
                keep_event(event);
            }
            return true;
        }
        keep_event(event);
    }
    false
}

pub fn keep_event(event: system::Event) {
    MEANWHILE.events.borrow_mut().push_back(event);
}

/// O que ficou por tratar enquanto um programa corria ou um pedido não vinha.
pub fn missed_event() -> Option<system::Event> {
    MEANWHILE.events.borrow_mut().pop_front()
}

/// Os milésimos desde 1970. O relógio da máquina só dá segundos certos; o resto conta-se
/// desde que se ligou.
pub fn clock() -> f64 {
    struct Start(Cell<u64>);
    unsafe impl Sync for Start {}
    static START: Start = Start(Cell::new(0));
    if START.0.get() == 0 {
        START.0.set(system::date() * 1000 - system::time());
    }
    (START.0.get() + system::time()) as f64
}

/// Um nome de tecla como as páginas os conhecem, e se vai com o Ctrl.
fn name_of(key: Key) -> Option<(String, bool)> {
    let name = match key {
        Key::Char(letter) => return Some((letter.to_string(), false)),
        // O Ctrl+Backspace chega como Ctrl+W (`keyboard.rs`).
        Key::Ctrl('w') => return Some((String::from("Backspace"), true)),
        Key::Ctrl(letter) => return Some((letter.to_string(), true)),
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Escape => "Escape",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    Some((name.to_string(), false))
}

/// Os ficheiros do disco também precisam de um endereço inteiro.
fn full(address: &str) -> String {
    if address.starts_with('/') { format!("file://{address}") } else { address.to_string() }
}

/// Num endereço, os espaços e os acentos vêm escritos como `%20`. Num ficheiro, não.
fn plain(path: &str) -> String {
    let (mut bytes, mut rest) = (Vec::new(), path.as_bytes());
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'%').and_then(|code| u8::from_str_radix(core::str::from_utf8(code).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8(bytes).unwrap_or_else(|_| path.to_string())
}

pub fn place_of(address: &str) -> Option<Place> {
    match address.strip_prefix("file://") {
        Some(path) => Some(Place::File(plain(path.split(['#', '?']).next().unwrap_or("/")))),
        None => Url::parse(address).filter(|_| address.contains("://")).map(Place::Web),
    }
}

/// De quem é o que uma página guarda. As páginas do disco não partilham nada com ninguém.
pub fn origin(place: &Place) -> String {
    match place {
        Place::Web(url) => {
            let whole = url.show();
            whole[..whole.len() - url.path.len()].to_string()
        }
        Place::File(path) => path.clone(),
        Place::Data(link) => link.clone(),
        Place::Home | Place::Internal(_) | Place::Vibe(_) => String::new(),
    }
}

/// Há aqui alguma coisa para correr? Os leitores de som também são um programa, nosso, e quem
/// abre as janelas da página também.
fn has_programs(document: &Document) -> bool {
    document.nodes.iter().any(|node| matches!(&node.name[..], "script" | "audio") || node.attributes.iter().any(|(name, value)| name == "contenteditable" || name.starts_with("on") || matches!(&name[..], "popovertarget" | "commandfor") || name.ends_with("method") && value == "dialog" || value.starts_with("javascript:")))
}

impl Browser {
    /// Troca a página com a que os programas têm: antes de eles correrem e depois.
    fn lend(&mut self, world: &mut World) {
        use core::mem::swap;
        let page = &mut self.page;
        swap(&mut page.document, &mut world.document);
        swap(&mut page.values, &mut world.values);
        swap(&mut page.sizes, &mut world.sizes);
        swap(&mut page.layout, &mut world.layout);
        swap(&mut page.styles, &mut world.styles);
        swap(&mut page.scroll, &mut world.scroll);
        swap(&mut page.easels, &mut world.easels);
        swap(&mut page.lent, &mut world.lent);
        swap(&mut page.marked, &mut world.marked);
        // Uma página fechada numa caixa de areia não tem cookies nem o que o site guardou.
        if !page.is_opaque {
            swap(&mut self.session.cookies, &mut world.cookies);
            swap(self.stored.entry(origin(&page.place)).or_default(), &mut world.stored);
            swap(self.databases.entry(origin(&page.place)).or_default(), &mut world.databases);
        }
    }

    /// O que este site guardou das outras vezes.
    fn recall(&mut self) {
        let site = origin(&self.page.place);
        if !self.stored.contains_key(&site) {
            let known = saved::file(&site).and_then(|path| system::read_file(&path).ok()).and_then(|data| String::from_utf8(data).ok());
            self.stored.insert(site.clone(), [known.map_or_else(BTreeMap::new, |text| saved::read(&text)), BTreeMap::new()]);
        }
        if !self.databases.contains_key(&site) {
            let known = saved::database_file(&site).and_then(|path| system::read_file(&path).ok()).and_then(|data| String::from_utf8(data).ok());
            self.databases.insert(site, known.unwrap_or_default());
        }
    }

    /// Põe no disco o que os sites guardaram, passado um bocado: há os que guardam a cada
    /// letra. Com `is_last`, é já.
    pub fn save(&mut self, is_last: bool) {
        let now = system::time();
        let (ready, waiting) = core::mem::take(&mut self.unsaved).into_iter().partition(|(_, when)| is_last || *when <= now);
        self.unsaved = waiting;
        let ready: Vec<(String, u64)> = ready;
        for (site, _) in ready {
            if let (Some(path), Some(text)) = (saved::database_file(&site), self.databases.get(&site)) {
                if !text.is_empty() {
                    let _ = system::make_folder(saved::FOLDER);
                    let _ = system::write_file(&path, text.as_bytes());
                }
            }
            let (Some(path), Some([kept, _])) = (saved::file(&site), self.stored.get(&site)) else { continue };
            let _ = system::make_folder(saved::FOLDER);
            // Se o disco estiver cheio, fica só enquanto a janela estiver aberta.
            let _ = system::write_file(&path, saved::write(kept).as_bytes());
        }
    }

    /// Faz algo com os programas da página, e depois o que eles pediram. Nada, se ela não os
    /// tiver ou se correr mal.
    pub fn script<T>(&mut self, action: impl FnOnce(&mut Machine, Ref) -> Answer<T>) -> Option<T> {
        let mut script = self.page.script.take()?;
        let (machine, bridge) = (&mut script.machine, script.bridge);
        let world = dom::world(machine);
        (world.width, world.height, world.size) = (self.window.width - SCROLL, self.window.height - BAR, self.size);
        (world.hover, world.active, world.time) = (self.hover, self.active, system::time());
        world.address = full(&self.page.trail[self.page.step]);
        world.url = if let Place::Web(url) = &self.page.place { Some(url.clone()) } else { None };
        world.is_gesture = self.pressed_at.is_some_and(|time| system::time() < time + 5000);
        // Quem corre ao lado não tem página, e o endereço é o dele.
        let is_beside = script.beside.as_ref().map(|beside| world.address.clone_from(&beside.address)).is_some();
        if !is_beside {
            self.lend(world);
        }
        MEANWHILE.since.set(system::time());
        MEANWHILE.asked.set(0);
        MEANWHILE.size.set((self.window.width, self.window.height));
        let answer = action(machine, bridge).map_err(|thrown| dom::ask(machine, bridge, "broken", &[thrown])).ok();
        machine.run_jobs();
        // Qualquer programa pode ter marcado um temporizador novo.
        let left = dom::ask(machine, bridge, "left", &[]).and_then(|left| machine.to_number(&left)).unwrap_or(-1.0);
        script.due = (left >= 0.0).then(|| system::time() + left as u64);
        machine.temps.clear();
        let world = dom::world(machine);
        if is_beside {
            (world.is_old, world.is_changed, world.is_unsaved, world.is_wet) = (false, false, false, false);
        } else {
            self.lend(world);
        }
        let (is_old, is_changed) = (core::mem::take(&mut world.is_old), core::mem::take(&mut world.is_changed));
        let is_unsaved = core::mem::take(&mut world.is_unsaved);
        let is_wet = core::mem::take(&mut world.is_wet);
        let (wishes, focus, caret) = (core::mem::take(&mut world.wishes), world.focus, world.caret.take());
        for text in machine.complaints.drain(..) {
            println!("{text}");
        }
        if machine.is_stopped {
            self.status = String::from("Parei os programas desta página.");
        } else {
            self.page.script = Some(script);
        }
        if is_unsaved && !self.page.is_opaque && !self.unsaved.iter().any(|(site, _)| *site == origin(&self.page.place)) {
            self.unsaved.push((origin(&self.page.place), system::time() + SAVE_AFTER));
        }
        if is_old {
            self.lay();
        } else if is_wet {
            let wet = self.page.draw_shapes();
            self.wet = match (self.wet, wet) {
                (Some(old), Some(new)) => Some(old.join(new)),
                (old, new) => old.or(new),
            };
        }
        if is_changed {
            self.refresh();
        }
        if !is_beside {
            self.follow_focus(focus);
        }
        if let Some((node, at)) = caret {
            self.move_caret(node, at);
        }
        wishes.into_iter().for_each(|wish| self.grant(wish));
        answer
    }

    /// A página mudou por dentro.
    fn refresh(&mut self) {
        self.is_old = true;
        self.page.wants_frames = true;
        self.selection = None;
        self.look_again = true;
        self.scroll_by(0);
        let page = &mut self.page;
        // O que já ninguém usa pode vir a ser outra coisa.
        for node in &page.document.dropped {
            page.values.remove(node);
            page.sizes.remove(node);
            page.pictures.remove(node);
            page.drawn.remove(node);
            page.wanted.remove(node);
            page.numbers.forget(*node);
            page.styles.forget(*node);
        }
        if !page.document.dropped.is_empty() {
            let gone: alloc::collections::BTreeSet<usize> = page.document.dropped.iter().copied().collect();
            page.waiting.iter_mut().for_each(|(_, nodes)| nodes.retain(|node| !gone.contains(node)));
            page.document.recycle();
            self.hover = self.hover.filter(|node| !gone.contains(node));
            self.active = self.active.filter(|node| !gone.contains(node));
        }
        self.seek_pictures();
        self.page.wants_sheets = true;
        let title = self.page.document.title().unwrap_or_default();
        if title != self.page.title {
            self.page.title = title;
            if self.depth > 0 {
                return;
            }
            self.window.set_title(&title_of(&self.page));
        }
    }

    /// Onde os programas têm o cursor, mesmo que ali não se escreva.
    pub fn focused_by_scripts(&mut self) -> Option<usize> {
        dom::world(&mut self.page.script.as_mut()?.machine).focus
    }

    /// O cursor vai para onde os programas o puseram.
    fn follow_focus(&mut self, wanted: Option<usize>) {
        let wanted = wanted.filter(|node| page::takes_keys(&self.page.document, *node));
        match (self.focus, wanted) {
            // Quem está a escrever um endereço não o perde.
            (Focus::Address | Focus::Find, _) => {}
            (Focus::Field(old), Some(new)) if old == new => {
                let text = page::value(&self.page.document, &self.page.values, new).text;
                // Um número a meio, como `-`, ainda não conta para a página.
                if text != fields::tidy(&self.page.document, new, self.line.text()) && !self.is_area() {
                    self.focus_on(Focus::Field(new));
                }
            }
            (_, Some(new)) => self.focus_on(Focus::Field(new)),
            (Focus::Field(_), None) => self.focus = Focus::Page,
            _ => {}
        }
    }

    /// Os programas ficam a saber o que a pessoa fez com o cursor, a página e a janela.
    pub fn tell(&mut self) {
        let told = core::mem::take(&mut self.page.document.scrolls.told);
        let Some(script) = &mut self.page.script else { return };
        let known = dom::world(&mut script.machine).focus;
        let wanted = match self.focus {
            Focus::Field(node) => Some(node),
            // Um botão também pode estar escolhido sem se escrever nele.
            Focus::Page => known.filter(|node| !page::takes_keys(&self.page.document, *node)),
            _ => None,
        };
        let now = (self.window.width, self.window.height, self.page.scroll);
        let old = core::mem::replace(&mut script.seen, now);
        if known != wanted {
            self.script(|machine, bridge| {
                let node = wanted.map_or(Thing::Null, |node| dom::wrap(machine, node));
                dom::ask(machine, bridge, "enter", &[node])
            });
        }
        if (old.0, old.1) != (now.0, now.1) {
            self.script(|machine, bridge| dom::ask(machine, bridge, "resized", &[]));
        }
        if old.2 != now.2 {
            self.script(|machine, bridge| dom::ask(machine, bridge, "scrolled", &[]));
            self.look_again = true;
        }
        if !told.is_empty() {
            self.script(|machine, bridge| {
                for node in told {
                    let node = dom::wrap(machine, node);
                    dom::ask(machine, bridge, "scrolledBox", &[node])?;
                }
                Ok(())
            });
            self.look_again = true;
        }
        let is_watching = self.page.script.as_mut().is_some_and(|script| dom::world(&mut script.machine).is_watching);
        if core::mem::take(&mut self.look_again) && is_watching {
            self.script(|machine, bridge| dom::ask(machine, bridge, "observed", &[]));
        }
    }

    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::Open { address, is_new } => match place_of(&address) {
                Some(place) => {
                    let fragment = address.split_once('#').map_or("", |(_, name)| name).to_string();
                    self.trip = Some(Trip { place, form: None, fragment, is_new });
                }
                None => self.status = String::from("Essa ligação precisa de algo que o navegador não tem."),
            },
            Wish::Submit { form, pressed } => {
                if let Next::Go(place, form) = self.submit(form, pressed) {
                    self.trip = Some(Trip { place, form, fragment: String::new(), is_new: true });
                }
            }
            Wish::Push { address, is_new } => {
                let Some(place) = place_of(&address) else { return };
                let page = &mut self.page;
                page.place = place;
                if is_new {
                    page.step += 1;
                    page.trail.truncate(page.step);
                    page.trail.push(String::new());
                    self.forward.clear();
                }
                page.trail[page.step] = address.strip_prefix("file://").unwrap_or(&address).to_string();
                self.is_old = true;
            }
            Wish::Travel(steps) => (0..steps.unsigned_abs().min(50)).for_each(|_| self.travel(steps < 0)),
            // Só o deixam logo a seguir a um Ctrl+C ou Ctrl+X.
            Wish::Copy(text) => self.copy(Some(text)),
            Wish::Print => self.wants_print |= self.pressed_at.take().is_some_and(|time| system::time() < time + 5000),
            // Também só logo a seguir a um clique, que isto tapa a página.
            Wish::Pick(node) => {
                if self.pressed_at.is_some_and(|time| system::time() < time + 5000) {
                    self.show_choices(node);
                }
            }
            Wish::Say(text) => {
                self.said.clone_from(&text);
                (self.status, self.is_old) = (text, true);
            }
            Wish::Picture(node) => {
                let link = self.page.document.nodes[node].attribute("src").unwrap_or("");
                if let Some(place) = self.page.join(link) {
                    self.page.wanted.insert(node, place.clone());
                    self.page.waiting.push_back((place, Vec::from([node])));
                }
            }
            Wish::Post { to, letter } if to < 0.0 => self.send_window(to, letter),
            Wish::Frame { node, content } => self.fill_frame(node, content),
            Wish::Popup(address) => self.popup_window(&address),
            wish @ (Wish::Worker { .. } | Wish::Post { .. } | Wish::Terminate(_) | Wish::Missing(_)) => self.tend(wish),
            wish => {
                let Some(script) = &mut self.page.script else { return };
                match wish {
                    Wish::Run(node) => script.tasks.push_back(Task::Program(node)),
                    Wish::Import { name, from, promise } => script.tasks.push_back(Task::Import { name, from, promise }),
                    Wish::Ask(job) => {
                        if let Some(script) = &mut self.page.script {
                            script.hub.add(job);
                        }
                    }
                    Wish::Wire { id, data } => {
                        if let Some(script) = &mut self.page.script {
                            script.hub.wire(id, data);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Prepara os programas da página que acabou de chegar.
    pub fn start_scripts(&mut self) {
        if !has_programs(&self.page.document) {
            return;
        }
        self.page.has_programs = true;
        let document = &mut self.page.document;
        // O que está nestes é só para quem não corre programas.
        for node in document.inside(0) {
            if document.nodes[node].name == "noscript" {
                document.clear(node);
            }
        }
        let mut world = World::new(Document::default());
        (world.width, world.height, world.size) = (self.window.width - SCROLL, self.window.height - BAR, self.size);
        world.address = full(&self.page.trail[self.page.step]);
        world.random = Some(|| u64::try_from(system::call(abi::SECURE_RANDOM, [0; 6])).ok());
        world.time = system::time();
        self.recall();
        self.lend(&mut world);
        let floor = system::stack_limit() + SPARE_STACK;
        let (mut machine, bridge) = dom::start(floor, clock, system::local, world);
        machine.watch_memory(system::memory_free);
        machine.watch = Some(is_enough);
        self.page.hall = dom::world(&mut machine).hall.clone();
        self.lend(dom::world(&mut machine));
        let seen = (self.window.width, self.window.height, self.page.scroll);
        self.page.script = Some(Script { machine, bridge, due: None, tasks: VecDeque::new(), hub: Default::default(), is_complete: false, seen, crew: Default::default(), beside: None }.into());
        let tasks = self.script(|machine, bridge| {
            let list = dom::ask(machine, bridge, "scripts", &[])?;
            let all = machine.items(&list)?;
            Ok(all.iter().map(|script| dom::node_of(machine, script).map_or(Task::Stage("interactive"), Task::Program)).collect::<VecDeque<Task>>())
        });
        if let Some(script) = &mut self.page.script {
            script.tasks = tasks.unwrap_or_default();
            script.tasks.push_back(Task::Stage("ready"));
        }
    }

    /// Os programas da página ficam a saber que estas folhas de estilo já chegaram.
    pub fn tell_sheets(&mut self, nodes: Vec<usize>) {
        let document = &self.page.document;
        let tasks: Vec<_> = nodes.into_iter().filter_map(|node| {
            let element = document.nodes.get(node)?;
            if self.page.styles.known(node).is_some() && css::wanted(document, node).is_some() {
                return Some(Task::Sheet(node, self.page.styles.loaded(node).is_some()));
            }
            let rel = element.attribute("rel")?;
            if !rel.split_ascii_whitespace().any(|part| part.eq_ignore_ascii_case("preload"))
                || !element.attribute("as").is_some_and(|kind| kind.eq_ignore_ascii_case("style"))
            {
                return None;
            }
            self.page.join(element.attribute("href")?).map(|place| Task::PreloadStyle(node, place))
        }).collect();
        if let Some(script) = &mut self.page.script {
            script.tasks.extend(tasks);
        }
    }

    /// Escape: o que ainda não chegou já não vem. Diz se havia alguma coisa.
    pub fn stop_waiting(&mut self) -> bool {
        let was_busy = self.preload.is_busy();
        let home = if let Place::Web(url) = &self.page.place { Some(url.clone()) } else { None };
        self.preload.clear(home);
        let Some(script) = &mut self.page.script else { return false };
        let count = script.tasks.len();
        // A página continua a ter de saber que já está pronta.
        script.tasks.retain(|task| matches!(task, Task::Stage(_)));
        let gone = script.hub.stop();
        let had_any = was_busy || count != script.tasks.len() || !gone.is_empty();
        for id in gone {
            self.script(|machine, bridge| dom::ask(machine, bridge, "ended_answer", &[id.into(), "aborted".into()]));
        }
        had_any
    }

    /// Quanto tempo se pode esperar pela pessoa sem deixar os programas à espera.
    pub fn spare_time(&self) -> u64 {
        const LONG: u64 = 60_000;
        let Some(script) = &self.page.script else { return if self.page.frames_busy() { 0 } else { self.page.frames_due().map_or(LONG, |due| due.saturating_sub(system::time()).min(LONG)) } };
        if script.crew.is_busy() || self.page.frames_busy() {
            return 0;
        }
        let crew = [script.crew.due(), self.page.frames_due()].into_iter().flatten().min().map_or(LONG, |due| due.saturating_sub(system::time()).min(LONG));
        // À espera da rede: vai-se vendo sem andar às voltas.
        if self.preload.held.is_some() || script.tasks.is_empty() && self.preload.is_busy() {
            return crew.min(script.due.map_or(LONG, |due| due.saturating_sub(system::time()))).min(preload::EVERY_MS);
        }
        if !script.tasks.is_empty() || !script.is_complete {
            return 0;
        }
        script.due.map_or(LONG, |due| due.saturating_sub(system::time()).min(LONG)).min(crew).min(self.transfer_nap())
    }

    /// Se os programas da página ainda têm que fazer, e quando toca o próximo temporizador.
    /// Nada, se ela não os tiver.
    pub fn pace(&self) -> Option<(bool, Option<u64>)> {
        let script = self.page.script.as_ref()?;
        let due = [script.due, script.crew.due()].into_iter().flatten().min();
        Some((!script.tasks.is_empty() || script.hub.is_busy() || script.crew.is_busy(), due))
    }

    /// Destes nós, os que fazem alguma coisa quando se carrega neles.
    pub fn clickable(&mut self, nodes: Vec<usize>) -> Vec<usize> {
        self.script(|machine, bridge| {
            let list = dom::list_of(machine, nodes);
            let found = dom::ask(machine, bridge, "clickable", &[list])?;
            let found = machine.items(&found)?;
            Ok(found.iter().filter_map(|node| dom::node_of(machine, node)).collect())
        })
        .unwrap_or_default()
    }

    /// Faz um bocadinho do que há para fazer. Falso se não havia nada.
    pub fn work(&mut self) -> bool {
        // À vez, para nem a página nem quem corre ao lado ficar à espera do outro.
        self.page.turn = self.page.turn.wrapping_add(1);
        match self.page.turn % 3 {
            0 => self.work_beside() || self.work_own() || self.work_frames(),
            1 => self.work_own() || self.work_frames() || self.work_beside(),
            _ => self.work_frames() || self.work_beside() || self.work_own(),
        }
    }

    /// Um bocadinho do que tem para fazer a máquina que está em `page.script`.
    pub fn work_own(&mut self) -> bool {
        // Os pedidos vão primeiro: há páginas com um temporizador sempre a tocar.
        let had_news = self.pump();
        let Some(script) = &mut self.page.script else { return false };
        let began = system::time();
        if script.due.is_some_and(|due| due <= began) {
            let is_due = |browser: &Self| browser.page.script.as_ref().is_some_and(|script| script.due.is_some_and(|due| due <= system::time()));
            while is_due(self) && system::time() < began + TURN && self.trip.is_none() {
                self.script(|machine, bridge| dom::ask(machine, bridge, "tick", &[]));
            }
            return true;
        }
        if !script.tasks.is_empty() {
            if self.is_held() {
                return had_news;
            }
            if let Some(task) = self.page.script.as_mut().and_then(|script| script.tasks.pop_front()) {
                self.perform(task);
            }
        } else if !script.is_complete && self.page.waiting.is_empty() {
            script.is_complete = true;
            self.script(|machine, bridge| dom::ask(machine, bridge, "stage", &["complete".into()]));
        } else {
            return had_news;
        }
        true
    }

    /// O próximo programa (ou algum dos módulos que ele pede) ainda vem a caminho? Enquanto
    /// vier fica na fila, e a página continua a atender a pessoa.
    fn is_held(&mut self) -> bool {
        // Os `<iframe>` e os programas ao lado vão pelo caminho normal.
        if self.depth > 0 || self.page.script.as_ref().is_none_or(|script| script.beside.is_some()) {
            return false;
        }
        if self.preload.held == Some(self.preload.version) {
            return true;
        }
        let is_held = match self.page.script.as_ref().and_then(|script| script.tasks.front()) {
            Some(Task::PreloadStyle(_, place)) => {
                let place = place.clone();
                self.hold_place(&place)
            }
            Some(Task::Program(node)) => {
                let node = *node;
                self.is_program_coming(node)
            }
            Some(Task::Import { name, from, .. }) => {
                let (name, from) = (name.clone(), from.clone());
                self.resolve(&name, &from).is_some_and(|address| self.is_module_coming(&address))
            }
            _ => false,
        };
        // Enquanto se espera por este, os que vêm atrás já vão a caminho.
        if is_held {
            self.ask_ahead();
        }
        self.preload.held = is_held.then_some(self.preload.version);
        is_held
    }

    fn ask_ahead(&mut self) {
        let Some(script) = &self.page.script else { return };
        let mut links = Vec::new();
        let mut imports = Vec::new();
        for task in script.tasks.iter().skip(1) {
            match task {
                Task::Program(node) => links.extend(self.page.document.nodes[*node].attribute("src").map(str::to_string)),
                Task::Import { name, from, .. } => imports.push((name.clone(), from.clone())),
                _ => {}
            }
        }
        let mut addresses: Vec<String> = links.iter().filter_map(|link| self.absolute(link)).collect();
        addresses.extend(imports.iter().filter_map(|(name, from)| self.resolve(name, from)));
        for address in addresses {
            if self.known_module(&address).is_none() {
                self.hold_address(&address);
            }
        }
    }

    fn is_program_coming(&mut self, node: usize) -> bool {
        let element = &self.page.document.nodes[node];
        let is_module = element.attribute("type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("module"));
        match element.attribute("src").map(str::to_string) {
            Some(link) => self.absolute(&link).is_some_and(|address| if is_module { self.is_module_coming(&address) } else { self.hold_address(&address) }),
            None if is_module => {
                let address = format!("{}#{node}", full(&self.page.trail[self.page.step]));
                if self.known_module(&address).is_none() {
                    let text = dom::source(&self.page.document, node);
                    // Se não se ler, é `run_program` que o diz.
                    let _ = self.add_module(&address, &text);
                }
                self.known_module(&address).is_some_and(|root| self.is_graph_coming(root))
            }
            None => false,
        }
    }

    fn known_module(&self, address: &str) -> Option<usize> {
        self.page.script.as_ref()?.machine.find_module(address)
    }

    fn is_module_coming(&mut self, address: &str) -> bool {
        if self.known_module(address).is_none() && !self.is_fed(address) {
            return true;
        }
        self.known_module(address).is_some_and(|root| self.is_graph_coming(root))
    }

    /// Junta o módulo se já chegou. Falso enquanto vem a caminho.
    fn is_fed(&mut self, address: &str) -> bool {
        if self.hold_address(address) {
            return false;
        }
        if let Some(Place::Web(url)) = place_of(address) {
            // O que correu mal fica para `fetch_program`, que é quem o conta.
            if self.preload.is_good(&url) {
                if let Ok(Some(response)) = self.take_preloaded(&url) {
                    let _ = self.add_module(address, &response.text());
                }
            }
        }
        true
    }

    /// Pede de uma vez tudo o que falta aos módulos a partir deste.
    fn is_graph_coming(&mut self, root: usize) -> bool {
        let mut is_coming = false;
        let mut asked: Vec<String> = Vec::new();
        let mut at = root;
        // Os que entram a meio são vistos na mesma volta.
        while let Some(inside) = self.page.script.as_ref().and_then(|script| script.machine.modules.get(at)) {
            let from = inside.address.clone();
            let names: Vec<String> = inside.needs.iter().zip(inside.wants()).filter(|(need, _)| need.is_none()).map(|(_, name)| name).collect();
            for name in names {
                let Some(address) = self.resolve(&name, &from) else { continue };
                if asked.contains(&address) || self.known_module(&address).is_some() {
                    continue;
                }
                is_coming |= !self.is_fed(&address);
                asked.push(address);
            }
            at += 1;
        }
        is_coming
    }

    fn resolve(&mut self, name: &str, from: &str) -> Option<String> {
        self.script(|machine, bridge| {
            let answer = dom::ask(machine, bridge, "resolve", &[name.into(), from.into()])?;
            Ok(if answer.is_nothing() { None } else { Some(machine.to_text(&answer)?.show()) })
        })
        .flatten()
    }

    fn perform(&mut self, task: Task) {
        match task {
            Task::Stage(name) => drop(self.script(|machine, bridge| dom::ask(machine, bridge, "stage", &[name.into()]))),
            Task::Program(node) => self.run_program(node),
            Task::Boot { is_module, source } => self.boot(is_module, source),
            Task::Letter { from, letter } => drop(self.script(|machine, bridge| workers::deliver(machine, bridge, from, letter))),
            Task::PreloadStyle(node, place) => {
                let doc = &self.page.document;
                if doc.is_inside(node, 0) && css::wanted(doc, node).is_none() {
                    let loaded = self.find_sheet(&place, &mut false).is_some();
                    self.perform(Task::Sheet(node, loaded));
                }
            }
            Task::Sheet(node, loaded) => drop(self.script(|machine, bridge| {
                let link = dom::wrap(machine, node);
                dom::ask(machine, bridge, "ended", &[link, loaded.into()])
            })),
            Task::Import { name, from, promise } => {
                let module = self.find_module(&name, &from);
                self.script(|machine, _| {
                    let (keep, fail) = machine.resolvers(promise);
                    let module = match module {
                        Ok(module) => module,
                        Err(text) => {
                            let error = machine.type_error(text);
                            return machine.call(&fail, &Thing::Undefined, &[error]);
                        }
                    };
                    let done = machine.run_module(module);
                    let namespace = machine.namespace(module);
                    let finish = machine.quick(|machine, call| machine.call(&machine.data(call, 0), &Thing::Undefined, &[machine.data(call, 1)]), Vec::from([keep, namespace.into()]));
                    machine.then(done, finish, fail);
                    Ok(Thing::Undefined)
                });
            }
        }
    }

    fn run_program(&mut self, node: usize) {
        let element = &self.page.document.nodes[node];
        let is_module = element.attribute("type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("module"));
        let link = element.attribute("src").map(str::to_string);
        let here = full(&self.page.trail[self.page.step]);
        let is_far = link.is_some();
        let source = match link {
            None => Ok((format!("{here}#{node}"), dom::source(&self.page.document, node))),
            Some(link) => match self.absolute(&link) {
                Some(address) if is_module && self.known_module(&address).is_some() => Ok((address, String::new())),
                Some(address) => self.fetch_program(&address).map(|text| (address, text)),
                None => Err(format!("Failed to resolve '{link}'")),
            },
        };
        let is_good = match source {
            Ok((address, text)) if is_module => match self.known_module(&address).map_or_else(|| self.add_module(&address, &text), Ok).and_then(|module| self.link(module).map(|()| module)) {
                Ok(module) => {
                    self.script(|machine, _| Ok(machine.run_module(module)));
                    true
                }
                Err(reason) => {
                    println!("{reason}");
                    false
                }
            },
            Ok((address, text)) => {
                self.script(|machine, bridge| {
                    let script = dom::wrap(machine, node);
                    dom::ask(machine, bridge, "running", &[script])?;
                    let name = if is_far { &address } else { &here };
                    let answer = machine.eval(name, &text);
                    dom::ask(machine, bridge, "running", &[Thing::Null])?;
                    answer
                });
                true
            }
            Err(reason) => {
                println!("{reason}");
                false
            }
        };
        if is_far {
            self.script(|machine, bridge| {
                let script = dom::wrap(machine, node);
                dom::ask(machine, bridge, "ended", &[script, is_good.into()])
            });
        }
    }

    /// Um endereço inteiro, a contar com o que a página diz em `<base>`.
    fn absolute(&mut self, link: &str) -> Option<String> {
        self.script(|machine, bridge| {
            let answer = dom::ask(machine, bridge, "absolute", &[link.into()])?;
            Ok(if answer.is_nothing() { None } else { Some(machine.to_text(&answer)?.show()) })
        })?
    }

    pub fn fetch_program(&mut self, address: &str) -> Result<String, String> {
        // O que já cá está não precisa de aviso, nem de se redesenhar a janela por isso.
        let is_here = matches!(place_of(address), Some(Place::Web(url)) if self.preload.is_good(&url));
        if !is_here {
            self.status = String::from("A carregar os programas da página. Escape para desistir.");
            self.draw();
        }
        let answer = match (place_of(address), &self.page.place) {
            // Um site não tem nada que ler do disco.
            (Some(Place::File(path)), Place::File(_)) => system::read_file(&path).map(|body| Response { status: 200, body, ..Response::default() }).map_err(|_| "não existe"),
            (Some(Place::Web(url)), _) => self.ask(url, None, Errand::Program).map(|(_, response)| response).map_err(|error| {
                match error {
                    http::Error::Network(GAVE_UP) => drop(self.stop_waiting()),
                    http::Error::Network(CLOSED) => self.closed = true,
                    _ => {}
                }
                explain(error)
            }),
            _ => Err("não se pode ir lá"),
        };
        if !is_here {
            self.status.clear();
            self.is_old = true;
        }
        match answer {
            Ok(response) if response.status < 400 => Ok(response.text()),
            Ok(response) => Err(format!("Failed to load {address}: {}", response.status)),
            Err(reason) => Err(format!("Failed to load {address}: {reason}")),
        }
    }

    // Os módulos.

    pub fn add_module(&mut self, address: &str, text: &str) -> Result<usize, String> {
        self.script(|machine, _| machine.add_module(address, text)).ok_or_else(|| format!("Failed to read {address}"))
    }

    /// Um módulo, com tudo o que ele pede.
    fn find_module(&mut self, name: &str, from: &str) -> Result<usize, String> {
        let module = self.find_alone(name, from)?;
        self.link(module).map(|()| module)
    }

    fn find_alone(&mut self, name: &str, from: &str) -> Result<usize, String> {
        let address = self.resolve(name, from).ok_or_else(|| format!("Failed to resolve module '{name}'"))?;
        let known = self.page.script.as_ref().and_then(|script| script.machine.find_module(&address));
        if let Some(module) = known {
            return Ok(module);
        }
        let text = self.fetch_program(&address)?;
        self.add_module(&address, &text)
    }

    /// Vai buscar tudo o que este módulo pede, e o que esses pedirem.
    pub fn link(&mut self, module: usize) -> Result<(), String> {
        loop {
            let Some(script) = &self.page.script else { return Err(String::from("Stopped")) };
            // Os que se pedem uns aos outros em círculo já cá estão quando se chega a eles.
            let all = script.machine.modules[module..].iter().enumerate();
            let missing = all.flat_map(|(index, inside)| {
                let wants = inside.needs.iter().zip(inside.wants()).enumerate();
                wants.filter(|(_, (need, _))| need.is_none()).map(move |(at, (_, name))| (module + index, at, name, inside.address.clone()))
            });
            let Some((index, at, name, from)) = missing.take(1).last() else { return Ok(()) };
            let found = self.find_alone(&name, &from)?;
            if let Some(script) = &mut self.page.script {
                script.machine.modules[index].needs[at] = Some(found);
            }
        }
    }

    // O que a pessoa faz.

    /// Um clique na folha.
    pub fn press_page(&mut self, x: i32, y: i32) -> Next {
        if matches!(self.focus, Focus::Address | Focus::Find) {
            self.focus = Focus::Page;
        }
        let hit = page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll);
        let Some(target) = hit.or_else(|| self.page.document.find("body")) else { return Next::Nothing };
        let is_text = hit.is_none_or(|node| self.pointed_at(x, y).is_none() && !matches!(&self.page.document.nodes[node].name[..], "canvas" | "audio"));
        self.pressed = Some(target);
        let is_allowed = self.script(|machine, bridge| {
            let node = dom::wrap(machine, target);
            Ok(dom::ask(machine, bridge, "down", &[node, x.into(), (y - BAR).into()])?.is_true())
        });
        if is_allowed == Some(true) {
            match self.pointed_at(x, y).filter(|(node, is_field)| *is_field && hit.is_some_and(|hit| self.page.document.is_inside(hit, *node))) {
                Some((node, _)) => _ = self.grab(node, x, y),
                None if is_text => self.press_text(x, y),
                None => {}
            }
        }
        Next::Draw
    }

    /// Largou-se o botão que se tinha carregado na página.
    pub fn release_page(&mut self, x: i32, y: i32) -> Next {
        if self.pressed.take().is_none() {
            return Next::Nothing;
        }
        self.pressed_at = Some(system::time());
        let hit = page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll).filter(|_| y >= BAR);
        self.script(|machine, bridge| {
            let node = hit.map_or(Thing::Null, |node| dom::wrap(machine, node));
            Ok(dom::ask(machine, bridge, "up", &[node, x.into(), (y - BAR).into()])?.is_true())
        });
        Next::Draw
    }

    /// O rato anda por cima disto, ou de nada.
    pub fn tell_pointer(&mut self) {
        let (hover, place) = (self.hover, self.pointer.unwrap_or((-1, -1)));
        self.script(|machine, bridge| {
            let node = hover.map_or(Thing::Null, |node| dom::wrap(machine, node));
            dom::ask(machine, bridge, "point", &[node, place.0.into(), (place.1 - BAR).into()])
        });
    }

    /// O que se mexia na página e acabou, ou começou.
    pub fn tell_moves(&mut self) {
        let told = self.page.styles.told();
        if told.is_empty() || self.page.script.is_none() {
            return;
        }
        self.script(|machine, bridge| {
            for Told { node, part, event, name, time } in told {
                let node = dom::wrap(machine, node);
                let part = ["", "::before", "::after"][usize::from(part)];
                dom::ask(machine, bridge, "moved", &[node, event.into(), name[..].into(), f64::from(time).into(), part.into()])?;
            }
            Ok(())
        });
    }

    /// Mostra uma tecla aos programas. Diz se o navegador também lhe pode mexer.
    pub fn offer(&mut self, key: Key) -> bool {
        if self.page.script.is_none() || !matches!(self.focus, Focus::Page | Focus::Field(_)) {
            return true;
        }
        let Some((name, is_ctrl)) = name_of(key) else { return true };
        self.pressed_at = Some(system::time());
        let has_shift = self.has_shift;
        let caret = self.caret_units();
        self.script(|machine, bridge| {
            if let Some((node, at)) = caret {
                let node = dom::wrap(machine, node);
                dom::ask(machine, bridge, "caret", &[node, (at as f64).into()])?;
            }
            Ok(dom::ask(machine, bridge, "key", &[name[..].into(), is_ctrl.into(), has_shift.into()])?.is_true())
        }).unwrap_or(true)
    }

    /// Largou-se uma tecla.
    pub fn lift(&mut self, key: Key) {
        if let Some((name, _)) = name_of(key) {
            self.script(|machine, bridge| dom::ask(machine, bridge, "lift", &[name[..].into()]));
        }
    }

    /// Enter num campo. Falso se a página não tiver programas.
    pub fn confirm(&mut self, node: usize) -> bool {
        self.script(|machine, bridge| {
            let node = dom::wrap(machine, node);
            dom::ask(machine, bridge, "confirm", &[node])
        });
        self.page.script.is_some()
    }

    /// O que fica escrito num campo, ou escolhido. `data` é a letra nova, se foi uma.
    pub fn put(&mut self, node: usize, text: String, data: Option<char>) {
        if self.page.script.is_none() {
            let text = fields::tidy(&self.page.document, node, &text);
            let on = page::value(&self.page.document, &self.page.values, node).on;
            self.page.values.insert(node, Value { text, on });
            if self.page.styles.minds_values() {
                self.arrange_around(self.page.scroll);
            }
            return;
        }
        let caret = self.caret_units().filter(|(own, _)| *own == node);
        self.script(|machine, bridge| {
            let data = data.map_or(Thing::Null, |letter| letter.to_string()[..].into());
            let node = dom::wrap(machine, node);
            let caret = caret.map_or(Thing::Null, |(_, at)| (at as f64).into());
            dom::ask(machine, bridge, "typed", &[node, text[..].into(), data, caret])
        });
    }

    /// Marca ou desmarca uma opção de uma lista onde se podem escolher várias.
    pub fn tick_option(&mut self, list: usize, option: usize, on: bool) {
        if self.page.script.is_none() {
            let text = page::value(&self.page.document, &self.page.values, option).text;
            self.page.values.insert(option, Value { text, on });
            return;
        }
        self.script(|machine, bridge| {
            let (list, option) = (dom::wrap(machine, list), dom::wrap(machine, option));
            dom::ask(machine, bridge, "marked", &[list, option, on.into()])
        });
    }

    /// A pessoa acabou de mexer num campo: é agora que a página ouve o `change`.
    pub fn conclude(&mut self, node: usize) {
        self.script(|machine, bridge| {
            let node = dom::wrap(machine, node);
            dom::ask(machine, bridge, "concluded", &[node])
        });
    }

    /// Escape fecha a janela da página que estiver por cima. Falso se não havia nenhuma.
    pub fn escape(&mut self) -> bool {
        self.script(|machine, bridge| Ok(dom::ask(machine, bridge, "escape", &[])?.is_true())) == Some(true)
    }

    /// A pessoa andou para trás ou para a frente sem sair da página. Falso se tiver de sair.
    pub fn step_inside(&mut self, backwards: bool) -> bool {
        let page = &mut self.page;
        if page.script.is_none() || if backwards { page.step == 0 } else { page.step + 1 >= page.trail.len() } {
            return false;
        }
        let from = full(&page.trail[page.step]);
        page.step = if backwards { page.step - 1 } else { page.step + 1 };
        if let Some(place) = place_of(&full(&page.trail[page.step])) {
            page.place = place;
        }
        let step = if backwards { -1.0 } else { 1.0 };
        self.script(|machine, bridge| dom::ask(machine, bridge, "travelled", &[step.into(), from[..].into()]));
        self.is_old = true;
        true
    }

    /// Com ela inteira, se a página a puder querer pintar numa folha.
    pub fn tell_picture(&mut self, nodes: &[usize], is_good: bool, picture: Option<Rc<Picture>>) {
        self.script(|machine, bridge| {
            let world = dom::world(machine);
            // As que os programas foram buscar sem as pôr na página são quase sempre para isso.
            let parent = |node: &usize| world.document.nodes[*node].parent;
            let is_free = |node: &usize| core::iter::successors(Some(*node), parent).last() != Some(0);
            let has_easel = !world.easels.is_empty() || world.document.nodes.iter().any(|element| element.name == "canvas");
            let kept: Vec<usize> = nodes.iter().copied().filter(|node| has_easel || is_free(node)).collect();
            if let Some(picture) = picture {
                kept.into_iter().for_each(|node| {
                    world.originals.insert(node, picture.clone());
                });
            }
            for node in nodes {
                let node = dom::wrap(machine, *node);
                dom::ask(machine, bridge, "pictured", &[node, is_good.into()])?;
            }
            Ok(())
        });
    }
}
