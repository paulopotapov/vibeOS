//! O ambiente de trabalho: fundo, barra de cima, doca e janelas. Cada app corre
//! na sua tarefa e pinta a sua folha; só esta tarefa mexe no ecrã. Se uma app
//! encravar, as outras e o rato continuam.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

use crate::abi::{WAVE_NOISE, WAVE_SINE};
use crate::apps::{self, Pin, APPS};
use crate::arch::IrqGuard;
use crate::calendar::Date;
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::gpu::Screen;
use crate::input::{self, Input};
use crate::keyboard::{self, Keyboard, Layout};
use crate::keys::Key;
use crate::menu::Menu;
use crate::scheduler::{self, Id};
use crate::sync::{Mutex, MutexGuard};
use crate::text::Text;
use crate::wallpaper::{self, SCENES};
use crate::{clock, film, files, fs, memory, network, notifications, picture_writer, settings, sound, virtio};

/// As cores de tudo o que o sistema desenha.
pub mod theme {
    use super::Color;
    pub const WINDOW: Color = 0x1e212c;
    pub const TITLE: Color = 0x2a2e3d;
    pub const TITLE_BACK: Color = 0x232733;
    pub const PANEL: Color = 0x282c3a;
    pub const BUTTON: Color = 0x363b4e;
    pub const PAPER: Color = 0x14161f;
    pub const TEXT: Color = 0xe6e8f0;
    pub const DIM: Color = 0x8b91a7;
    pub const ACCENT: Color = 0x7c6cff;
    pub const GOOD: Color = 0x4fd18b;
    pub const WARNING: Color = 0xf2b84b;
    pub const BAD: Color = 0xff6b6b;
}

/// Modo visual das barras, doca e molduras das janelas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ThemeMode {
    Dark = 0,
    Light = 1,
    HighContrast = 2,
}

/// Cores dinâmicas usadas para pintar o ambiente de trabalho conforme o tema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bar: Color,
    pub bar_text: Color,
    pub dock: Color,
    pub frame: Color,
    pub paper: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
}

static THEME: AtomicU8 = AtomicU8::new(ThemeMode::Dark as u8);

impl ThemeMode {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "escuro" | "dark" => Some(Self::Dark),
            "claro" | "light" => Some(Self::Light),
            "contraste" | "contrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "escuro",
            Self::Light => "claro",
            Self::HighContrast => "contraste",
        }
    }
}

pub fn theme_mode() -> ThemeMode {
    match THEME.load(Ordering::Relaxed) {
        1 => ThemeMode::Light,
        2 => ThemeMode::HighContrast,
        _ => ThemeMode::Dark,
    }
}

pub fn theme_name() -> &'static str {
    theme_mode().name()
}

pub fn set_theme(name: &str) -> bool {
    let Some(mode) = ThemeMode::from_name(name) else { return false };
    THEME.store(mode as u8, Ordering::Relaxed);
    with(|desktop| desktop.damage(desktop.bounds));
    signal();
    true
}

pub fn palette() -> Palette {
    match theme_mode() {
        ThemeMode::Dark => Palette {
            bar: 0x10121c,
            bar_text: theme::TEXT,
            dock: 0x2b2f42,
            frame: theme::TITLE,
            paper: theme::PAPER,
            text: theme::TEXT,
            dim: theme::DIM,
            accent: theme::ACCENT,
        },
        ThemeMode::Light => Palette {
            bar: 0xe8eaf2,
            bar_text: 0x181a24,
            dock: 0xe2e5ef,
            frame: 0xd8dce8,
            paper: 0xf6f7fb,
            text: 0x181a24,
            dim: 0x555b70,
            accent: 0x5b4bff,
        },
        ThemeMode::HighContrast => Palette {
            bar: 0x000000,
            bar_text: 0xffffff,
            dock: 0x000000,
            frame: 0x000000,
            paper: 0x000000,
            text: 0xffffff,
            dim: 0xe0e0e0,
            accent: 0xffe600,
        },
    }
}

const BAR: i32 = 28;
const RIGHT_INFO_W: i32 = 318;
const NOTICES_W: i32 = 114;
const VOLUME_W: i32 = 102;
const BAR_GAP: i32 = 8;
const NOTICES_PANEL_W: i32 = 420;
const NOTICES_PAD: i32 = 12;
const NOTICES_HEAD_H: i32 = 38;
const NOTICES_ROW_H: i32 = 28;
const NOTICES_MAX_ROWS: usize = 10;
const HELP_PANEL_W: i32 = 480;
const HELP_PANEL_H: i32 = 340;
const HELP_PAD: i32 = 24;
const HELP_HEAD_H: i32 = 42;
const HELP_ROW_H: i32 = 28;
const HELP_SHORTCUTS: [(&str, &str); 10] = [
    ("Alt+Tab / Ctrl+Tab", "Alternar janela"),
    ("Alt+Left / Alt+Right", "Encostar janela"),
    ("Alt+Up / Alt+Down", "Maximizar / Restaurar"),
    ("Alt+M", "Minimizar para a doca"),
    ("Alt+N", "Centro de notificacoes"),
    ("Alt+= / Alt+-", "Volume + / -"),
    ("Ctrl+Space", "Procurar (Spotlight)"),
    ("F12", "Captura de ecra"),
    ("Alt+F4", "Fechar janela"),
    ("F1 / Esc", "Fechar ajuda"),
];
const TITLE_HEIGHT: i32 = 32;
const SHADOW: i32 = 22;
const ICON: i32 = 48;
const DOCK_GAP: i32 = 12;
/// Quantas mesas de trabalho há, cada uma com as suas janelas.
const TABLES: usize = 3;
/// Altura do nome por cima de um ícone da barra.
const LABEL: i32 = 28;
const MIN_WIDTH: i32 = 220;
const MIN_HEIGHT: i32 = 140;
/// Canto onde se agarra para mudar o tamanho.
const GRIP: i32 = 16;
/// O número da tecla de espaço.
const SPACE: u16 = 57;

pub type WindowId = u32;

/// O que acontece a uma janela. As posições contam a partir do canto dela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Uma tecla, e se o shift estava em baixo.
    Key(Key, bool),
    /// Largaram a tecla. Vai sempre para a janela onde se carregou nela.
    Lift(Key),
    Press(i32, i32),
    /// O botão direito: quem tiver um menu mostra-o com `Window::menu`.
    Menu(i32, i32),
    /// O que se escolheu num menu.
    Chosen(&'static str),
    /// O mesmo, pelo número da linha: é o que os programas recebem.
    Picked(usize),
    Drag(i32, i32),
    Release(i32, i32),
    /// O rato anda por cima, sem botões, ou acabou de sair: -1 e -1. Só para quem o pedir com
    /// `Window::follow_pointer`.
    Point(i32, i32),
    /// Para cima é positivo.
    Wheel(i32),
    /// A folha tem um tamanho novo e está por pintar.
    Resized,
    /// Escreveram no terminal uma ordem para esta janela: está em `orders`.
    Order,
    /// Pediram para fechar. A app deve acabar.
    Close,
}

struct WindowState {
    id: WindowId,
    owner: Id,
    title: String,
    /// Só o conteúdo, sem a barra do título.
    area: Rect,
    canvas: Canvas,
    events: VecDeque<Event>,
    /// Já se pediu para fechar.
    closing: bool,
    /// Onde estava antes de ocupar o ecrã todo.
    small: Option<Rect>,
    /// Sem barra do título, e fecha-se assim que se carrega fora dela.
    bare: bool,
    /// A mesa onde está.
    table: usize,
    /// Escondida sem fechar; restaura-se com Alt+Tab, Ctrl+Tab ou pela doca.
    minimized: bool,
    /// Como se vê o rato por cima dela, em `SHAPES`. Nada se não quer saber por onde ele anda.
    pointer: Option<usize>,
}

/// O que o rato ou o teclado pedem e que não é para uma janela.
enum Order {
    App(usize),
    /// Um programa da barra, pelo caminho.
    Pin(String),
    Search,
    /// Uma app, pelo nome.
    Named(&'static str),
    Edit(String),
    Unpin(String),
    /// Guarda a ordem nova dos programas da barra.
    Arrange,
    Photograph,
    /// Grava uma janela, ou o ecrã todo se for zero. Se já se estiver a gravar, para.
    Record(WindowId),
}

/// O que faz uma linha de um menu.
enum Action {
    Order(Order),
    Send(WindowId, Event),
    Lean(WindowId, Side),
    Stand(WindowId),
    Close(WindowId),
    /// Leva a janela da frente para outra mesa.
    Carry(usize),
    Nothing,
}

impl WindowState {
    fn frame(&self) -> Rect {
        if self.bare {
            return self.area;
        }
        Rect::new(self.area.x, self.area.y - TITLE_HEIGHT, self.area.w, self.area.h + TITLE_HEIGHT)
    }

    fn title_bar(&self) -> Rect {
        Rect { h: if self.bare { 0 } else { TITLE_HEIGHT }, ..self.frame() }
    }

    /// Botão de fechar, de ocupar o ecrã e de minimizar.
    fn buttons(&self) -> [Rect; 3] {
        if self.bare {
            return [Rect::default(); 3];
        }
        [18, 40, 62].map(|x| Rect::new(self.area.x + x - 9, self.area.y - TITLE_HEIGHT / 2 - 9, 18, 18))
    }

    fn grip(&self) -> Rect {
        if self.bare {
            return Rect::default();
        }
        Rect::new(self.area.right() - GRIP, self.area.bottom() - GRIP, GRIP + 4, GRIP + 4)
    }

    fn send(&mut self, event: Event) {
        // Uma app que não responde não pode encher a memória.
        let full = self.events.len() >= 256;
        match (self.events.back_mut(), event) {
            // Só interessa a última posição de um arrasto.
            (Some(Event::Drag(x, y)), Event::Drag(new_x, new_y)) => (*x, *y) = (new_x, new_y),
            (Some(Event::Point(x, y)), Event::Point(new_x, new_y)) => (*x, *y) = (new_x, new_y),
            (Some(Event::Resized), Event::Resized) => {}
            _ if full => {}
            _ => self.events.push_back(event),
        }
        wake_window(self.id);
    }
}

/// O que o rato está a fazer com o botão em baixo.
#[derive(Clone, Copy)]
enum Grab {
    Nothing,
    /// `from` é onde a janela estava antes de se arrastar.
    Move { window: WindowId, dx: i32, dy: i32, from: Rect },
    Resize { window: WindowId, dx: i32, dy: i32 },
    Content { window: WindowId },
    /// Um programa da barra. Só sai do sítio se o rato andar; senão é um clique.
    Pin { index: usize, dx: i32, dy: i32, lifted: bool },
}

/// Um lado do ecrã a que se encosta uma janela.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Everything,
}

struct Desktop {
    bounds: Rect,
    /// De trás para a frente: a última é a que recebe o teclado.
    /// As das outras mesas, que não se veem, estão antes das desta. A última é a da frente.
    windows: Vec<WindowState>,
    /// A mesa que se está a ver.
    table: usize,
    next_id: WindowId,
    dirty: Rect,
    pointer: (i32, i32),
    /// A janela que sabe que o rato lhe está em cima.
    pointed: Option<WindowId>,
    /// O rato está em cima da doca.
    hover: bool,
    grab: Grab,
    /// Para onde vai a janela que se arrasta, se a largarem encostada a um lado.
    landing: Option<Side>,
    keyboard: Keyboard,
    /// As teclas em baixo: o número, a janela que as recebeu e o que lá deram.
    held: Vec<(u16, WindowId, Key)>,
    /// Quando e onde foi o último clique num título, para o duplo clique.
    last_click: (u64, WindowId),
    /// Esconde o rato, enquanto se tira uma fotografia.
    posing: bool,
    /// O aviso à vista e até quando.
    notice: Option<(Text<120>, u64)>,
    /// Os programas do utilizador na barra de baixo.
    pins: Vec<Pin>,
    /// O que se escreveu desde que se pediu a janela de procurar, se ela ainda não abriu, e
    /// até quando se espera por ela.
    early: Option<(Vec<Event>, u64)>,
    /// O menu aberto.
    menu: Option<Menu<Action>>,
    /// O painel do centro de notificações está aberto.
    notices_open: bool,
    /// O painel rápido de atalhos (F1) está aberto.
    help_open: bool,
    /// A janela que fica à frente das que se abrirem, e até quando.
    writer: Option<(WindowId, u64)>,
}

static DESKTOP: Mutex<Option<Desktop>> = Mutex::new(None);
static GLYPHS: Mutex<Glyphs> = Mutex::new(Glyphs::new());
/// Um aviso por mostrar. Quem avisa pode estar a meio de rebentar, por isso só o
/// deixa aqui.
static mut NOTICE: Text<120> = Text::EMPTY;
const NOTICE_MS: u64 = 6_000;

fn queue_notice(content: core::fmt::Arguments<'_>) -> Text<120> {
    let text = Text::new(content);
    {
        let _guard = IrqGuard::new();
        unsafe { NOTICE = text };
    }
    text
}

/// Mostra um aviso no canto do ecrã durante uns segundos.
pub fn notify(content: core::fmt::Arguments<'_>) {
    let text = queue_notice(content);
    notifications::push(clock::local(), text.as_str().to_string());
    signal();
}

/// Mostra um aviso associado a um ficheiro que se abre ao clicar no centro de notificações.
pub fn notify_file(content: core::fmt::Arguments<'_>, path: &str) {
    let text = queue_notice(content);
    notifications::push_action(clock::local(), text.as_str().to_string(), path.to_string());
    signal();
}

/// Uma fotografia pedida à tarefa do ecrã, que é quem o sabe pintar.
enum Photo {
    Nobody,
    Wanted,
    Ready(Canvas),
}

static PHOTO: Mutex<Photo> = Mutex::new(Photo::Nobody);

/// O ecrã tal como está, mas sem o rato. `None` se não houver ecrã.
pub fn photograph() -> Option<Canvas> {
    if !is_running() {
        return None;
    }
    *PHOTO.lock() = Photo::Wanted;
    signal();
    for _ in 0..300 {
        scheduler::sleep_ms(10);
        let mut photo = PHOTO.lock();
        if matches!(*photo, Photo::Ready(_)) {
            let Photo::Ready(canvas) = core::mem::replace(&mut *photo, Photo::Nobody) else { return None };
            return Some(canvas);
        }
    }
    None
}

/// Tira uma fotografia ao ecrã e guarda-a. Devolve o nome do ficheiro.
pub fn save_photograph(path: Option<&str>) -> Result<String, fs::Error> {
    let photo = photograph().ok_or(fs::Error::NotFound)?;
    let path = path.map_or_else(|| capture_path("png"), String::from);
    let picture = picture_writer::png(photo.bounds().w as usize, photo.pixels(), false);
    film::save(&path, &picture)?;
    Ok(path)
}

/// O nome de uma captura nova, com o dia e a hora.
pub fn capture_path(kind: &str) -> String {
    alloc::format!("/capturas/{}.{kind}", Date(clock::local()).stamp())
}

/// Começa a gravar o ecrã, ou para se já se estava. `window` é o que só grava essa janela.
pub fn record(window: Option<WindowId>, path: Option<&str>) -> Result<Option<u32>, &'static str> {
    if let Some(number) = film::stop() {
        return Ok(Some(number));
    }
    let area = with(|desktop| match window {
        Some(id) => desktop.position(id).map_or(Rect::default(), |index| desktop.windows[index].frame().meet(&desktop.bounds)),
        None => desktop.bounds,
    });
    film::start(area.unwrap_or_default(), path).map(|()| None)
}

/// A mesma coisa, para quem não pode esperar: a tarefa do ecrã, por exemplo. `window` é o número da
/// janela, ou zero para o ecrã todo.
extern "C" fn camera(window: usize) {
    if let Err(reason) = record((window != 0).then_some(window as WindowId), None) {
        notify(format_args!("{reason}"));
    }
}

extern "C" fn photographer(_: usize) {
    sound::chirp(WAVE_NOISE, &[(4000, 0, 30), (6000, 70, 40)]);
    match save_photograph(None) {
        Ok(path) => notify_file(format_args!("Ficou em {path}"), &path),
        Err(error) => notify(format_args!("Nao guardei a fotografia: {}", files::explain(error))),
    }
}

fn take_notice() -> Option<Text<120>> {
    let _guard = IrqGuard::new();
    let notice = unsafe { core::ptr::replace(&raw mut NOTICE, Text::EMPTY) };
    (!notice.is_empty()).then_some(notice)
}

/// Há trabalho para a tarefa do ecrã.
static WORK: AtomicBool = AtomicBool::new(false);
/// Tarefa do ecrã; zero se não houver ecrã.
static TASK: AtomicU32 = AtomicU32::new(0);

/// As letras já pintadas, partilhadas por todas as apps. O ecrã tem as suas,
/// para nunca ter de esperar por uma app.
pub fn glyphs() -> MutexGuard<'static, Glyphs> {
    GLYPHS.lock()
}

/// Pinta outra vez a barra de cima.
pub fn refresh() {
    with(|desktop| desktop.damage(Rect { h: BAR, ..desktop.bounds }));
    signal();
}

/// Dá uma volta à tarefa do ecrã, mesmo sem nada para pintar.
pub fn nudge() {
    signal();
}

fn signal() {
    let _guard = IrqGuard::new();
    WORK.store(true, Ordering::Relaxed);
    scheduler::wake(&raw const WORK as usize);
}

/// Nome daquilo que uma janela espera, para o escalonador. Os endereços pares
/// são de coisas verdadeiras, por isso estes são ímpares.
fn window_address(id: WindowId) -> usize {
    id as usize * 2 + 1
}

/// Acorda a app desta janela, mesmo sem haver nenhum acontecimento.
pub fn wake_window(id: WindowId) {
    scheduler::wake(window_address(id));
}

/// Põe esta janela à frente das outras da mesa dela, restaurando-a se estava minimizada.
pub fn bring_forward(id: WindowId) {
    with(|desktop| {
        if let Some(index) = desktop.position(id).filter(|index| desktop.windows[*index].table == desktop.table) {
            desktop.restore(index);
        }
    });
    signal();
}

/// O mesmo, mas `writer` fica à frente dela e não perde o teclado, nem por um instante.
pub fn bring_behind(id: WindowId, writer: Option<WindowId>) {
    with(|desktop| {
        for id in [Some(id), writer].into_iter().flatten() {
            if let Some(index) = desktop.position(id).filter(|index| desktop.windows[*index].table == desktop.table) {
                desktop.restore(index);
            }
        }
    });
    signal();
}

/// Nos próximos milésimos, se esta janela for a da frente, as que se abrirem ficam por trás
/// dela: quem lá está a escrever continua a escrever.
pub fn keep_in_front(id: WindowId, time: u64) {
    with(|desktop| desktop.writer = Some((id, clock::milliseconds() + time)));
}

fn with<T>(action: impl FnOnce(&mut Desktop) -> T) -> Option<T> {
    DESKTOP.lock().as_mut().map(action)
}

/// Há uma ordem à espera desta janela.
pub fn send_order(id: WindowId) {
    with(|desktop| {
        if let Some(index) = desktop.position(id) {
            desktop.windows[index].send(Event::Order);
        }
    });
}

pub fn exists(id: WindowId) -> bool {
    with(|desktop| desktop.position(id)).flatten().is_some()
}

/// Destas janelas, a que está mais à frente nesta mesa.
pub fn nearest(among: &[WindowId]) -> Option<WindowId> {
    with(|desktop| {
        let table = desktop.table;
        desktop.windows.iter().rev().find(|window| window.table == table && among.contains(&window.id)).map(|window| window.id)
    })?
}

/// Encosta uma janela à esquerda e outra à direita, para se verem as duas.
pub fn put_side_by_side(left: WindowId, right: WindowId) {
    with(|desktop| {
        for (id, side) in [(left, Side::Left), (right, Side::Right)] {
            // Quem já a encostou a algum lado é porque a quer assim.
            if let Some(index) = desktop.position(id).filter(|index| desktop.windows[*index].small.is_none()) {
                desktop.lean(index, side, desktop.windows[index].area);
            }
        }
    });
    signal();
}

/// Se esta janela tem algo por ler: qualquer coisa, ou só um Escape ou o fechar.
pub fn is_wanted(id: WindowId, anything: bool) -> bool {
    let quits = |event: &Event| matches!(event, Event::Close | Event::Key(Key::Escape, _));
    with(|desktop| {
        let events = desktop.position(id).map(|index| &desktop.windows[index].events);
        events.is_none_or(|events| events.iter().any(|event| anything || quits(event)))
    })
    .unwrap_or(false)
}

pub fn set_layout(layout: Layout) {
    with(|desktop| desktop.keyboard.layout = layout);
}

pub fn layout() -> Layout {
    with(|desktop| desktop.keyboard.layout).unwrap_or(Layout::Portuguese)
}

/// Os caminhos dos programas que estão na barra de baixo.
pub fn pins() -> Vec<String> {
    with(|desktop| desktop.pins.iter().map(|pin| pin.path.clone()).collect()).unwrap_or_default()
}

/// Troca os programas da barra. Os que já lá estavam continuam a saber que estão abertos.
pub fn set_pins(mut new: Vec<Pin>) {
    with(|desktop| {
        desktop.damage(desktop.dock_and_label());
        for pin in &mut new {
            if let Some(old) = desktop.pins.iter_mut().find(|old| old.path == pin.path) {
                pin.tasks = core::mem::take(&mut old.tasks);
            }
        }
        desktop.pins = new;
        if let Grab::Pin { .. } = desktop.grab {
            desktop.grab = Grab::Nothing;
            desktop.damage(desktop.bounds);
        }
        desktop.damage(desktop.dock_and_label());
    });
    signal();
}

/// Esta tarefa está a correr um programa da barra.
pub fn pin_started(path: &str, task: Id) {
    with(|desktop| {
        if let Some(pin) = desktop.pins.iter_mut().find(|pin| pin.path == path) {
            pin.tasks.retain(|task| scheduler::is_alive(*task));
            pin.tasks.push(task);
        }
        desktop.damage(desktop.dock());
    });
    signal();
}

/// E já acabou.
pub fn pin_ended(task: Id) {
    with(|desktop| {
        desktop.pins.iter_mut().for_each(|pin| pin.tasks.retain(|other| *other != task));
        desktop.damage(desktop.dock());
    });
    signal();
}

/// À espera de a tarefa do ecrã o ir buscar.
static NEW_WALLPAPER: Mutex<Option<Canvas>> = Mutex::new(None);

/// Muda o fundo e guarda a escolha: um nome de `wallpaper::SCENES`, ou uma imagem.
pub fn set_wallpaper(name: &str) -> Result<(), &'static str> {
    let bounds = with(|desktop| desktop.bounds).ok_or("esta máquina não tem ecrã")?;
    let canvas = wallpaper::make(name, bounds)?;
    *NEW_WALLPAPER.lock() = Some(canvas);
    with(|desktop| desktop.damage(desktop.bounds));
    signal();
    wallpaper::choose(name).map_err(files::explain)
}

/// Arranca o ambiente de trabalho, se a VM tiver ecrã.
pub fn init() -> bool {
    let Some(mut screen) = Screen::open() else { return false };
    let mut front = Box::new(Canvas::new(screen.width, screen.height));
    if screen.attach(&front).is_none() {
        return false;
    }
    let bounds = front.bounds();
    let layout = settings::get("teclado").and_then(|name| Layout::from_name(&name)).unwrap_or(Layout::Portuguese);
    if let Some(name) = settings::get("tema") {
        let _ = set_theme(&name);
    }
    *DESKTOP.lock() = Some(Desktop {
        bounds,
        windows: Vec::new(),
        table: 0,
        next_id: 1,
        dirty: bounds,
        pointer: (bounds.w / 2, bounds.h / 2),
        pointed: None,
        hover: false,
        grab: Grab::Nothing,
        landing: None,
        keyboard: Keyboard::new(layout),
        held: Vec::new(),
        last_click: (0, 0),
        posing: false,
        notice: None,
        pins: Vec::new(),
        early: None,
        menu: None,
        notices_open: false,
        help_open: false,
        writer: None,
    });
    front.fill(bounds, 0);
    // A placa lê estes pontos para sempre: nunca podem ser libertados.
    let parts = Box::into_raw(Box::new((screen, front)));
    match scheduler::spawn("ecra", run, parts as usize) {
        Some(id) => TASK.store(id, Ordering::Relaxed),
        None => return false,
    }
    true
}

pub fn is_running() -> bool {
    TASK.load(Ordering::Relaxed) != 0
}

/// O kernel parou: diz porquê no ecrã. Recomeça a placa do zero, porque a tarefa
/// do ecrã pode ter ficado a meio de um pedido.
pub fn show_crash(text: &str) {
    if !is_running() {
        return;
    }
    let Some(mut screen) = Screen::open() else { return };
    let mut canvas = Canvas::new(screen.width, screen.height);
    let mut letters = Glyphs::new();
    let bounds = canvas.bounds();
    canvas.fill(bounds, 0x2a1420);
    let panel = bounds.grow(-60);
    canvas.rounded(panel, 16, 0x3a1b2b, 255);
    let title = Style::new(40, 0xffffff).bold();
    let mut y = panel.y + 32;
    canvas.text(&mut letters, panel.x + 36, y, "O vibeOS parou", title);
    y += 56;
    canvas.text(&mut letters, panel.x + 36, y, "Os ficheiros já guardados estão bem. Desliga e volta a ligar.", Style::new(20, 0xf0b8c8));
    y += 48;
    let letter = Style::new(16, theme::TEXT);
    let columns = ((panel.w - 72) / letter.width("0")).max(1) as usize;
    for line in text.trim().lines() {
        let line: Vec<char> = line.chars().collect();
        // Uma linha comprida continua na de baixo.
        for part in line.chunks(columns) {
            let part: String = part.iter().collect();
            canvas.text(&mut letters, panel.x + 36, y, &part, letter);
            y += 22;
        }
    }
    if screen.attach(&canvas).is_some() {
        screen.show(bounds);
    }
    // A placa continua a ler estes pontos.
    core::mem::forget(canvas);
}

extern "C" fn run(parts: usize) {
    let (screen, front) = unsafe { &mut *(parts as *mut (Screen, Box<Canvas>)) };
    let mut inputs = input::open(|base| {
        virtio::acknowledge(base);
        signal();
    });
    // Uma imagem que já não exista não pode deixar o ecrã sem fundo.
    let bounds = front.bounds();
    let first = wallpaper::make(&wallpaper::chosen(), bounds).or_else(|_| wallpaper::make(SCENES[0].name, bounds));
    let mut wallpaper = first.unwrap_or_else(|_| Canvas::new(bounds.w, bounds.h));
    apps::pinned::load();
    let mut letters = Glyphs::new();
    let mut last_second = 0;
    let mut last_notices = notifications::count();
    // O que está por baixo do sinal de que se está a gravar, e onde.
    let mut mark: Option<(Canvas, Rect)> = None;
    loop {
        {
            let _guard = IrqGuard::new();
            if !WORK.swap(false, Ordering::Relaxed) {
                scheduler::wait_on(&raw const WORK as usize, Some(scheduler::deadline(500)));
                WORK.store(false, Ordering::Relaxed);
            }
        }
        let mut events = Vec::new();
        inputs.iter_mut().for_each(|source| source.read(|event| events.push(event)));
        let orders: Vec<Order> = events.into_iter().filter_map(|event| with(|desktop| desktop.handle(event))?).collect();
        for order in orders {
            match order {
                Order::App(index) => apps::launch(index),
                Order::Pin(path) => apps::pinned::launch(&path),
                Order::Search => apps::search(),
                Order::Named(name) => drop(apps::launch_named(name)),
                Order::Edit(path) => apps::open_file(&path),
                Order::Unpin(path) => {
                    if let Err(reason) = apps::pinned::unpin(&path) {
                        notify(format_args!("{reason}"));
                    }
                }
                Order::Arrange => {
                    if let Err(reason) = apps::pinned::arrange() {
                        notify(format_args!("{reason}"));
                    }
                }
                Order::Photograph => drop(scheduler::spawn("fotografia", photographer, 0)),
                Order::Record(window) => drop(scheduler::spawn("camara", camera, window as usize)),
            }
        }
        if let Some(new) = NEW_WALLPAPER.lock().take() {
            wallpaper = new;
        }
        let second = clock::date();
        let notices_count = notifications::count();
        let shown = with(|desktop| {
            desktop.bury_the_dead();
            desktop.update_notice();
            if second != last_second {
                desktop.damage(Rect { h: BAR, ..desktop.bounds });
            }
            if notices_count != last_notices {
                desktop.damage(desktop.notices_area());
                if desktop.notices_open {
                    desktop.damage(desktop.notices_panel_max_area().grow(SHADOW));
                }
            }
            let mut photo = PHOTO.lock();
            if matches!(*photo, Photo::Wanted) {
                let mut canvas = Canvas::new(desktop.bounds.w, desktop.bounds.h);
                desktop.posing = true;
                desktop.compose(&mut canvas, &wallpaper, &mut letters);
                desktop.posing = false;
                *photo = Photo::Ready(canvas);
            }
            drop(photo);
            let mut area = core::mem::take(&mut desktop.dirty).meet(&desktop.bounds);
            // O sinal de que se está a gravar não aparece no filme: tira-se, e volta a pôr-se.
            if let Some((under, place)) = mark.take() {
                front.set_clip(desktop.bounds);
                front.copy(&under, place.x, place.y);
                area = if film::since().is_none() { area.join(&place) } else { area };
            }
            if !area.is_empty() {
                front.set_clip(area);
                desktop.compose(front, &wallpaper, &mut letters);
            }
            film::watch(front, area);
            if let Some(time) = film::since() {
                let place = desktop.film_area();
                let mut under = Canvas::new(place.w, place.h);
                under.copy(front, -place.x, -place.y);
                front.set_clip(desktop.bounds);
                draw_film(front, &mut letters, place, time);
                front.set_clip(place);
                draw_pointer(front, desktop.pointer, 0);
                mark = Some((under, place));
            }
            area
        });
        last_second = second;
        last_notices = notices_count;
        // Mostrar já sem prender as janelas: a placa pode demorar.
        if let Some(area) = shown {
            screen.show(area);
        }
    }
}

impl Desktop {
    fn damage(&mut self, area: Rect) {
        self.dirty = self.dirty.join(&area);
    }

    fn position(&self, id: WindowId) -> Option<usize> {
        self.windows.iter().position(|window| window.id == id)
    }

    fn damage_window(&mut self, index: usize) {
        if self.windows[index].table == self.table && !self.windows[index].minimized {
            self.damage(self.windows[index].frame().grow(SHADOW));
        }
    }

    /// O número da primeira janela desta mesa.
    fn first(&self) -> usize {
        self.windows.iter().take_while(|window| window.table != self.table).count()
    }

    /// A janela da frente visível.
    fn front(&mut self) -> Option<&mut WindowState> {
        self.windows.last_mut().filter(|window| window.table == self.table && !window.minimized)
    }

    /// Passa para outra mesa, com a janela da frente atrás se `carry`.
    fn go_to_table(&mut self, table: usize, carry: bool) {
        if table >= TABLES || table == self.table {
            return;
        }
        if let Some(window) = self.bare() {
            window.send(Event::Close);
        } else if let Some(window) = self.front().filter(|_| carry) {
            window.table = table;
        }
        self.grab = Grab::Nothing;
        self.landing = None;
        self.menu = None;
        self.close_notices();
        self.close_help();
        self.table = table;
        // Sem trocar a ordem das que ficam juntas; a que se trouxe já era a última.
        self.windows.sort_by_key(|window| window.table == table);
        self.damage(self.bounds);
    }

    /// Os botões das mesas, ao meio da barra de cima.
    fn table_button(&self, table: usize) -> Rect {
        const WIDTH: i32 = 26;
        Rect::new(self.bounds.w / 2 + (2 * table as i32 - TABLES as i32) * WIDTH / 2, 0, WIDTH, BAR)
    }

    /// Onde se diz que janelas há: a barra de cima e os pontos da doca.
    fn damage_names(&mut self) {
        self.damage(Rect { h: BAR, ..self.bounds });
        self.damage(self.dock());
    }

    fn dock(&self) -> Rect {
        let mut width = (APPS.len() + self.pins.len()) as i32 * (ICON + DOCK_GAP) + DOCK_GAP;
        if !self.pins.is_empty() {
            width += DOCK_GAP;
        }
        Rect::new((self.bounds.w - width) / 2, self.bounds.h - ICON - 2 * DOCK_GAP - 8, width, ICON + 2 * DOCK_GAP)
    }

    /// A barra e o sítio por cima dela onde aparece o nome de cada ícone.
    fn dock_and_label(&self) -> Rect {
        let dock = self.dock();
        Rect { y: dock.y - LABEL - 8, h: dock.h + LABEL + 8, ..dock }.grow(SHADOW)
    }

    /// Primeiro as apps, e depois de um risco os programas do utilizador.
    fn dock_icon(&self, index: usize) -> Rect {
        let dock = self.dock();
        let line = if index < APPS.len() { 0 } else { DOCK_GAP };
        Rect::new(dock.x + DOCK_GAP + line + index as i32 * (ICON + DOCK_GAP), dock.y + DOCK_GAP, ICON, ICON)
    }

    /// O ícone da barra por baixo do rato.
    fn pointed_icon(&self) -> Option<usize> {
        let (x, y) = self.pointer;
        let count = APPS.len() + self.pins.len();
        (0..count).find(|index| self.dock().contains(x, y) && self.dock_icon(*index).grow(DOCK_GAP / 2).contains(x, y))
    }

    /// Onde as janelas podem estar.
    fn free_area(&self) -> Rect {
        Rect::new(0, BAR, self.bounds.w, self.dock().y - BAR - 6)
    }

    fn notice_area(&self) -> Rect {
        let letters = self.notice.map_or(0, |(text, _)| text.as_str().chars().count()) as i32;
        let width = letters * 8 + 40;
        Rect::new(self.bounds.w - width - 16, BAR + 12, width, 40)
    }

    fn update_notice(&mut self) {
        let now = clock::milliseconds();
        let new = take_notice().map(|text| (text, now + NOTICE_MS));
        let over = self.notice.is_some_and(|(_, until)| now >= until);
        if new.is_some() || over {
            self.damage(self.notice_area());
            self.notice = new;
            if new.is_some() {
                sound::chirp(WAVE_SINE, &[(880, 0, 120), (660, 120, 200)]);
                self.damage(self.notices_area());
                if self.notices_open {
                    self.damage(self.notices_panel_max_area().grow(SHADOW));
                }
            }
            self.damage(self.notice_area());
        }
    }

    /// Tira do ecrã as janelas de tarefas que acabaram sem as fechar.
    fn bury_the_dead(&mut self) {
        for index in (0..self.windows.len()).rev() {
            if !scheduler::is_alive(self.windows[index].owner) {
                self.close(index);
            }
        }
    }

    fn close(&mut self, index: usize) {
        self.damage_window(index);
        self.damage_names();
        self.windows.remove(index);
        if let Some(last) = self.windows.len().checked_sub(1) {
            self.damage_window(last);
        }
    }

    fn raise(&mut self, index: usize) {
        if index + 1 < self.windows.len() {
            self.damage_window(self.windows.len() - 1);
            let window = self.windows.remove(index);
            self.windows.push(window);
            self.damage_window(self.windows.len() - 1);
            self.damage_names();
        }
    }

    /// Esconde a janela sem a fechar, passando-a para o fundo da mesa atual.
    fn minimize(&mut self, index: usize) {
        if self.windows[index].minimized || self.windows[index].bare {
            return;
        }
        let id = self.windows[index].id;
        let grabbed = matches!(
            self.grab,
            Grab::Move { window, .. } | Grab::Resize { window, .. } | Grab::Content { window } if window == id
        );
        if grabbed {
            self.grab = Grab::Nothing;
            if self.landing.take().is_some() {
                self.damage(self.free_area());
            }
        }
        self.damage_window(index);
        self.windows[index].minimized = true;
        let first = self.first();
        if index > first {
            let window = self.windows.remove(index);
            self.windows.insert(first, window);
        }
        if let Some(last) = self.windows.len().checked_sub(1) {
            self.damage_window(last);
        }
        self.damage_names();
        self.follow();
    }

    /// Mostra a janela se estava minimizada e põe-na à frente.
    fn restore(&mut self, index: usize) {
        let was_minimized = core::mem::replace(&mut self.windows[index].minimized, false);
        if index + 1 < self.windows.len() {
            self.raise(index);
            self.follow();
        } else if was_minimized {
            self.damage_window(index);
            self.damage_names();
            self.follow();
        }
    }

    /// A janela da frente, se for das que não têm barra.
    fn bare(&mut self) -> Option<&mut WindowState> {
        self.front().filter(|window| window.bare)
    }

    /// Devolve o que se pediu e que não é para nenhuma janela.
    fn handle(&mut self, input: Input) -> Option<Order> {
        match input {
            Input::Key(code, true) if self.menu.is_some() => return self.menu_key(code),
            Input::Key(SPACE, true) if self.keyboard.ctrl => return self.search(),
            Input::Key(code, down) => self.key(code, down),
            Input::MoveTo(x, y) => {
                let scale = |value: Option<i32>, size: i32, old: i32| {
                    value.map_or(old, |value| (i64::from(value) * i64::from(size) / 1_000_000) as i32)
                };
                let place = (scale(x, self.bounds.w, self.pointer.0), scale(y, self.bounds.h, self.pointer.1));
                self.move_pointer(place);
            }
            Input::MoveBy(x, y) => self.move_pointer((self.pointer.0 + x, self.pointer.1 + y)),
            Input::Left(true) if self.menu.is_some() => return self.choose(),
            Input::Left(true) => return self.press(),
            Input::Right => self.press_right(),
            Input::Left(false) => {
                let order = self.release();
                self.follow();
                return order;
            }
            Input::Wheel(steps) if self.volume_area().contains(self.pointer.0, self.pointer.1) => {
                self.adjust_volume(steps * 5);
            }
            Input::Wheel(steps) => {
                let (x, y) = self.pointer;
                if let Some(window) = self.windows.iter_mut().rev().find(|window| window.table == self.table && !window.minimized && window.frame().contains(x, y)) {
                    window.send(Event::Wheel(steps));
                }
            }
        }
        None
    }

    /// Abre a janela de procurar, ou fecha-a se já lá estiver.
    fn search(&mut self) -> Option<Order> {
        self.close_help();
        match self.bare() {
            Some(window) => {
                window.send(Event::Close);
                None
            }
            None => {
                self.early = Some((Vec::new(), clock::milliseconds() + 1_000));
                Some(Order::Search)
            }
        }
    }

    fn key(&mut self, code: u16, down: bool) {
        const ESCAPE: u16 = 1;
        const N_KEY: u16 = 49;
        const F1: u16 = 59;
        const F4: u16 = 62;
        const F12: u16 = 88;
        const PRINT_SCREEN: u16 = 99;
        if down && code == ESCAPE && self.notices_open {
            self.close_notices();
            return;
        }
        if down && code == ESCAPE && self.help_open {
            self.close_help();
            return;
        }
        if down && code == F1 && !self.keyboard.ctrl && !self.keyboard.alt {
            self.toggle_help();
            return;
        }
        if matches!(code, F12 | PRINT_SCREEN) {
            if down && self.keyboard.shift {
                scheduler::spawn("camara", camera, 0);
            } else if down {
                scheduler::spawn("fotografia", photographer, 0);
            }
            return;
        }
        if down && self.keyboard.alt && !self.keyboard.ctrl {
            if code == N_KEY {
                self.toggle_notices();
                return;
            }
            let vol_up = matches!(code, 13 | 78)
                || (self.keyboard.layout == Layout::Portuguese
                    && ((code == 26 && !self.keyboard.shift) || (code == 11 && self.keyboard.shift)));
            let vol_down = matches!(code, 12 | 53 | 74);
            if vol_up {
                self.adjust_volume(5);
                return;
            }
            if vol_down {
                self.adjust_volume(-5);
                return;
            }
        }
        let (up, left, right, below, m) = (103, 105, 106, 108, 50);
        if down && self.keyboard.alt && self.keyboard.ctrl && matches!(code, 105 | 106) {
            let table = if code == left { self.table.wrapping_sub(1) } else { self.table + 1 };
            return self.go_to_table(table, self.keyboard.shift);
        }
        let last = self.windows.iter().rposition(|window| !window.bare && window.table == self.table && !window.minimized);
        if let (true, true, false, Some(last)) = (down, self.keyboard.alt, self.keyboard.ctrl, last) {
            if code == up {
                let full = self.side(Side::Everything);
                if self.windows[last].small.is_some() && self.windows[last].area == full {
                    return self.stand(last);
                }
                return self.lean(last, Side::Everything, self.windows[last].area);
            }
            let side = [(left, Side::Left), (right, Side::Right)].into_iter().find(|(key, _)| *key == code);
            if let Some((_, side)) = side {
                return self.lean(last, side, self.windows[last].area);
            }
            if code == below {
                return self.stand(last);
            }
            if code == m {
                return self.minimize(last);
            }
        }
        if let Some(index) = self.held.iter().position(|(other, ..)| !down && *other == code) {
            let (_, id, key) = self.held.swap_remove(index);
            if let Some(index) = self.position(id) {
                self.windows[index].send(Event::Lift(key));
            }
        }
        let keys = self.keyboard.press(code, down);
        let shift = self.keyboard.shift;
        if down && (self.keyboard.alt || self.keyboard.ctrl) && code == keyboard::TAB {
            if let Some(window) = self.bare() {
                window.send(Event::Close);
            } else if self.first() < self.windows.len() {
                self.restore(self.first());
            }
            return;
        }
        if down && self.keyboard.alt && code == F4 {
            if self.front().is_some() {
                let last = self.windows.len() - 1;
                self.ask_to_close(last);
            }
            return;
        }
        if let Some((early, _)) = self.early.as_mut().filter(|(_, end)| clock::milliseconds() < *end) {
            early.extend(keys.into_iter().flatten().map(|key| Event::Key(key, shift)));
            return;
        }
        let is_new = self.held.iter().all(|(other, ..)| *other != code);
        if let Some(window) = self.windows.last_mut().filter(|window| window.table == self.table && !window.minimized) {
            if let (Some(key), true) = (keys[0], is_new) {
                self.held.push((code, window.id, key));
            }
            keys.into_iter().flatten().for_each(|key| window.send(Event::Key(key, shift)));
        }
    }

    fn damage_menu(&mut self) {
        if let Some(menu) = &self.menu {
            let area = menu.area.grow(SHADOW);
            self.damage(area);
        }
    }

    fn open_menu<N: Into<Cow<'static, str>>>(&mut self, (x, y): (i32, i32), limits: Rect, items: Vec<(N, Action)>) {
        self.damage_menu();
        self.menu = Some(Menu::new(x, y, limits, items));
        self.damage_menu();
    }

    /// Fecha o menu e faz o que estiver escolhido, se estiver alguma coisa.
    fn choose(&mut self) -> Option<Order> {
        self.damage_menu();
        match self.menu.take()?.take()? {
            Action::Order(Order::Search) => return self.search(),
            Action::Order(order) => return Some(order),
            Action::Carry(table) => self.go_to_table(table, true),
            Action::Nothing => {}
            Action::Send(id, event) => {
                let index = self.position(id)?;
                self.windows[index].send(event);
            }
            Action::Lean(id, side) => {
                let index = self.position(id)?;
                self.lean(index, side, self.windows[index].area);
            }
            Action::Stand(id) => {
                let index = self.position(id)?;
                self.stand(index);
            }
            Action::Close(id) => {
                let index = self.position(id)?;
                self.ask_to_close(index);
            }
        }
        None
    }

    fn menu_key(&mut self, code: u16) -> Option<Order> {
        const ENTER: [u16; 2] = [28, 96];
        // Os shifts, o ctrl e o alt não contam.
        const QUIET: [u16; 6] = [42, 54, 29, 97, 56, 100];
        let menu = self.menu.as_mut()?;
        match code {
            103 | 108 => menu.step(code == 108),
            code if ENTER.contains(&code) => return self.choose(),
            code if QUIET.contains(&code) => {
                self.key(code, true);
                return None;
            }
            _ => {
                self.damage_menu();
                self.menu = None;
            }
        }
        self.damage_menu();
        None
    }

    /// O botão direito: cada sítio tem o seu menu.
    fn press_right(&mut self) {
        let (x, y) = self.pointer;
        if self.menu.is_some() {
            self.damage_menu();
            self.menu = None;
        }
        self.close_notices();
        self.close_help();
        if !matches!(self.grab, Grab::Nothing) || self.bare().is_some() {
            return;
        }
        let (free, dock) = (self.free_area(), self.dock());
        if dock.contains(x, y) {
            let Some(index) = self.pointed_icon() else { return };
            let items = match index.checked_sub(APPS.len()) {
                Some(pin) => {
                    let path = || self.pins[pin].path.clone();
                    let edit = [("Abrir", Order::Pin(path())), ("Mudar o programa", Order::Edit(path())), ("Tirar da barra", Order::Unpin(path()))];
                    edit.into_iter().map(|(name, order)| (name, Action::Order(order))).collect()
                }
                None => {
                    let name = APPS[index].name;
                    let mut items = alloc::vec![("Abrir", Action::Order(Order::App(index)))];
                    if let Some(window) = self.windows.iter().rev().find(|window| window.title.starts_with(name)) {
                        items.push(("Fechar", Action::Close(window.id)));
                    }
                    items
                }
            };
            return self.open_menu((x, dock.y), Rect { h: dock.y - 8 - free.y, ..free }, items);
        }
        if !free.contains(x, y) {
            return;
        }
        let Some(index) = self.windows.iter().rposition(|window| window.table == self.table && !window.minimized && window.frame().contains(x, y)) else {
            let items = alloc::vec![
                ("Procurar", Action::Order(Order::Search)),
                ("Ficheiros", Action::Order(Order::Named("Ficheiros"))),
                ("Terminal", Action::Order(Order::Named("Terminal"))),
                ("", Action::Nothing),
                ("Mudar o fundo", Action::Order(Order::Named("Definições"))),
                ("Fotografar o ecrã", Action::Order(Order::Photograph)),
                (if film::since().is_some() { "Parar de gravar" } else { "Gravar o ecrã" }, Action::Order(Order::Record(0))),
            ];
            return self.open_menu((x, y), free, items);
        };
        self.raise(index);
        let window = self.windows.last_mut().expect("acabou de ir para a frente");
        let (id, area) = (window.id, window.area);
        if !window.title_bar().contains(x, y) {
            return window.send(Event::Menu(x - area.x, y - area.y));
        }
        let size = if window.small.is_some() { ("Voltar ao tamanho dela", Action::Stand(id)) } else { ("Ocupar o ecrã", Action::Lean(id, Side::Everything)) };
        let mut items = alloc::vec![size, ("Encostar à esquerda", Action::Lean(id, Side::Left)), ("Encostar à direita", Action::Lean(id, Side::Right)), ("", Action::Nothing)];
        let names = ["Levar para a mesa 1", "Levar para a mesa 2", "Levar para a mesa 3"];
        items.extend(names.into_iter().enumerate().filter(|(table, _)| *table != self.table).map(|(table, name)| (name, Action::Carry(table))));
        let film = if film::since().is_some() { "Parar de gravar" } else { "Gravar esta janela" };
        items.extend([("", Action::Nothing), (film, Action::Order(Order::Record(id))), ("Fechar", Action::Close(id))]);
        self.open_menu((x, y), free, items);
    }

    /// A janela com o rato por cima do que ela mostra, se não houver nada à frente.
    fn window_under(&self) -> Option<usize> {
        let (x, y) = self.pointer;
        if self.menu.is_some() || !matches!(self.grab, Grab::Nothing) || self.dock().contains(x, y) {
            return None;
        }
        let index = self.windows.iter().rposition(|window| window.table == self.table && !window.minimized && (window.frame().contains(x, y) || window.grip().contains(x, y)))?;
        let window = &self.windows[index];
        (window.area.contains(x, y) && !window.grip().contains(x, y)).then_some(index)
    }

    /// Diz às janelas que querem saber por onde anda o rato.
    fn follow(&mut self) {
        let under = self.window_under().filter(|index| self.windows[*index].pointer.is_some());
        let id = under.map(|index| self.windows[index].id);
        let left = core::mem::replace(&mut self.pointed, id).filter(|left| Some(*left) != id);
        if let Some(index) = left.and_then(|left| self.position(left)) {
            self.windows[index].send(Event::Point(-1, -1));
        }
        if let Some(index) = under {
            let (x, y) = self.pointer;
            let window = &mut self.windows[index];
            window.send(Event::Point(x - window.area.x, y - window.area.y));
        }
    }

    fn move_pointer(&mut self, (x, y): (i32, i32)) {
        let place = (x.clamp(0, self.bounds.w - 1), y.clamp(0, self.bounds.h - 1));
        if place == self.pointer {
            return;
        }
        let old = core::mem::replace(&mut self.pointer, place);
        self.damage(pointer_area(old));
        self.damage(pointer_area(place));
        // Um ícone da doca acende-se quando o rato lhe passa por cima.
        let dock = self.dock();
        if dock.contains(x, y) || self.hover {
            self.hover = dock.contains(x, y);
            self.damage(self.dock_and_label());
        }
        if self.menu.as_mut().is_some_and(|menu| menu.point(place.0, place.1)) {
            self.damage_menu();
        }
        let (x, y) = place;
        self.follow();
        match self.grab {
            Grab::Nothing => {}
            Grab::Move { window, dx, dy, from } => {
                let Some(index) = self.position(window) else { return };
                if let (Some(small), area) = (self.windows[index].small, self.windows[index].area) {
                    // Estava encostada: descola-se, com o rato no mesmo sítio do título.
                    // Um clique que treme não conta.
                    if (x - dx - area.x).abs().max((y - dy - area.y).abs()) < 6 {
                        return;
                    }
                    let dx = dx * small.w / area.w;
                    self.windows[index].small = None;
                    self.set_area(index, Rect { x: x - dx, ..small });
                    self.grab = Grab::Move { window, dx, dy, from };
                }
                let landing = match (x, y) {
                    (..=2, _) => Some(Side::Left),
                    (x, _) if x >= self.bounds.w - 3 => Some(Side::Right),
                    (_, ..=4) => Some(Side::Everything),
                    _ => None,
                };
                if landing != self.landing {
                    self.damage(self.free_area());
                    self.landing = landing;
                }
                // Quem arrasta não está a fazer um duplo clique.
                self.last_click = (0, 0);
                self.damage_window(index);
                let limits = self.free_area();
                let area = &mut self.windows[index].area;
                // A barra do título fica sempre à mão.
                area.x = (x - dx).clamp(60 - area.w, limits.right() - 60);
                area.y = (y - dy).clamp(limits.y + TITLE_HEIGHT, limits.bottom());
                self.damage_window(index);
            }
            Grab::Resize { window, dx, dy } => {
                let Some(index) = self.position(window) else { return };
                let area = self.windows[index].area;
                self.windows[index].small = None;
                let (w, h) = ((x + dx - area.x).max(MIN_WIDTH), (y + dy - area.y).max(MIN_HEIGHT));
                self.set_area(index, Rect { w, h, ..area });
            }
            Grab::Content { window } => {
                if let Some(index) = self.position(window) {
                    let window = &mut self.windows[index];
                    window.send(Event::Drag(x - window.area.x, y - window.area.y));
                }
            }
            Grab::Pin { index, dx, dy, lifted } => {
                let icon = self.dock_icon(APPS.len() + index);
                if !lifted && (x - dx - icon.x).abs().max((y - dy - icon.y).abs()) < 6 {
                    return;
                }
                self.damage(floating(old, dx, dy));
                self.damage(floating(place, dx, dy));
                self.damage(self.dock_and_label());
                // Por cima de outro programa, trocam de lugar.
                let over = self.pointed_icon().and_then(|icon| icon.checked_sub(APPS.len())).unwrap_or(index);
                let pin = self.pins.remove(index);
                self.pins.insert(over, pin);
                self.grab = Grab::Pin { index: over, dx, dy, lifted: true };
            }
        }
    }

    fn set_area(&mut self, index: usize, area: Rect) {
        self.damage_window(index);
        let window = &mut self.windows[index];
        let resized = (window.area.w, window.area.h) != (area.w, area.h);
        window.area = area;
        if resized {
            window.send(Event::Resized);
        }
        self.damage_window(index);
    }

    fn press(&mut self) -> Option<Order> {
        let (x, y) = self.pointer;
        if self.notices_area().contains(x, y) {
            self.toggle_notices();
            return None;
        }
        if self.notices_open {
            if self.notices_clear_button().contains(x, y) {
                notifications::clear();
                self.damage(self.notices_area());
                self.damage(self.notices_panel_max_area().grow(SHADOW));
                return None;
            }
            let items = notifications::list();
            if self.notices_panel_area(items.len()).contains(x, y) {
                for (row, notice) in items.iter().take(NOTICES_MAX_ROWS).enumerate() {
                    if self.notices_row_area(row).contains(x, y) {
                        if let Some(path) = notice.action_path.clone() {
                            self.close_notices();
                            return Some(Order::Edit(path));
                        }
                        break;
                    }
                }
                return None;
            }
            self.close_notices();
            return None;
        }
        if self.help_open {
            if !self.help_panel_area().contains(x, y) {
                self.close_help();
            }
            return None;
        }
        if self.logo().contains(x, y) || self.search_button().contains(x, y) {
            return self.search();
        }
        if let Some(window) = self.bare().filter(|window| !window.area.contains(x, y)) {
            window.send(Event::Close);
        }
        if let Some(table) = (0..TABLES).find(|table| self.table_button(*table).contains(x, y)) {
            self.go_to_table(table, false);
            return None;
        }
        if film::since().is_some() && self.film_area().contains(x, y) {
            return Some(Order::Record(0));
        }
        if self.volume_area().contains(x, y) {
            let (volume, muted) = sound::volume();
            self.set_volume(volume, !muted);
            return None;
        }
        if self.dock().contains(x, y) {
            let index = self.pointed_icon()?;
            let icon = self.dock_icon(index);
            let Some(pin) = index.checked_sub(APPS.len()) else {
                let name = APPS[index].name;
                if let Some(window) = self.windows.iter().rposition(|window| window.table == self.table && window.minimized && window.title.starts_with(name)) {
                    self.restore(window);
                    return None;
                }
                return Some(Order::App(index));
            };
            self.grab = Grab::Pin { index: pin, dx: x - icon.x, dy: y - icon.y, lifted: false };
            return None;
        }
        let hit = |window: &WindowState| window.table == self.table && !window.minimized && (window.frame().contains(x, y) || window.grip().contains(x, y));
        let index = self.windows.iter().rposition(hit)?;
        self.raise(index);
        let index = self.windows.len() - 1;
        let window = &mut self.windows[index];
        let (id, area) = (window.id, window.area);
        let [close, zoom, minimize] = window.buttons();
        if close.contains(x, y) {
            self.ask_to_close(index);
        } else if zoom.contains(x, y) {
            self.zoom(index);
        } else if minimize.contains(x, y) {
            self.minimize(index);
        } else if window.title_bar().contains(x, y) {
            let now = clock::milliseconds();
            if self.last_click.1 == id && now - self.last_click.0 < 400 {
                self.last_click = (0, 0);
                self.zoom(index);
            } else {
                self.last_click = (now, id);
                self.grab = Grab::Move { window: id, dx: x - area.x, dy: y - area.y, from: area };
            }
        } else if window.grip().contains(x, y) {
            self.grab = Grab::Resize { window: id, dx: area.right() - x, dy: area.bottom() - y };
        } else {
            window.send(Event::Press(x - area.x, y - area.y));
            self.grab = Grab::Content { window: id };
        }
        None
    }

    /// O programa da barra que se está a arrastar.
    fn lifted(&self) -> Option<usize> {
        match self.grab {
            Grab::Pin { index, lifted: true, .. } => Some(index),
            _ => None,
        }
    }

    /// Se o que se tirou da barra já está longe dela.
    fn is_far(&self) -> bool {
        self.pointer.1 < self.dock().y - LABEL
    }

    fn release(&mut self) -> Option<Order> {
        if let (Some(side), Grab::Move { window, from, .. }) = (self.landing.take(), self.grab) {
            self.damage(self.free_area());
            if let Some(index) = self.position(window) {
                self.lean(index, side, from);
            }
        }
        if let Grab::Content { window } = self.grab {
            if let Some(index) = self.position(window) {
                let (x, y) = self.pointer;
                let window = &mut self.windows[index];
                window.send(Event::Release(x - window.area.x, y - window.area.y));
            }
        }
        match core::mem::replace(&mut self.grab, Grab::Nothing) {
            Grab::Pin { index, lifted: false, .. } => {
                let tasks = &self.pins[index].tasks;
                if let Some(window) = self.windows.iter().rposition(|window| window.table == self.table && window.minimized && tasks.contains(&window.owner)) {
                    self.restore(window);
                    return None;
                }
                Some(Order::Pin(self.pins[index].path.clone()))
            }
            Grab::Pin { index, dx, dy, .. } => {
                self.damage(floating(self.pointer, dx, dy));
                self.damage(self.dock_and_label());
                Some(if self.is_far() { Order::Unpin(self.pins[index].path.clone()) } else { Order::Arrange })
            }
            _ => None,
        }
    }

    /// O conteúdo de uma janela encostada a este lado.
    fn side(&self, side: Side) -> Rect {
        let free = self.free_area();
        let half = free.w / 2;
        let (x, w) = match side {
            Side::Left => (0, half - 1),
            Side::Right => (half + 1, free.w - half - 1),
            Side::Everything => (0, free.w),
        };
        Rect::new(free.x + x, free.y + TITLE_HEIGHT, w, free.h - TITLE_HEIGHT)
    }

    /// Encosta uma janela a um lado. `from` é para onde volta depois.
    fn lean(&mut self, index: usize, side: Side, from: Rect) {
        self.windows[index].small.get_or_insert(from);
        self.set_area(index, self.side(side));
    }

    /// Volta a pô-la como estava antes de a encostarem.
    fn stand(&mut self, index: usize) {
        if let Some(small) = self.windows[index].small.take() {
            self.set_area(index, small);
        }
    }

    /// Ocupa o ecrã todo, ou volta ao tamanho anterior.
    fn zoom(&mut self, index: usize) {
        if self.windows[index].small.is_some() {
            self.stand(index);
        } else {
            self.lean(index, Side::Everything, self.windows[index].area);
        }
    }

    /// À primeira pede com jeito. Se a app não ligar, à segunda acaba com ela.
    fn ask_to_close(&mut self, index: usize) {
        let window = &mut self.windows[index];
        if window.closing {
            scheduler::kill(window.owner);
        } else {
            window.closing = true;
            window.send(Event::Close);
        }
    }

    /// Pinta o que está dentro do recorte de `front`, de trás para a frente.
    fn compose(&self, front: &mut Canvas, wallpaper: &Canvas, glyphs: &mut Glyphs) {
        front.copy(wallpaper, 0, 0);
        for (index, window) in self.windows.iter().enumerate().skip(self.first()) {
            if !window.minimized {
                draw_window(front, glyphs, window, index + 1 == self.windows.len());
            }
        }
        if let Some(side) = self.landing {
            let area = self.side(side);
            let area = Rect { y: area.y - TITLE_HEIGHT, h: area.h + TITLE_HEIGHT, ..area };
            front.rounded(area.grow(-6), 10, theme::ACCENT, 90);
        }
        self.draw_dock(front, glyphs);
        self.draw_bar(front, glyphs);
        if self.notices_open {
            self.draw_notices_panel(front, glyphs);
        } else if let Some((text, _)) = &self.notice {
            let area = self.notice_area();
            front.rounded(area, 10, 0x3a2f1c, 255);
            front.rounded(Rect { w: 6, ..area }, 3, theme::WARNING, 255);
            front.text(glyphs, area.x + 20, area.y + 12, text.as_str(), Style::new(16, theme::TEXT));
        }
        if self.help_open {
            self.draw_help_panel(front, glyphs);
        }
        if let Some(menu) = &self.menu {
            menu.draw(front, glyphs);
        }
        if !self.posing {
            let shape = self.window_under().and_then(|index| self.windows[index].pointer).unwrap_or(0);
            draw_pointer(front, self.pointer, shape);
        }
    }

    /// O nome do sistema na barra: carregar nele também procura.
    fn logo(&self) -> Rect {
        Rect::new(0, 0, 76, BAR)
    }

    fn search_button(&self) -> Rect {
        Rect::new(82, 3, 86, BAR - 6)
    }

    /// O botão do centro de notificações na barra de cima.
    fn notices_area(&self) -> Rect {
        Rect::new(self.bounds.w - RIGHT_INFO_W - NOTICES_W, 0, NOTICES_W, BAR)
    }

    fn notices_panel_area(&self, shown: usize) -> Rect {
        let rows = shown.min(NOTICES_MAX_ROWS).max(1) as i32;
        let h = NOTICES_HEAD_H + rows * NOTICES_ROW_H + NOTICES_PAD;
        Rect::new(self.bounds.w - NOTICES_PANEL_W - 12, BAR + 6, NOTICES_PANEL_W, h)
    }

    fn notices_panel_max_area(&self) -> Rect {
        self.notices_panel_area(NOTICES_MAX_ROWS)
    }

    fn notices_clear_button(&self) -> Rect {
        let panel = self.notices_panel_area(1);
        Rect::new(panel.right() - NOTICES_PAD - 68, panel.y + 7, 68, 24)
    }

    fn notices_row_area(&self, row: usize) -> Rect {
        let panel = self.notices_panel_area(1);
        Rect::new(panel.x, panel.y + NOTICES_HEAD_H + row as i32 * NOTICES_ROW_H, panel.w, NOTICES_ROW_H)
    }

    fn toggle_notices(&mut self) {
        self.notices_open = !self.notices_open;
        if self.notices_open {
            self.close_help();
            self.damage_menu();
            self.menu = None;
        }
        self.damage(self.notices_area());
        self.damage(self.notices_panel_max_area().grow(SHADOW));
        if self.notice.is_some() {
            self.damage(self.notice_area());
        }
    }

    fn close_notices(&mut self) {
        if self.notices_open {
            self.notices_open = false;
            self.damage(self.notices_area());
            self.damage(self.notices_panel_max_area().grow(SHADOW));
            if self.notice.is_some() {
                self.damage(self.notice_area());
            }
        }
    }

    fn help_panel_area(&self) -> Rect {
        Rect::new((self.bounds.w - HELP_PANEL_W) / 2, (self.bounds.h - HELP_PANEL_H) / 2, HELP_PANEL_W, HELP_PANEL_H)
    }

    fn toggle_help(&mut self) {
        self.help_open = !self.help_open;
        if self.help_open {
            self.close_notices();
            self.damage_menu();
            self.menu = None;
        }
        self.damage(self.help_panel_area().grow(SHADOW));
    }

    fn close_help(&mut self) {
        if self.help_open {
            self.help_open = false;
            self.damage(self.help_panel_area().grow(SHADOW));
        }
    }

    /// O controlo de volume na barra de cima, à esquerda dos avisos.
    fn volume_area(&self) -> Rect {
        Rect::new(self.notices_area().x - BAR_GAP - VOLUME_W, 0, VOLUME_W, BAR)
    }

    /// Onde se diz que se está a gravar: carregar aqui para.
    fn film_area(&self) -> Rect {
        Rect::new(self.bounds.w - 390 - 206, 0, 200, BAR)
    }

    fn adjust_volume(&mut self, delta: i32) {
        let (volume, _) = sound::volume();
        self.set_volume(volume.saturating_add_signed(delta).min(100), false);
    }

    fn set_volume(&mut self, volume: u32, muted: bool) {
        sound::set_volume(volume.min(100), muted);
        self.damage(self.volume_area());
        if !muted && sound::is_working() {
            // Para se ouvir como ficou.
            sound::chirp(WAVE_SINE, &[(660, 0, 80)]);
        }
    }

    fn draw_volume(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let area = self.volume_area();
        let pill = Rect::new(area.x, 3, area.w, BAR - 6);
        let (volume, muted) = sound::volume();
        let colors = palette();
        let bg = match (theme_mode(), muted) {
            (ThemeMode::Dark, true) => 0x2d2228,
            (ThemeMode::Dark, false) => 0x222633,
            (ThemeMode::Light, true) => 0xeed9df,
            (ThemeMode::Light, false) => 0xd0d5e4,
            (ThemeMode::HighContrast, _) => 0x1a1a1a,
        };
        front.rounded(pill, 11, bg, 255);
        let color = if muted { colors.dim } else { colors.bar_text };
        let (x, y) = (area.x + 9, area.y + BAR / 2);
        front.fill(Rect::new(x, y - 2, 4, 5), color);
        for step in 0..5 {
            front.fill(Rect::new(x + 4 + step, y - 2 - step, 1, 5 + 2 * step), color);
        }
        if muted {
            front.line((x + 12, y - 3), (x + 18, y + 3), theme::BAD);
            front.line((x + 12, y + 3), (x + 18, y - 3), theme::BAD);
        } else {
            for wave in 0..(volume.div_ceil(34) as i32) {
                let half = 2 + 2 * wave;
                front.fill(Rect::new(x + 12 + 3 * wave, y - half, 1, 2 * half + 1), color);
            }
        }
        let label = if muted { String::from("Mudo") } else { alloc::format!("Som {volume}%") };
        front.text(glyphs, x + 24, 6, &label, Style::new(16, color));
    }

    fn draw_notices_pill(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let area = self.notices_area();
        let pill = Rect::new(area.x, 3, area.w, BAR - 6);
        let count = notifications::count();
        let label = alloc::format!("Avisos ({count})");
        if count > 0 {
            let bg = if self.notices_open { 0x5a4520 } else { 0x4a3a1d };
            front.rounded(pill, 11, bg, 255);
            front.circle(area.x + 11, BAR / 2, 3, theme::WARNING);
            front.text(glyphs, area.x + 19, 6, &label, Style::new(16, theme::WARNING));
        } else {
            let colors = palette();
            let bg = match (theme_mode(), self.notices_open) {
                (ThemeMode::Dark, true) => theme::BUTTON,
                (ThemeMode::Dark, false) => 0x222633,
                (ThemeMode::Light, true) => 0xc6ccde,
                (ThemeMode::Light, false) => 0xd0d5e4,
                (ThemeMode::HighContrast, true) => 0x333333,
                (ThemeMode::HighContrast, false) => 0x1a1a1a,
            };
            front.rounded(pill, 11, bg, 255);
            front.centered(glyphs, pill, &label, Style::new(16, colors.dim));
        }
    }

    fn draw_notices_panel(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let items = notifications::list();
        let total = items.len();
        let panel = self.notices_panel_area(total);
        front.shadow(panel, SHADOW, 120);
        front.rounded(panel, 10, theme::PANEL, 248);
        let head = alloc::format!("Avisos ({total})");
        front.text(glyphs, panel.x + NOTICES_PAD, panel.y + 11, &head, Style::new(16, theme::TEXT).bold());
        let clear = self.notices_clear_button();
        front.rounded(clear, 6, if items.is_empty() { 0x2d3142 } else { theme::BUTTON }, 255);
        front.centered(glyphs, clear, "Limpar", Style::new(16, if items.is_empty() { theme::DIM } else { theme::TEXT }));
        front.fill(Rect::new(panel.x + NOTICES_PAD, panel.y + NOTICES_HEAD_H - 1, panel.w - 2 * NOTICES_PAD, 1), 0x3b4054);
        if items.is_empty() {
            front.text(glyphs, panel.x + NOTICES_PAD, panel.y + NOTICES_HEAD_H + 6, "Sem avisos", Style::new(16, theme::DIM));
            return;
        }
        let max_chars = ((panel.w - 2 * NOTICES_PAD - 50) / 8).max(0) as usize;
        for (row, notice) in items.iter().take(NOTICES_MAX_ROWS).enumerate() {
            let y = panel.y + NOTICES_HEAD_H + row as i32 * NOTICES_ROW_H + 6;
            let secs = notice.timestamp % 86_400;
            let stamp = alloc::format!("{:02}:{:02}", secs / 3_600, secs / 60 % 60);
            front.text(glyphs, panel.x + NOTICES_PAD, y, &stamp, Style::new(16, theme::DIM));
            let clickable = notice.action_path.is_some();
            let row_chars = if clickable { max_chars.saturating_sub(2) } else { max_chars };
            let text = if notice.text.chars().count() > row_chars && row_chars > 3 {
                let mut short: String = notice.text.chars().take(row_chars - 3).collect();
                short.push_str("...");
                short
            } else {
                notice.text.chars().take(row_chars).collect()
            };
            front.text(glyphs, panel.x + NOTICES_PAD + 50, y, &text, Style::new(16, theme::TEXT));
            if clickable {
                front.text(glyphs, panel.right() - NOTICES_PAD - 8, y, ">", Style::new(16, theme::ACCENT));
            }
            if row + 1 < items.len().min(NOTICES_MAX_ROWS) {
                front.fill(Rect::new(panel.x + NOTICES_PAD, y + NOTICES_ROW_H - 7, panel.w - 2 * NOTICES_PAD, 1), 0x323648);
            }
        }
    }

    fn draw_help_panel(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let panel = self.help_panel_area();
        front.shadow(panel, SHADOW, 120);
        front.rounded(panel, 10, theme::PANEL, 248);
        front.text(glyphs, panel.x + HELP_PAD, panel.y + 13, "Atalhos do vibeOS", Style::new(16, theme::TEXT).bold());
        front.fill(Rect::new(panel.x + HELP_PAD, panel.y + HELP_HEAD_H - 1, panel.w - 2 * HELP_PAD, 1), 0x3b4054);
        let key_style = Style::new(16, theme::TEXT).bold();
        let dash_style = Style::new(16, theme::DIM);
        let desc_style = Style::new(16, theme::TEXT);
        for (row, (keys, desc)) in HELP_SHORTCUTS.iter().enumerate() {
            let row_y = panel.y + HELP_HEAD_H + 4 + row as i32 * HELP_ROW_H;
            let text_y = row_y + 6;
            front.text(glyphs, panel.x + HELP_PAD, text_y, keys, key_style);
            front.text(glyphs, panel.x + 204, text_y, "—", dash_style);
            front.text(glyphs, panel.x + 228, text_y, desc, desc_style);
            if row + 1 < HELP_SHORTCUTS.len() {
                front.fill(Rect::new(panel.x + HELP_PAD, row_y + HELP_ROW_H - 1, panel.w - 2 * HELP_PAD, 1), 0x323648);
            }
        }
    }

    fn draw_bar(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let colors = palette();
        let mode = theme_mode();
        let alpha = if mode == ThemeMode::HighContrast { 255 } else { 190 };
        front.rounded(Rect { h: BAR, ..self.bounds }, 0, colors.bar, alpha);
        let style = Style::new(16, colors.bar_text);
        let x = front.text(glyphs, 14, 6, "vibeOS", style.bold());
        for table in 0..TABLES {
            let Rect { x, w, .. } = self.table_button(table);
            let inactive = if mode == ThemeMode::Dark { 0x6b7290 } else { colors.dim };
            let (width, color) = if table == self.table { (20, colors.accent) } else { (10, inactive) };
            front.rounded(Rect::new(x + (w - width) / 2, BAR / 2 - 5, width, 10), 5, color, 255);
            // Um ponto diz que há lá janelas.
            if table != self.table && self.windows.iter().any(|window| window.table == table) {
                front.circle(x + w / 2, BAR / 2, 2, colors.bar_text);
            }
        }
        let _ = x;
        let search = self.search_button();
        front.rounded(search, 5, if mode == ThemeMode::Dark { theme::BUTTON } else { colors.frame }, 255);
        front.text(glyphs, search.x + 12, 6, "Procurar", Style::new(16, colors.bar_text));
        if let Some(window) = self.windows.last().filter(|window| window.table == self.table && !window.minimized) {
            let title: String = window.title.chars().take(36).collect();
            front.text(glyphs, search.right() + 12, 6, &title, Style::new(16, colors.dim));
        }
        let usage = memory::usage();
        let connected = network::status().and_then(|status| status.address).is_some();
        let right = alloc::format!("{}  {} MiB  {}", if connected { "Ligada" } else { "Off" }, (usage.capacity - usage.used) >> 20, Date(clock::local()));
        let right_x = self.bounds.w - style.width(&right) - 14;
        front.circle(right_x - 10, BAR / 2, 4, if connected { theme::GOOD } else { colors.dim });
        front.text(glyphs, right_x, 6, &right, style);
        self.draw_notices_pill(front, glyphs);
        self.draw_volume(front, glyphs);
    }

    fn draw_dock(&self, front: &mut Canvas, glyphs: &mut Glyphs) {
        let dock = self.dock();
        let colors = palette();
        let mode = theme_mode();
        front.shadow(dock, 14, 70);
        let alpha = if mode == ThemeMode::HighContrast { 255 } else { 215 };
        front.rounded(dock, 18, colors.dock, alpha);
        for (index, app) in APPS.iter().enumerate() {
            app.draw_icon(front, glyphs, self.dock_icon(index));
        }
        let lifted = self.lifted();
        for (index, pin) in self.pins.iter().enumerate().filter(|(index, _)| Some(*index) != lifted) {
            pin.draw_icon(front, glyphs, self.dock_icon(APPS.len() + index));
        }
        if !self.pins.is_empty() {
            let x = self.dock_icon(APPS.len()).x - DOCK_GAP;
            let divider = if mode == ThemeMode::Dark { 0x555b72 } else { colors.dim };
            front.fill(Rect::new(x, dock.y + DOCK_GAP + 4, 1, ICON - 8), divider);
        }
        let apps = APPS.iter().map(|app| {
            let mut matching = self.windows.iter().filter(|window| window.title.starts_with(app.name));
            let any = matching.clone().next().is_some();
            let minimized = any && matching.all(|window| window.minimized);
            (app.name, any, minimized)
        });
        let pins = self.pins.iter().map(|pin| {
            let mut matching = self.windows.iter().filter(|window| pin.tasks.contains(&window.owner));
            let has_window = matching.clone().next().is_some();
            let minimized = has_window && matching.all(|window| window.minimized);
            (pin.name.as_str(), pin.is_running(), minimized)
        });
        for (index, (name, is_open, is_minimized)) in apps.chain(pins).enumerate() {
            let icon = self.dock_icon(index);
            if is_open {
                let dot = if is_minimized { theme::WARNING } else { colors.bar_text };
                front.circle(icon.x + ICON / 2, icon.bottom() + 6, 2, dot);
            }
            if self.pointed_icon() == Some(index) && lifted.is_none() && !self.posing && self.menu.is_none() {
                front.rounded(icon, 12, 0xffffff, 35);
                draw_label(front, glyphs, Rect { y: dock.y, ..icon }, name);
            }
        }
        if let Grab::Pin { index, dx, dy, lifted: true } = self.grab {
            let icon = Rect::new(self.pointer.0 - dx, self.pointer.1 - dy, ICON, ICON);
            front.shadow(icon, SHADOW, 90);
            self.pins[index].draw_icon(front, glyphs, icon);
            if self.is_far() {
                draw_label(front, glyphs, icon, "Tirar da barra");
            }
        }
    }
}

/// Um nome por cima de um ícone.
/// Um ponto vermelho, há quanto tempo se grava, e como se para.
fn draw_film(front: &mut Canvas, glyphs: &mut Glyphs, area: Rect, time: u64) {
    let seconds = time / 1000;
    let text = alloc::format!("{}:{:02}  Shift+F12 para", seconds / 60, seconds % 60);
    let style = Style::new(16, theme::TEXT);
    let x = area.right() - style.width(&text) - 6;
    front.rounded(Rect::new(x - 26, 3, area.right() - x + 26, BAR - 6), 11, 0x5a2030, 255);
    front.circle(x - 12, BAR / 2, 5, theme::BAD);
    front.text(glyphs, x, 6, &text, style);
}

fn draw_label(front: &mut Canvas, glyphs: &mut Glyphs, icon: Rect, name: &str) {
    let colors = palette();
    let style = Style::new(16, colors.text);
    let width = style.width(name) + 20;
    let label = Rect::new(icon.x + (ICON - width) / 2, icon.y - LABEL - 8, width, LABEL);
    front.rounded(label, 8, colors.dock, 240);
    front.centered(glyphs, label, name, style);
}

/// O que ocupa um ícone agarrado, com a sombra e o letreiro por cima.
fn floating((x, y): (i32, i32), dx: i32, dy: i32) -> Rect {
    Rect::new(x - dx - ICON, y - dy - LABEL - 8, 3 * ICON, ICON + LABEL + 8).grow(SHADOW)
}

fn draw_window(front: &mut Canvas, glyphs: &mut Glyphs, window: &WindowState, active: bool) {
    let frame = window.frame();
    let colors = palette();
    let mode = theme_mode();
    front.shadow(frame, SHADOW, if active { 130 } else { 70 });
    if window.bare {
        let border = if mode == ThemeMode::Dark { 0x4a5068 } else { colors.dim };
        front.rounded(frame.grow(1), 3, border, 255);
        front.copy_part(&window.canvas, frame.x, frame.y, frame);
        return;
    }
    let back_frame = match mode {
        ThemeMode::Dark => theme::TITLE_BACK,
        ThemeMode::Light => 0xe6e9f2,
        ThemeMode::HighContrast => 0x1a1a1a,
    };
    let color = if active { colors.frame } else { back_frame };
    front.rounded(Rect { h: TITLE_HEIGHT + 12, ..frame }, 10, color, 255);
    let [close, zoom, minimize] = window.buttons();
    let inactive_btn = match mode {
        ThemeMode::Dark => 0x4a4f63,
        ThemeMode::Light => 0x9aa0b4,
        ThemeMode::HighContrast => 0x666666,
    };
    let button = |color| if active { color } else { inactive_btn };
    front.circle(close.x + 9, close.y + 9, 6, button(if window.closing { 0x8a2f2f } else { theme::BAD }));
    front.circle(zoom.x + 9, zoom.y + 9, 6, button(theme::GOOD));
    front.circle(minimize.x + 9, minimize.y + 9, 6, button(theme::WARNING));
    let ink = Style::new(16, if active { colors.text } else { colors.dim });
    let room = Rect::new(frame.x + 78, frame.y, frame.w - 86, TITLE_HEIGHT);
    let letters = (room.w / 8).max(0) as usize;
    let title: String = window.title.chars().take(letters).collect();
    front.centered(glyphs, room, &title, ink);
    // Enquanto a app não pintar com o tamanho novo, vê-se o antigo.
    let content = window.canvas.bounds().moved(window.area.x, window.area.y);
    if content != window.area {
        let fill = if mode == ThemeMode::Dark { theme::WINDOW } else { colors.paper };
        front.fill(window.area, fill);
    }
    front.copy_part(&window.canvas, window.area.x, window.area.y, window.area);
    // Três riscos no canto que se agarra para mudar o tamanho.
    let grip = if mode == ThemeMode::Dark { 0x555b72 } else { colors.dim };
    for offset in [4, 8, 12] {
        let (right, bottom) = (window.area.right() - 3, window.area.bottom() - 3);
        front.line((right - offset, bottom), (right, bottom - offset), grip);
    }
}

/// As formas do rato, e o ponto de cada uma que aponta: a seta, a mão e o traço de escrever.
const SHAPES: [(&[&str], (i32, i32)); 3] = [(&ARROW, (0, 0)), (&HAND, (5, 0)), (&BEAM, (4, 9))];

const ARROW: [&str; 19] = [
    "#           ", "##          ", "#.#         ", "#..#        ", "#...#       ", "#....#      ", "#.....#     ",
    "#......#    ", "#.......#   ", "#........#  ", "#.........# ", "#......#####", "#...#..#    ", "#..# #..#   ",
    "#.#  #..#   ", "##    #..#  ", "#     #..#  ", "       ##   ", "            ",
];

const HAND: [&str; 19] = [
    "     ##         ", "    #..#        ", "    #..#        ", "    #..#        ", "    #..#        ",
    "    #..###      ", "    #..#..###   ", "    #..#..#..## ", " ## #..#..#..#.#", "#..##........#.#",
    "#...#..........#", " #..#..........#", "  #............#", "  #...........# ", "   #..........# ",
    "   #.........#  ", "    #........#  ", "    #........#  ", "    ##########  ",
];

const BEAM: [&str; 18] = [
    " ### ### ", "#...#...#", " ###.### ", "   #.#   ", "   #.#   ",
    "   #.#   ", "   #.#   ", "   #.#   ", "   #.#   ", "   #.#   ",
    "   #.#   ", "   #.#   ", "   #.#   ", "   #.#   ", "   #.#   ",
    " ###.### ", "#...#...#", " ### ### ",
];

/// Chega para qualquer das formas.
fn pointer_area((x, y): (i32, i32)) -> Rect {
    Rect::new(x - 5, y - 9, 17, 28)
}

fn draw_pointer(front: &mut Canvas, (x, y): (i32, i32), shape: usize) {
    let (lines, (left, top)) = SHAPES[shape];
    let (x, y) = (x - left, y - top);
    for (row, line) in lines.iter().enumerate() {
        for (column, dot) in line.bytes().enumerate() {
            match dot {
                b'#' => front.blend_pixel(x + column as i32, y + row as i32, 0x10121c, 255),
                b'.' => front.blend_pixel(x + column as i32, y + row as i32, 0xffffff, 255),
                _ => {}
            }
        }
    }
}

/// O menu de quem tem texto: faz o mesmo que as teclas.
pub const TEXT_MENU: [(&str, Event); 4] = [
    ("Cortar", Event::Key(Key::Ctrl('x'), false)),
    ("Copiar", Event::Key(Key::Ctrl('c'), false)),
    ("Colar", Event::Key(Key::Ctrl('v'), false)),
    ("Escolher tudo", Event::Key(Key::Ctrl('a'), false)),
];

/// Uma janela, do lado da app. Fecha-se sozinha quando deixa de existir.
pub struct Window {
    id: WindowId,
    pub canvas: Canvas,
}

impl Window {
    pub fn open(title: &str, width: i32, height: i32) -> Option<Self> {
        Self::make(title, width, height, false)
    }

    /// Uma janela sem barra do título, ao centro, que recebe `Close` quando se carrega fora
    /// dela.
    pub fn open_bare(title: &str, width: i32, height: i32) -> Option<Self> {
        Self::make(title, width, height, true)
    }

    fn make(title: &str, width: i32, height: i32, bare: bool) -> Option<Self> {
        // São duas folhas do tamanho dela: a que a app pinta e a que se vê.
        if !memory::has_room(2 * 4 * width.max(0) as usize * height.max(0) as usize) {
            return None;
        }
        let id = with(|desktop| {
            let id = desktop.next_id;
            desktop.next_id += 1;
            let limits = desktop.free_area();
            let (w, h) = (width.min(limits.w), height.min(limits.h - TITLE_HEIGHT));
            // Cada janela nova um pouco ao lado da anterior.
            let step = (id as i32 - 1) % 6 * 28;
            let x = (limits.w - w) / 2 - 70 + step;
            let y = limits.y + TITLE_HEIGHT + ((limits.h - TITLE_HEIGHT - h) / 2 - 60).max(0) + step;
            let area = if bare {
                Rect::new((desktop.bounds.w - w) / 2, desktop.bounds.h / 6, w, h)
            } else {
                Rect::new(x.max(0), y.min(limits.bottom() - h).max(limits.y + TITLE_HEIGHT), w, h)
            };
            let mut canvas = Canvas::new(w, h);
            canvas.fill(canvas.bounds(), theme::WINDOW);
            desktop.windows.push(WindowState {
                id,
                owner: scheduler::current_id(),
                title: title.to_string(),
                area,
                canvas,
                events: VecDeque::new(),
                closing: false,
                small: None,
                bare,
                table: desktop.table,
                minimized: false,
                pointer: None,
            });
            if let (true, Some((early, _)), Some(window)) = (bare, desktop.early.take(), desktop.windows.last_mut()) {
                early.into_iter().for_each(|event| window.send(event));
            }
            let last = desktop.windows.len() - 1;
            let is_kept = |(writer, end): (WindowId, u64)| last > 0 && writer == desktop.windows[last - 1].id && !desktop.windows[last - 1].minimized && clock::milliseconds() < end;
            if !bare && desktop.writer.is_some_and(is_kept) {
                desktop.windows.swap(last - 1, last);
                desktop.damage_window(last - 1);
            }
            desktop.damage_window(last);
            desktop.damage_names();
            if let Some(previous) = desktop.windows.len().checked_sub(2) {
                desktop.damage_window(previous);
            }
            (id, w, h)
        });
        signal();
        id.map(|(id, w, h)| Self { id, canvas: Canvas::new(w, h) })
    }

    pub fn id(&self) -> WindowId {
        self.id
    }

    fn with<T>(&self, action: impl FnOnce(&mut Desktop, usize) -> T) -> Option<T> {
        with(|desktop| desktop.position(self.id).map(|index| action(desktop, index)))?
    }

    /// Abre um menu com o canto neste sítio da janela. Cada linha diz o que a janela recebe se
    /// a escolherem; um nome vazio é um risco.
    pub fn menu<N: Into<Cow<'static, str>> + Clone>(&self, x: i32, y: i32, items: &[(N, Event)]) {
        self.with(|desktop, index| {
            let window = &desktop.windows[index];
            // Enquanto a app pensava, pode ter-se passado para outra.
            if index + 1 == desktop.windows.len() && window.table == desktop.table {
                let place = (window.area.x + x, window.area.y + y);
                let items = items.iter().map(|(name, event)| (name.clone(), Action::Send(self.id, *event))).collect();
                desktop.open_menu(place, desktop.free_area(), items);
            }
        });
        signal();
    }

    /// Pede para saber por onde anda o rato quando está por cima, e diz com que forma se vê.
    pub fn follow_pointer(&self, shape: usize) {
        self.with(|desktop, index| {
            let old = desktop.windows[index].pointer.replace(shape.min(SHAPES.len() - 1));
            if old != Some(shape) {
                desktop.damage(pointer_area(desktop.pointer));
            }
            if old.is_none() {
                desktop.follow();
            }
        });
        signal();
    }

    /// Encosta-a à direita, para deixar ver as que já lá estavam.
    pub fn move_aside(&self) {
        self.with(|desktop, index| {
            let (limits, area) = (desktop.free_area(), desktop.windows[index].area);
            desktop.set_area(index, Rect { x: (limits.right() - area.w).max(0), ..area });
        });
        signal();
    }

    /// Muda o tamanho. Fica tudo por pintar.
    pub fn resize(&mut self, width: i32, height: i32) {
        self.with(|desktop, index| desktop.set_area(index, Rect { w: width, h: height, ..desktop.windows[index].area }));
        self.canvas = Canvas::new(width, height);
        signal();
    }

    /// Um pedido para fechar que afinal não se aceita: há algo por guardar.
    pub fn stay_open(&self) {
        self.with(|desktop, index| {
            desktop.windows[index].closing = false;
            desktop.damage_window(index);
        });
        signal();
    }

    pub fn set_title(&self, title: &str) {
        self.with(|desktop, index| {
            if desktop.windows[index].title != title {
                desktop.windows[index].title = title.to_string();
                desktop.damage_window(index);
                desktop.damage_names();
            }
        });
        signal();
    }

    /// Espera pelo próximo acontecimento. `None` se passar o prazo.
    pub fn wait(&mut self, timeout_ms: Option<u64>) -> Option<Event> {
        self.wait_unless(timeout_ms, || false)
    }

    /// Igual, mas não chega a dormir se `ready` for verdade. Quem mudar o que
    /// `ready` vê deve chamar `wake_window`.
    pub fn wait_unless(&mut self, timeout_ms: Option<u64>, ready: impl Fn() -> bool) -> Option<Event> {
        let deadline = timeout_ms.map(scheduler::deadline);
        let event = {
            // Com as IRQs bloqueadas, nada muda entre ver a fila e adormecer.
            let _guard = IrqGuard::new();
            loop {
                match self.with(|desktop, index| desktop.windows[index].events.pop_front()) {
                    None => break Some(Event::Close),
                    Some(Some(event)) => break Some(event),
                    Some(None) if ready() => break None,
                    Some(None) => {}
                }
                if !scheduler::wait_on(window_address(self.id), deadline) {
                    break None;
                }
            }
        };
        if event == Some(Event::Resized) {
            if let Some(area) = self.with(|desktop, index| desktop.windows[index].area) {
                self.canvas = Canvas::new(area.w, area.h);
            }
        }
        event
    }

    /// Mostra tudo o que está pintado na folha.
    pub fn show(&mut self) {
        self.show_part(self.canvas.bounds());
    }

    pub fn show_part(&mut self, part: Rect) {
        with(|desktop| {
            let Some(index) = desktop.position(self.id) else { return };
            let window = &mut desktop.windows[index];
            if window.canvas.bounds() != self.canvas.bounds() {
                window.canvas = Canvas::new(self.canvas.bounds().w, self.canvas.bounds().h);
                window.canvas.copy(&self.canvas, 0, 0);
                desktop.damage_window(index);
            } else {
                window.canvas.copy_part(&self.canvas, 0, 0, part);
                let area = part.moved(window.area.x, window.area.y).meet(&window.area);
                if window.table == desktop.table && !window.minimized {
                    desktop.damage(area);
                }
            }
        });
        signal();
    }
}

impl Window {
    /// Deita fora a folha sem falar com o ecrã, que pode estar ocupado. A janela
    /// desaparece quando se vir que a tarefa dela acabou.
    pub fn abandon(self) {
        let window = core::mem::ManuallyDrop::new(self);
        drop(unsafe { core::ptr::read(&window.canvas) });
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.with(|desktop, index| desktop.close(index));
        signal();
    }
}
