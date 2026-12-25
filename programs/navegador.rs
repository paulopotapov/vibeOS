//! O navegador. É um programa como os outros: uma página com más intenções só lhe
//! pode estragar a memória a ele.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "navegador/dom.rs"]
mod dom;
#[path = "navegador/html.rs"]
mod html;
#[path = "../src/http.rs"]
#[allow(dead_code)]
mod http;
#[path = "navegador/js/mod.rs"]
#[allow(dead_code)]
mod js;
#[path = "../src/keys.rs"]
#[allow(dead_code)]
mod keys;
#[path = "../src/line.rs"]
#[allow(dead_code)]
mod line;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
#[path = "navegador/orders.rs"]
mod orders;
#[path = "navegador/page.rs"]
mod page;
#[path = "../src/picture/mod.rs"]
mod picture;
#[path = "navegador/reader.rs"]
mod reader;
#[path = "navegador/scripts.rs"]
mod scripts;
#[path = "navegador/selector.rs"]
mod selector;

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use html::Document;
use http::{Response, Session, Stream, Url};
use keys::Key;
use line::Line;
use orders::Pending;
use page::{colors, Field, Item, Kind, Layout, Mark, Sizes, Spot, Value, Values};
use picture::Picture;
use reader::Numbers;
use scripts::{Script, Trip};
use system::{abi, Connection, Window};

const TITLE: &str = "Navegador";
const BAR: i32 = 46;
const SCROLL: i32 = 12;
const STEP: i32 = 60;
/// Os milésimos entre dois desenhos da janela.
const FRAME: u64 = 30;
/// Quantas páginas para trás ficam guardadas.
const MAX_BACK: usize = 20;
/// Limites das imagens: quantas por página, e quantos pontos cada uma.
const MAX_PICTURES: usize = 80;
const MAX_DOTS: usize = 6 << 20;
/// Os pontos que uma página pode guardar ao todo.
const MAX_PAGE_DOTS: usize = 6 << 20;
/// Para onde vai o que não se sabe mostrar.
const DOWNLOADS: &str = "/transferencias";

/// As cores da barra, iguais às do resto do sistema.
const PANEL: u32 = 0x282c3a;
const BUTTON: u32 = 0x363b4e;
const DARK: u32 = 0x14161f;
const LIGHT: u32 = 0xe6e8f0;
const DIM: u32 = 0x8b91a7;
const ACCENT: u32 = 0x7c6cff;
const GOOD: u32 = 0x4fd18b;
const WARNING: u32 = 0xf2b84b;
const GLOW: u32 = 0xffb000;

const HOME: &str = "<title>Início</title><center><br><h1>Navegador do vibeOS</h1>
<p>Escreve um endereço lá em cima, ou palavras para procurar na internet.</p></center>
<h3>Para começar</h3><ul>
<li><a href='https://pt.wikipedia.org/wiki/Sistema_operativo'>Wikipédia</a>
<li><a href='https://news.ycombinator.com/'>Hacker News</a>
<li><a href='https://lite.cnn.com/'>Notícias da CNN só em texto</a>
<li><a href='https://templeos.org/'>TempleOS</a>
<li><a href='https://example.com/'>Uma página pequenina</a></ul>
<h3>Teclas</h3><table>
<tr><td><code>Ctrl+L</code><td>escrever um endereço
<tr><td><code>Ctrl+R</code><td>pedir a página outra vez
<tr><td><code>Ctrl+F</code><td>procurar na página; as setas ou Enter saltam para o seguinte
<tr><td><code>Ctrl+C</code><td>copiar o que se escolheu com o rato; o botão direito mostra mais
<tr><td><code>Ctrl+N</code><td>mostrar um número em cada coisa onde se pode carregar
<tr><td><code>Backspace</code><td>voltar atrás
<tr><td><code>Tab</code><td>saltar de campo em campo
<tr><td><code>+</code> e <code>-</code><td>letras maiores ou mais pequenas
<tr><td><code>Escape</code><td>desistir de uma página que não chega, ou parar os programas dela</table>
<p><small>Os programas das páginas (JavaScript) correm, mas as cores e a arrumação que elas pedem ainda não.</small></p>";

#[derive(Clone, PartialEq)]
enum Place {
    Home,
    /// Um ficheiro do disco. Só se chega lá pela barra ou a partir de outro ficheiro.
    File(String),
    Web(Url),
}

impl Place {
    fn show(&self) -> String {
        match self {
            Place::Home => String::new(),
            Place::File(path) => path.clone(),
            Place::Web(url) => url.show(),
        }
    }

    /// Onde vai dar uma ligação que está nesta página.
    fn join(&self, link: &str) -> Option<Self> {
        match self {
            Place::Web(url) => url.join(link).map(Place::Web),
            _ if link.contains("://") => Url::parse(link).map(Place::Web),
            Place::File(path) => {
                // As contas com `..` são as mesmas dos endereços.
                let url = Url { secure: false, host: "disco".into(), port: 80, path: path.clone() };
                url.join(link).filter(|url| url.host == "disco").map(|url| Place::File(url.path))
            }
            Place::Home => None,
        }
    }
}

struct Page {
    place: Place,
    /// Os endereços por onde os programas dela andaram sem sair daqui, e em qual se vai.
    trail: Vec<String>,
    step: usize,
    script: Option<Box<Script>>,
    /// Traz programas, que não esperam por ninguém: para voltar a ela é preciso pedi-la outra
    /// vez.
    has_programs: bool,
    document: Document,
    values: Values,
    layout: Layout,
    scroll: i32,
    title: String,
    /// As imagens que faltam: de onde vêm e em que nós aparecem.
    waiting: VecDeque<(Place, Vec<usize>)>,
    /// Que imagem é a de cada nó, das que já se pediram.
    wanted: BTreeMap<usize, Place>,
    sizes: Sizes,
    /// Já no tamanho em que se mostram; a chave é o nó.
    pictures: BTreeMap<usize, Rc<Shown>>,
    dots: usize,
    /// O número de cada coisa que se pode usar.
    numbers: Numbers,
    /// Porque é que esta página não é a que se pediu.
    problem: Option<String>,
}

impl Page {
    fn new(place: Place, document: Document) -> Self {
        Page {
            trail: Vec::from([place.show()]),
            step: 0,
            script: None,
            has_programs: false,
            title: document.title().unwrap_or_else(|| place.show()),
            place,
            document,
            values: Values::new(),
            layout: Layout::default(),
            scroll: 0,
            waiting: VecDeque::new(),
            wanted: BTreeMap::new(),
            sizes: Sizes::new(),
            pictures: BTreeMap::new(),
            dots: 0,
            numbers: Numbers::default(),
            problem: None,
        }
    }

    /// Como fica guardada enquanto se anda por outras.
    fn retired(self) -> Self {
        if !self.has_programs {
            return self;
        }
        let empty = Page::new(self.place, Document::parse(""));
        Page { trail: self.trail, step: self.step, scroll: self.scroll, title: self.title, has_programs: true, ..empty }
    }
}

/// Uma imagem pronta a mostrar.
struct Shown {
    width: i32,
    pixels: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Page,
    Address,
    /// O nó do campo onde se está a escrever.
    Field(usize),
    /// O que se procura na página.
    Find,
}

/// O que se anda a procurar na página.
#[derive(Default)]
struct Search {
    wanted: String,
    marks: Vec<Mark>,
    /// Em qual se vai.
    current: usize,
    /// A arrumação da página em que isto foi procurado: se mudar, procura-se outra vez.
    seen: (i32, i32, usize),
}

impl Search {
    fn count(&self) -> usize {
        self.marks.last().map_or(0, |mark| mark.number + 1)
    }
}

/// O texto escolhido com o rato: onde se começou e onde se vai.
#[derive(Clone, Copy)]
struct Selection {
    start: Spot,
    end: Spot,
}

impl Selection {
    /// Pela ordem da página.
    fn sorted(self) -> (Spot, Spot) {
        (self.start.min(self.end), self.start.max(self.end))
    }
}

/// O que se pode escolher nos menus do botão direito.
mod choice {
    pub const OPEN: &str = "Abrir a ligação";
    pub const COPY_LINK: &str = "Copiar o endereço da ligação";
    pub const COPY: &str = "Copiar";
    pub const COPY_PAGE: &str = "Copiar o texto todo";
    pub const COPY_ADDRESS: &str = "Copiar o endereço desta página";
    pub const BACK: &str = "Voltar atrás";
    pub const FORWARD: &str = "Andar para a frente";
    pub const RELOAD: &str = "Pedir a página outra vez";
    pub const FIND: &str = "Procurar na página";
    pub const COPY_CLEAN: &str = "Copiar em texto limpo, para uma IA";
    pub const NUMBERS: &str = "Mostrar ou esconder os números";
}

struct Browser {
    window: Window,
    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    search: Search,
    session: Session<Connection>,
    focus: Focus,
    /// O que se está a escrever, na barra ou num campo.
    line: Line<'static>,
    /// Tamanho das letras.
    size: i32,
    /// O que aparece em baixo, até se fazer outra coisa.
    status: String,
    /// A que altura da barra se agarrou, enquanto se puxa por ela.
    dragging: Option<i32>,
    selection: Option<Selection>,
    /// O rato está a escolher texto.
    selecting: bool,
    /// Quando e onde foi o último clique no texto, para o duplo clique.
    last_press: (u64, Spot),
    /// O menu aberto, e a ligação que estava debaixo do rato.
    menu: Vec<&'static str>,
    pointed: Option<usize>,
    closed: bool,
    /// O que se vê já não é o que está na janela.
    is_old: bool,
    /// O que cada site guarda, para sempre e só enquanto a janela está aberta.
    stored: BTreeMap<String, [BTreeMap<String, String>; 2]>,
    /// Para onde um programa da página quer ir.
    trip: Option<Trip>,
    /// Os números das coisas veem-se por cima da página.
    shows_numbers: bool,
    /// Aquilo em que uma ordem do terminal acabou de mexer, e até quando fica marcado.
    glow: Option<(usize, u64)>,
    pending: Option<Pending>,
    /// Quantas páginas já se abriram.
    visits: u32,
    /// O último recado de uma página, dos que ela mostra numa janela.
    said: String,
}

/// O que fazer a seguir a um clique ou a uma tecla.
enum Next {
    Nothing,
    Draw,
    Go(Place, Option<String>),
}

/// Para que é um pedido.
#[derive(Clone, Copy, PartialEq)]
enum Errand {
    /// Uma página nova: os cliques na que se vê já não contam.
    Page,
    /// O que os programas da página que se vê precisam.
    Program,
    /// O que pode ficar para depois: para logo que haja outra coisa para fazer.
    Shy,
}

/// Uma ligação que, entre bocados, vê se a pessoa já desistiu.
struct Watched<'a, 'b> {
    errand: Errand,
    connection: Connection,
    window: &'a RefCell<&'b mut Window>,
    received: usize,
    shown: u64,
}

/// Quantas ligações ficam abertas à espera de mais pedidos. Um programa pode ter oito.
const CONNECTIONS: usize = 4;

/// Desistiram a meio.
const GAVE_UP: i64 = abi::INTERRUPTED;
/// Fecharam a janela.
const CLOSED: i64 = -100;

impl Watched<'_, '_> {
    fn look(&mut self) -> Result<(), i64> {
        if self.errand == Errand::Shy {
            return Ok(());
        }
        let mut window = self.window.borrow_mut();
        while let Some(event) = window.wait(0) {
            match event.0 {
                abi::EVENT_CLOSE => return Err(CLOSED),
                abi::EVENT_KEY if event.1 as u32 == abi::KEY_ESCAPE => return Err(GAVE_UP),
                abi::EVENT_PRESS | abi::EVENT_DRAG | abi::EVENT_RELEASE | abi::EVENT_MENU if self.errand == Errand::Page => {}
                _ => scripts::keep_event(event),
            }
        }
        let now = system::time();
        if now > self.shown + 200 && self.received > 0 {
            self.shown = now;
            draw_status(&window, &format!("A receber: {} KiB. Escape para desistir.", self.received >> 10));
            window.show();
        }
        Ok(())
    }
}

impl Stream for Watched<'_, '_> {
    type Error = i64;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, i64> {
        self.look()?;
        let count = self.connection.read(data)?;
        self.received += count;
        Ok(count)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), i64> {
        self.connection.write(data)
    }

    fn is_cut(error: &i64) -> bool {
        *error == abi::CUT
    }
}

impl From<Watched<'_, '_>> for Connection {
    fn from(watched: Watched<'_, '_>) -> Self {
        watched.connection
    }
}

fn explain(error: http::Error<i64>) -> &'static str {
    match error {
        http::Error::BadUrl => "Esse endereço não está bem escrito.",
        http::Error::BadAnswer => "O servidor respondeu algo que não se percebe.",
        http::Error::TooBig => "A página é grande demais.",
        http::Error::Lost => "A página anda às voltas de um sítio para outro.",
        http::Error::Network(error) => match error {
            abi::NO_NETWORK => "Não há rede.",
            abi::NO_SUCH_NAME => "Esse site não existe.",
            abi::NO_ANSWER => "O site não respondeu.",
            abi::NOBODY_THERE => "Ninguém atende nesse endereço.",
            abi::CUT => "A ligação foi cortada a meio.",
            abi::NOT_SECURE => "Não foi possível fazer uma ligação segura: o site não sabe a mesma forma de cifrar.",
            abi::DAMAGED => "Algo estragou a ligação segura pelo caminho.",
            abi::UNTRUSTED => "Ninguém de confiança garante que este site é mesmo quem diz ser. Pode ser alguém a fingir.",
            abi::WRONG_NAME => "Quem respondeu foi outro site. Pode ser alguém a fingir.",
            abi::EXPIRED => "O certificado do site está fora do prazo, ou o relógio deste computador está errado.",
            GAVE_UP => "Desististe desta página.",
            _ => "Não foi possível abrir a ligação.",
        },
    }
}

/// O que não pode ir para dentro de uma página como está.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

fn message(title: &str, text: &str) -> String {
    format!("<title>{title}</title><br><h2>{title}</h2><p>{}", escape(text))
}

fn draw_status(window: &Window, text: &str) {
    let room = (window.width / 8 - 4).max(0) as usize;
    let shown: String = text.chars().take(room).collect();
    let width = shown.chars().count() as i32 * 8 + 20;
    window.fill(0, window.height - 26, width, 26, PANEL);
    window.text(10, window.height - 21, 16, LIGHT, &shown);
}

/// O que a pessoa quis dizer com o que escreveu na barra.
fn understand(text: &str) -> Option<Place> {
    let text = text.trim();
    if text.is_empty() {
        return Some(Place::Home);
    }
    if text.starts_with('/') {
        return Some(Place::File(text.to_string()));
    }
    let start = text.split(['/', '?', '#']).next().unwrap_or("");
    let looks_like_address = text.contains("://") || !text.contains(' ') && (start.contains('.') || start.contains(':') || start == "localhost");
    if !looks_like_address {
        let mut words = String::new();
        page::encode(text, &mut words);
        return Url::parse(&format!("https://html.duckduckgo.com/html/?q={words}")).map(Place::Web);
    }
    let url = if text.contains("://") || start.contains(':') { Url::parse(text) } else { Url::parse(&format!("https://{text}")) };
    url.map(Place::Web)
}

/// Desenha o que se vê desta página, já com o que a pessoa escreveu nos campos.
struct Painter<'a> {
    window: &'a Window,
    page: &'a Page,
    focus: Focus,
    line: &'a Line<'static>,
    size: i32,
    search: &'a Search,
    selection: Option<(Spot, Spot)>,
    shows_numbers: bool,
    glow: Option<usize>,
}

impl Painter<'_> {
    fn page(&self) {
        let window = self.window;
        window.fill(0, BAR, window.width, window.height - BAR, colors::PAPER);
        // Os bocados encontrados vêm pela mesma ordem do que está na página.
        let mut marks = self.search.marks.iter().peekable();
        for (index, item) in self.page.layout.items.iter().enumerate() {
            let y = item.y - self.page.scroll + BAR;
            let is_visible = y + item.h.max(4) >= BAR && y <= window.height;
            while let Some(mark) = marks.next_if(|mark| mark.item <= index) {
                if let (Kind::Text { size, .. }, true) = (&item.kind, is_visible) {
                    let width = |letters: usize| letters as i32 * size / 2;
                    let color = if mark.number == self.search.current { 0xffb84d } else { 0xffe9a8 };
                    window.fill(item.x + width(mark.from), y - 1, width(mark.to - mark.from), size + 3, color);
                }
            }
            if !is_visible {
                continue;
            }
            match &item.kind {
                Kind::Text { text, size, bold, color, struck } => {
                    if let Some((from, to)) = self.selection {
                        let (start, end) = page::covered(index, text.chars().count(), from, to);
                        if start < end {
                            window.fill(item.x + start as i32 * size / 2, y - 1, (end - start) as i32 * size / 2, size + 3, 0xcdc7ff);
                        }
                    }
                    window.styled(item.x, y, *size, *color, *bold, text);
                    if item.node.is_some() {
                        window.fill(item.x, y + size * 17 / 20 + 1, item.w, 1, 0xb9b3ee);
                    }
                    if *struck {
                        window.fill(item.x, y + size * 11 / 20, item.w, 1, *color);
                    }
                }
                Kind::Fill(color) => window.fill(item.x, y, item.w, item.h, *color),
                Kind::Picture(node) => self.picture(item, *node, y),
                Kind::Dot => window.circle(item.x, y, item.w, colors::DIM),
                Kind::Field => self.field(item, y),
                Kind::Anchor => {}
            }
        }
        self.marks();
        if let Some((top, height)) = thumb(window, self.page) {
            window.rounded(window.width - SCROLL + 2, top, SCROLL - 4, height, 0xb4b9c9);
        }
    }

    /// O que se vê por cima da página: onde uma ordem acabou de mexer e os números.
    fn marks(&self) {
        let (window, page) = (self.window, self.page);
        let to_window = |y: i32| y - page.scroll + BAR;
        for item in self.glow.map_or(Vec::new(), |node| page.numbers.parts(&page.document, &page.layout, node)) {
            let (x, y, w, h) = (item.x - 5, to_window(item.y) - 5, item.w + 10, item.h + 10);
            for (x, y, w, h) in [(x, y, w, 3), (x, y + h - 3, w, 3), (x, y, 3, h), (x + w - 3, y, 3, h)] {
                window.fill(x, y, w, h, GLOW);
            }
        }
        if !self.shows_numbers {
            return;
        }
        for (number, _, item) in page.numbers.places(&page.document, &page.layout) {
            // Por cima do canto, sem tapar a primeira letra.
            let y = to_window(item.y) - if item.kind == Kind::Field { 8 } else { 13 };
            if y < BAR - 14 || y > window.height {
                continue;
            }
            let text = number.to_string();
            let width = text.len() as i32 * 6 + 8;
            let x = (item.x - 6).max(0);
            window.fill(x - 1, y - 1, width + 2, 16, 0xffffff);
            window.fill(x, y, width, 14, GLOW);
            window.styled(x + 4, y + 1, 12, 0x2a1a00, true, &text);
        }
    }

    fn picture(&self, item: &Item, node: usize, y: i32) {
        let window = self.window;
        match self.page.pictures.get(&node) {
            Some(shown) if shown.width == item.w => {
                // Só as linhas que se veem.
                let first = (BAR - y).clamp(0, item.h);
                let last = (window.height - y).clamp(first, item.h);
                let part = &shown.pixels[(first * item.w) as usize..(last * item.w) as usize];
                if !part.is_empty() {
                    window.pixels(item.x, y + first, item.w, part);
                }
            }
            _ => window.fill(item.x, y, item.w, item.h, colors::BOX),
        }
    }

    fn field(&self, item: &Item, y: i32) {
        let (window, size) = (self.window, self.size);
        let Some(index) = item.node else { return };
        let document = &self.page.document;
        let value = page::value(document, &self.page.values, index);
        let kind = page::field(document, index).unwrap_or(Field::Button);
        let focused = self.focus == Focus::Field(index);
        let border = if focused { ACCENT } else { 0xa9afc2 };
        let (x, w, h) = (item.x, item.w, item.h);
        if matches!(kind, Field::Submit | Field::Button) {
            let (paper, ink) = match kind {
                _ if document.is_disabled(index) => (0xeceef4, 0xa9afc2),
                Field::Submit => (ACCENT, 0xffffff),
                _ => (0xdcdff0, colors::TEXT),
            };
            window.rounded(x, y, w, h, paper);
            window.text(x + 14, y + 6, size, ink, &page::button_label(document, index));
            return;
        }
        window.fill(x, y, w, h, border);
        window.fill(x + 1, y + 1, w - 2, h - 2, 0xffffff);
        let room = ((w - 16) / (size / 2)).max(1) as usize;
        match kind {
            Field::Check | Field::Radio => {
                if value.on {
                    window.fill(x + 4, y + 4, w - 8, h - 8, ACCENT);
                }
            }
            Field::Choice => {
                let label = page::options(document, index).into_iter().find(|(_, other)| *other == value.text).map_or(value.text, |(label, _)| label);
                window.text(x + 8, y + 6, size, colors::TEXT, &label.chars().take(room.saturating_sub(3)).collect::<String>());
                window.text(x + w - size / 2 - 8, y + 6, size, colors::DIM, "↓");
            }
            Field::Area => {
                let rows = ((h - 12) / (size + 4)).max(1) as usize;
                // A escrever, vê-se o fim; senão, o princípio.
                let lines: Vec<&str> = value.text.split('\n').collect();
                let skip = if focused { lines.len().saturating_sub(rows) } else { 0 };
                for (row, line) in lines.iter().skip(skip).take(rows).enumerate() {
                    let count = line.chars().count();
                    let shown: String = line.chars().skip(if focused { count.saturating_sub(room) } else { 0 }).take(room).collect();
                    let top = y + 6 + row as i32 * (size + 4);
                    window.text(x + 8, top, size, colors::TEXT, &shown);
                    if focused && skip + row + 1 == lines.len() {
                        window.fill(x + 8 + shown.chars().count() as i32 * (size / 2), top, 2, size, ACCENT);
                    }
                }
            }
            _ => {
                let hidden = kind == Field::Secret;
                let text = if focused { self.line.text() } else { &value.text };
                if text.is_empty() && !focused {
                    let hint = document.nodes[index].attribute("placeholder").unwrap_or("");
                    window.text(x + 8, y + 6, size, 0xa9afc2, &hint.chars().take(room).collect::<String>());
                } else {
                    let text = if hidden { "•".repeat(text.chars().count()) } else { text.to_string() };
                    let cursor = focused.then(|| self.line.after_cursor());
                    draw_line(window, (x + 8, y + 6), room, size, colors::TEXT, &text, cursor);
                }
            }
        }
    }
}

/// Uma linha de texto que se pode estar a escrever: mostra a parte onde está o cursor,
/// que se conta a partir do fim.
fn draw_line(window: &Window, (x, y): (i32, i32), room: usize, size: i32, color: u32, text: &str, after_cursor: Option<usize>) {
    let count = text.chars().count();
    let cursor = after_cursor.map(|after| count - after);
    let skip = cursor.map_or(0, |cursor| cursor.saturating_sub(room.saturating_sub(1)));
    window.text(x, y, size, color, &text.chars().skip(skip).take(room).collect::<String>());
    if let Some(cursor) = cursor {
        window.fill(x + (cursor - skip) as i32 * (size / 2), y, 2, size, ACCENT);
    }
}

/// Onde está o puxador da barra de deslizar, se a página não couber toda.
fn thumb(window: &Window, page: &Page) -> Option<(i32, i32)> {
    let view = window.height - BAR;
    if page.layout.height <= view || view < 40 {
        return None;
    }
    let height = (i64::from(view) * i64::from(view) / i64::from(page.layout.height)).max(30) as i32;
    let top = i64::from(view - height) * i64::from(page.scroll) / i64::from(page.layout.height - view);
    Some((BAR + top as i32, height))
}

/// Os botões da barra: para trás, para a frente, outra vez e início.
const BUTTONS: [&str; 4] = ["←", "→", "R", "^"];

fn button_x(index: usize) -> i32 {
    8 + index as i32 * 36
}

const FIELD_X: i32 = 8 + 4 * 36 + 4;

impl Browser {
    fn new(window: Window) -> Self {
        let mut browser = Self {
            window,
            page: Page::new(Place::Home, Document::parse("")),
            back: Vec::new(),
            forward: Vec::new(),
            search: Search::default(),
            session: Session::new(CONNECTIONS),
            focus: Focus::Address,
            line: Line::with_text(""),
            size: 16,
            status: String::new(),
            dragging: None,
            selection: None,
            selecting: false,
            last_press: (0, (0, 0)),
            menu: Vec::new(),
            pointed: None,
            closed: false,
            is_old: true,
            stored: BTreeMap::new(),
            trip: None,
            shows_numbers: false,
            glow: None,
            pending: None,
            visits: 0,
            said: String::new(),
        };
        browser.page = browser.build(Place::Home, HOME);
        browser
    }

    fn build(&self, place: Place, source: &str) -> Page {
        let mut page = Page::new(place, Document::parse(source));
        page.layout = page::arrange(&page.document, &page.sizes, self.window.width - SCROLL, self.size);
        page
    }

    /// As imagens novas, e as que passaram a ser outras.
    fn seek_pictures(&mut self) {
        let page = &mut self.page;
        for (place, mut nodes) in pictures_of(&page.document, &page.place) {
            nodes.retain(|node| page.wanted.get(node) != Some(&place));
            for node in &nodes {
                page.sizes.remove(node);
                page.pictures.remove(node);
                page.wanted.insert(*node, place.clone());
            }
            if !nodes.is_empty() {
                page.waiting.push_back((place, nodes));
            }
        }
    }

    /// Vai buscar a próxima imagem que falta. Se entretanto houver algo para fazer, fica
    /// para depois.
    fn load_picture(&mut self) {
        let Some((place, mut nodes)) = self.page.waiting.pop_front() else { return };
        // Entretanto podem ter passado a ser outras.
        nodes.retain(|node| self.page.wanted.get(node) == Some(&place));
        if nodes.is_empty() {
            return;
        }
        let data = match &place {
            Place::File(path) => system::read_file(path).map_err(http::Error::Network),
            Place::Web(url) => self.ask(url.clone(), None, Errand::Shy).map(|(_, response)| response.body),
            Place::Home => return,
        };
        if matches!(data, Err(http::Error::Network(GAVE_UP))) {
            return self.page.waiting.push_front((place, nodes));
        }
        self.place_picture(data.ok().as_deref(), &nodes);
    }

    fn place_picture(&mut self, data: Option<&[u8]>, nodes: &[usize]) {
        let room = MAX_PAGE_DOTS.saturating_sub(self.page.dots);
        let picture = data.and_then(|data| picture::decode(data, MAX_DOTS));
        let size = picture.as_ref().map_or((0, 0), |picture| (picture.width as i32, picture.height as i32));
        let known = |page: &Page, node: &usize| page.layout.items.iter().any(|item| item.kind == Kind::Picture(*node));
        // Se a página já guardou lugar para ela, não é preciso arrumar tudo outra vez.
        let ready = size.0 > 0 && nodes.iter().all(|node| known(&self.page, node));
        self.page.sizes.extend(nodes.iter().map(|node| (*node, size)));
        if !ready {
            self.arrange_around(self.page.scroll);
        }
        let is_good = picture.is_some();
        if let Some(picture) = picture {
            self.keep(&picture, nodes, room);
        }
        self.tell_picture(nodes, is_good);
    }

    /// Guarda a imagem no tamanho em que cada nó a mostra.
    fn keep(&mut self, picture: &Picture, nodes: &[usize], room: usize) {
        let mut done: Vec<((i32, i32), Rc<Shown>)> = Vec::new();
        for item in &self.page.layout.items {
            let Kind::Picture(node) = item.kind else { continue };
            if !nodes.contains(&node) {
                continue;
            }
            let shown = match done.iter().find(|(size, _)| *size == (item.w, item.h)) {
                Some((_, shown)) => shown.clone(),
                None => {
                    let count = (item.w * item.h) as usize;
                    if count > room.min(MAX_PAGE_DOTS.saturating_sub(self.page.dots)) {
                        continue;
                    }
                    self.page.dots += count;
                    let shown = Rc::new(Shown { width: item.w, pixels: picture.scaled(item.w as usize, item.h as usize, colors::PAPER) });
                    done.push(((item.w, item.h), shown.clone()));
                    shown
                }
            };
            self.page.pictures.insert(node, shown);
        }
    }

    /// Arruma a página outra vez sem que o que se está a ler fuja do sítio.
    fn arrange_around(&mut self, line: i32) {
        self.selection = None;
        // O primeiro texto que se vê serve de referência.
        let texts = |layout: &Layout| -> Vec<i32> { layout.items.iter().filter(|item| matches!(item.kind, Kind::Text { .. })).map(|item| item.y).collect() };
        let before = texts(&self.page.layout);
        let mark = before.iter().position(|y| *y >= line).filter(|_| line > 0);
        self.page.layout = page::arrange(&self.page.document, &self.page.sizes, self.window.width - SCROLL, self.size);
        let after = texts(&self.page.layout);
        if let Some(moved) = mark.and_then(|mark| Some(after.get(mark)? - before[mark])).filter(|_| before.len() == after.len()) {
            self.page.scroll += moved;
        }
        self.scroll_by(0);
    }

    fn arrange(&mut self) {
        self.selection = None;
        let old = self.page.layout.height.max(1);
        self.page.layout = page::arrange(&self.page.document, &self.page.sizes, self.window.width - SCROLL, self.size);
        // As imagens que mudaram de tamanho pedem-se outra vez.
        let pictures = &self.page.pictures;
        let changed = |item: &Item| matches!(item.kind, Kind::Picture(node) if pictures.get(&node).is_some_and(|shown| shown.width != item.w));
        if self.page.layout.items.iter().any(changed) {
            self.page.wanted.clear();
            self.page.waiting.clear();
            self.page.dots = 0;
            self.seek_pictures();
        }
        // Continua-se mais ou menos no mesmo sítio da página.
        self.page.scroll = (i64::from(self.page.scroll) * i64::from(self.page.layout.height) / i64::from(old)) as i32;
        self.scroll_by(0);
    }

    fn scroll_by(&mut self, amount: i32) {
        let last = (self.page.layout.height - (self.window.height - BAR)).max(0);
        self.page.scroll = self.page.scroll.saturating_add(amount).clamp(0, last);
    }

    /// Procura outra vez se a página ou o que se quer mudou.
    fn update_search(&mut self) {
        let layout = &self.page.layout;
        let now = (layout.width, layout.height, layout.items.len());
        let search = &mut self.search;
        if search.seen != now {
            search.seen = now;
            search.marks = page::find(layout, &search.wanted);
            search.current = search.current.min(search.count().saturating_sub(1));
        }
    }

    /// Procura `wanted` a partir do que se está a ver.
    fn look_for(&mut self, wanted: String) {
        self.search = Search { wanted, ..Search::default() };
        self.update_search();
        let items = &self.page.layout.items;
        let ahead = self.search.marks.iter().find(|mark| items[mark.item].y >= self.page.scroll);
        self.search.current = ahead.map_or(0, |mark| mark.number);
        self.show_found();
    }

    /// Passa à vez seguinte, ou à anterior.
    fn next_found(&mut self, forward: bool) {
        let count = self.search.count();
        if count > 0 {
            self.search.current = (self.search.current + if forward { 1 } else { count - 1 }) % count;
            self.show_found();
        }
    }

    /// Anda com a página até se ver o que se encontrou.
    fn show_found(&mut self) {
        let Some(mark) = self.search.marks.iter().find(|mark| mark.number == self.search.current) else { return };
        let y = self.page.layout.items[mark.item].y;
        let view = self.window.height - BAR;
        if !(self.page.scroll + 20..self.page.scroll + view - 60).contains(&y) {
            self.page.scroll = y - view / 3;
            self.scroll_by(0);
        }
    }

    fn draw_search(&self) {
        let window = &self.window;
        const WIDTH: i32 = 420;
        let (x, y) = (window.width - SCROLL - WIDTH - 8, BAR + 8);
        window.rounded(x, y, WIDTH, 36, PANEL);
        window.rounded(x + 6, y + 5, 270, 26, DARK);
        draw_line(window, (x + 14, y + 10), 31, 16, LIGHT, self.line.text(), Some(self.line.after_cursor()));
        let (text, color) = match self.search.count() {
            0 if self.search.wanted.trim().is_empty() => (String::from("Procurar"), DIM),
            0 => (String::from("não encontrei"), WARNING),
            count => (format!("{} de {count}", self.search.current + 1), LIGHT),
        };
        window.text(x + 286, y + 10, 16, color, &text);
    }

    fn draw(&mut self) {
        self.update_search();
        if self.shows_numbers {
            self.number_things();
        }
        let window = &self.window;
        Painter { window, page: &self.page, focus: self.focus, line: &self.line, size: self.size, search: &self.search, selection: self.selection.map(Selection::sorted), shows_numbers: self.shows_numbers, glow: self.glow.map(|(node, _)| node) }.page();
        window.fill(0, 0, window.width, BAR, PANEL);
        for (index, label) in BUTTONS.iter().enumerate() {
            let usable = match index {
                0 | 1 => self.can_travel(index == 0),
                _ => true,
            };
            window.rounded(button_x(index), 8, 30, 30, BUTTON);
            window.text(button_x(index) + 11, 15, 16, if usable { LIGHT } else { 0x5a6078 }, label);
        }
        let width = window.width - FIELD_X - 8;
        window.rounded(FIELD_X, 8, width, 30, DARK);
        let room = ((width - 32) / 8).max(1) as usize;
        if self.focus == Focus::Address {
            draw_line(window, (FIELD_X + 12, 15), room, 16, LIGHT, self.line.text(), Some(self.line.after_cursor()));
        } else {
            let text = &self.page.trail[self.page.step];
            let color = match &self.page.place {
                Place::Web(url) if url.secure => GOOD,
                Place::Web(_) => WARNING,
                _ => DIM,
            };
            // O "https" vai a verde e o "http" a amarelo, para se reparar.
            let scheme = text.find("://").unwrap_or(0);
            let shown: String = text.chars().take(room).collect();
            window.text(FIELD_X + 12, 15, 16, LIGHT, &shown);
            if scheme > 0 && scheme <= shown.len() {
                window.fill(FIELD_X + 12, 15, scheme as i32 * 8, 17, DARK);
                window.text(FIELD_X + 12, 15, 16, color, &text[..scheme]);
            }
        }
        if self.focus == Focus::Find {
            self.draw_search();
        }
        if !self.status.is_empty() {
            draw_status(window, &self.status);
        }
        window.show();
    }

    fn focus_on(&mut self, focus: Focus) {
        self.focus = focus;
        self.line = Line::with_text(&match focus {
            Focus::Address => self.page.trail[self.page.step].clone(),
            Focus::Field(node) => page::value(&self.page.document, &self.page.values, node).text,
            Focus::Page => String::new(),
            Focus::Find => self.search.wanted.clone(),
        });
    }

    /// Vai buscar e mostra uma página nova, a partir do sítio com este nome.
    fn open(&mut self, place: Place, form: Option<String>, fragment: &str) {
        self.go(Trip { place, form, fragment: fragment.to_string(), is_new: true });
    }

    fn go(&mut self, trip: Trip) {
        let Some((page, picture)) = self.fetch(trip.place, trip.form) else { return };
        let old = core::mem::replace(&mut self.page, page);
        // Pedir a mesma página outra vez não conta como andar para a frente.
        if old.place == self.page.place {
            self.page.scroll = old.scroll;
        } else if trip.is_new {
            self.back.push(old.retired());
            if self.back.len() > MAX_BACK {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        if !trip.fragment.is_empty() {
            let address = &mut self.page.trail[0];
            address.push('#');
            address.push_str(&trip.fragment);
        }
        self.settle(picture, &trip.fragment);
    }

    /// Põe a funcionar a página que acabou de chegar.
    fn settle(&mut self, picture: Option<Vec<u8>>, fragment: &str) {
        self.window.set_title(&title_of(&self.page));
        self.visits += 1;
        self.glow = None;
        match picture {
            Some(data) => {
                let document = &self.page.document;
                let nodes: Vec<usize> = document.inside(0).into_iter().filter(|node| document.nodes[*node].name == "img").collect();
                self.place_picture(Some(&data), &nodes);
            }
            None => {
                self.seek_pictures();
                self.start_scripts();
            }
        }
        if !fragment.is_empty() {
            self.jump(fragment);
        }
        self.scroll_by(0);
        self.is_old = true;
    }

    /// Vai buscar uma página. Uma imagem aberta sozinha já vem com ela. Nada, se desistirem.
    fn fetch(&mut self, place: Place, form: Option<String>) -> Option<(Page, Option<Vec<u8>>)> {
        self.focus = Focus::Page;
        self.search = Search::default();
        self.selection = None;
        self.status = match &place {
            Place::Web(url) => format!("A abrir {}. Escape para desistir.", url.host),
            _ => String::new(),
        };
        self.draw();
        let (mut picture, mut problem) = (None, None);
        let page = match place {
            Place::Home => self.build(Place::Home, HOME),
            Place::File(path) => {
                let source = match system::read_file(&path) {
                    Ok(data) if is_picture(&data) => {
                        picture = Some(data);
                        picture_page(&path, &path)
                    }
                    Ok(data) => source_of(&path, "", &Response { status: 200, headers: Vec::new(), body: data }),
                    Err(_) => {
                        problem = Some(format!("{path} não existe, ou é uma pasta"));
                        message("Não há nada aqui", &format!("{path} não existe, ou é uma pasta."))
                    }
                };
                self.build(Place::File(path), &source)
            }
            Place::Web(url) => match self.load(url.clone(), form.as_deref()) {
                Ok((url, response)) => {
                    problem = (response.status >= 400).then(|| format!("O site respondeu {}{}", response.status, if response.status == 404 { ": essa página não existe" } else { "" }));
                    let kind = response.header("content-type").unwrap_or("text/html").to_ascii_lowercase();
                    let source = if is_picture(&response.body) {
                        picture = Some(response.body);
                        picture_page(&url.path, &url.show())
                    } else {
                        source_of(&url.path, &kind, &response)
                    };
                    self.build(Place::Web(url), &source)
                }
                Err(http::Error::Network(CLOSED)) => {
                    self.closed = true;
                    return None;
                }
                Err(http::Error::Network(GAVE_UP)) => {
                    self.status = explain(http::Error::Network(GAVE_UP)).to_string();
                    return None;
                }
                Err(error) => {
                    let reason = explain(error);
                    problem = Some(reason.to_string());
                    self.build(Place::Web(url), &message("Não deu", reason))
                }
            },
        };
        self.status.clear();
        Some((Page { problem, ..page }, picture))
    }

    fn ask(&mut self, url: Url, form: Option<&str>, errand: Errand) -> Result<(Url, Response), http::Error<i64>> {
        let kind = (String::from("Content-Type"), String::from("application/x-www-form-urlencoded"));
        let request = match form {
            Some(form) => http::Request { method: "POST", headers: Vec::from([kind]), body: form.as_bytes(), ..Default::default() },
            None => http::Request::default(),
        };
        self.request(url, request, errand)
    }

    fn request(&mut self, url: Url, request: http::Request<'_>, errand: Errand) -> Result<(Url, Response), http::Error<i64>> {
        let window = RefCell::new(&mut self.window);
        let impatience = if errand == Errand::Shy { 2 } else { 1 };
        self.session.now = system::time();
        request.send(url, &mut self.session, |url, old| {
            let connection = match old {
                Some(old) => old.with_impatience(impatience),
                None => Connection::open_impatiently(&url.host, url.port, url.secure, impatience)?,
            };
            let mut watched = Watched { errand, connection, window: &window, received: 0, shown: system::time() };
            watched.look()?;
            Ok(watched)
        })
    }

    fn load(&mut self, mut url: Url, form: Option<&str>) -> Result<(Url, Response), http::Error<i64>> {
        let result = self.ask(url.clone(), form, Errand::Page);
        // Há sites pequenos que só têm http. Isso vê-se depois na barra.
        if matches!(result, Err(http::Error::Network(abi::NOBODY_THERE))) && url.secure && url.port == 443 && form.is_none() {
            (url.secure, url.port) = (false, 80);
            return self.ask(url, None, Errand::Page);
        }
        result
    }

    fn can_travel(&self, backwards: bool) -> bool {
        if backwards { !self.back.is_empty() || self.page.step > 0 } else { !self.forward.is_empty() || self.page.step + 1 < self.page.trail.len() }
    }

    /// Anda na lista das páginas já vistas.
    fn travel(&mut self, backwards: bool) {
        if self.step_inside(backwards) {
            return;
        }
        let (from, to) = if backwards { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let Some(page) = from.pop() else { return };
        let has_programs = page.has_programs;
        to.push(core::mem::replace(&mut self.page, page).retired());
        self.focus = Focus::Page;
        self.search = Search::default();
        self.selection = None;
        self.status.clear();
        self.window.set_title(&title_of(&self.page));
        self.visits += 1;
        self.glow = None;
        // A janela pode ter mudado de tamanho entretanto.
        if self.page.layout.width != self.window.width - SCROLL {
            self.arrange();
        }
        if has_programs {
            let (address, scroll) = (self.page.trail[self.page.step].clone(), self.page.scroll);
            let Some((page, picture)) = self.fetch(self.page.place.clone(), None) else { return };
            self.page = Page { trail: Vec::from([address]), scroll, ..page };
            self.settle(picture, "");
        }
    }

    fn reload(&mut self) -> Next {
        Next::Go(self.page.place.clone(), None)
    }

    /// Salta para o sítio da página com este nome.
    fn jump(&mut self, name: &str) {
        let nodes = &self.page.document.nodes;
        let is_it = |node: usize| nodes[node].attribute("id") == Some(name) || nodes[node].name == "a" && nodes[node].attribute("name") == Some(name);
        let found = self.page.layout.items.iter().find(|item| item.kind == Kind::Anchor && item.node.is_some_and(is_it)).map(|item| item.y);
        if let Some(y) = found.or((name == "top" || name.is_empty()).then_some(0)) {
            self.page.scroll = y;
            self.scroll_by(0);
        }
    }

    fn follow(&mut self, node: usize) -> Next {
        let Some(link) = self.page.document.nodes[node].attribute("href").map(|link| link.trim().to_string()) else { return Next::Nothing };
        if let Some(name) = link.strip_prefix('#') {
            self.jump(name);
            return Next::Draw;
        }
        match self.page.place.join(&link) {
            Some(place) => {
                let (_, name) = link.split_once('#').unwrap_or((&link, ""));
                if place == self.page.place && !name.is_empty() {
                    self.jump(name);
                    return Next::Draw;
                }
                self.open(place, None, name);
            }
            None => self.status = String::from("Essa ligação precisa de algo que o navegador não tem."),
        }
        Next::Draw
    }

    /// Manda o formulário onde está este campo, como se se carregasse num botão dele.
    fn submit_from(&mut self, field: usize, pressed: Option<usize>) -> Next {
        let document = &self.page.document;
        let Some(form) = document.form(field) else { return Next::Nothing };
        // Com Enter, conta como se se tivesse carregado no primeiro.
        let first = |node: &usize| page::field(document, *node) == Some(Field::Submit) && document.form(*node) == Some(form);
        let pressed = pressed.or_else(|| document.inside(0).into_iter().find(first));
        self.submit(form, pressed)
    }

    fn submit(&mut self, form: usize, pressed: Option<usize>) -> Next {
        let document = &self.page.document;
        let data = page::encode_form(document, &self.page.values, form, pressed);
        let action = document.nodes[form].attribute("action").unwrap_or("");
        let is_post = document.nodes[form].attribute("method").is_some_and(|method| method.eq_ignore_ascii_case("post"));
        match self.page.place.join(action) {
            Some(place) if is_post => Next::Go(place, Some(data)),
            Some(Place::Web(mut url)) => {
                url.path = format!("{}?{data}", url.path.split('?').next().unwrap_or("/"));
                Next::Go(Place::Web(url), None)
            }
            _ => {
                self.status = String::from("Este formulário não diz para onde vai.");
                Next::Draw
            }
        }
    }

    fn press_field(&mut self, node: usize) -> Next {
        let document = &self.page.document;
        let Some(kind) = page::field(document, node) else { return Next::Nothing };
        match kind {
            Field::Text | Field::Secret | Field::Area => self.focus_on(Focus::Field(node)),
            Field::Check => {
                let value = page::value(document, &self.page.values, node);
                self.page.values.insert(node, Value { on: !value.on, ..value });
            }
            Field::Radio => page::choose(document, &mut self.page.values, node),
            Field::Choice => self.choose_next(node),
            Field::Submit => return self.submit_from(node, Some(node)),
            Field::Button => self.status = String::from("Este botão não faz nada: a página não diz o quê."),
            Field::Hidden => {}
        }
        Next::Draw
    }

    /// Cada clique numa escolha passa à opção seguinte.
    fn choose_next(&mut self, node: usize) {
        let options = page::options(&self.page.document, node);
        let now = page::value(&self.page.document, &self.page.values, node).text;
        let place = options.iter().position(|(_, value)| *value == now).unwrap_or(0);
        if let Some((_, next)) = options.get((place + 1) % options.len().max(1)) {
            self.put(node, next.clone(), None);
        }
    }

    /// O próximo campo onde se pode escrever.
    fn next_field(&mut self) {
        let writable = |node: &usize| page::is_writable(&self.page.document, *node);
        let fields: Vec<(usize, i32)> = self.page.layout.items.iter().filter_map(|item| Some((item.node?, item.y))).filter(|(node, _)| writable(node)).collect();
        let now = match self.focus {
            Focus::Field(node) => fields.iter().position(|(other, _)| *other == node).map_or(0, |at| at + 1),
            _ => 0,
        };
        match fields.get(now) {
            Some((node, y)) => {
                let (node, y) = (*node, *y);
                self.focus_on(Focus::Field(node));
                let view = self.window.height - BAR;
                if !(self.page.scroll..self.page.scroll + view - 40).contains(&y) {
                    self.page.scroll = y - view / 3;
                    self.scroll_by(0);
                }
            }
            None => self.focus_on(Focus::Address),
        }
    }

    fn click(&mut self, x: i32, y: i32) -> Next {
        self.status.clear();
        if y < BAR {
            match (0..BUTTONS.len()).find(|index| (button_x(*index)..button_x(*index) + 32).contains(&x)) {
                Some(0) => self.travel(true),
                Some(1) => self.travel(false),
                Some(2) => return self.reload(),
                Some(_) => return Next::Go(Place::Home, None),
                None if x >= FIELD_X => self.focus_on(Focus::Address),
                None => {}
            }
            return Next::Draw;
        }
        if x >= self.window.width - SCROLL {
            if let Some((top, height)) = thumb(&self.window, &self.page) {
                self.dragging = Some(if (top..top + height).contains(&y) { y - top } else { height / 2 });
                return self.drag(y);
            }
        }
        self.selection = None;
        if self.page.script.is_some() {
            return self.press_page(x, y);
        }
        self.focus = Focus::Page;
        match self.pointed_at(x, y) {
            Some((node, true)) => self.press_field(node),
            Some((node, false)) => self.follow(node),
            None => {
                self.press_text(x, y);
                Next::Draw
            }
        }
    }

    /// A ligação ou o campo debaixo do rato, e se é um campo.
    fn pointed_at(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        let at = y - BAR + self.page.scroll;
        let hit = |item: &&Item| (item.x..item.x + item.w).contains(&x) && (item.y - 3..item.y + item.h + 3).contains(&at);
        let found = self.page.layout.items.iter().filter(|item| item.node.is_some() && item.kind != Kind::Anchor).find(hit)?;
        Some((found.node?, found.kind == Kind::Field))
    }

    /// Começa a escolher texto. Duas vezes no mesmo sítio escolhe a palavra.
    fn press_text(&mut self, x: i32, y: i32) {
        let layout = &self.page.layout;
        let Some(spot) = page::spot(layout, x, y - BAR + self.page.scroll) else { return };
        let now = system::time();
        let (start, end) = if self.last_press.1 == spot && now < self.last_press.0 + 400 { page::word(layout, spot) } else { (spot, spot) };
        self.last_press = (now, spot);
        self.selection = Some(Selection { start, end });
        self.selecting = start == end;
    }

    fn select_to(&mut self, x: i32, y: i32) -> Next {
        // Encostado à ponta, a página anda.
        if y < BAR + 10 {
            self.scroll_by(-STEP / 2);
        } else if y > self.window.height - 10 {
            self.scroll_by(STEP / 2);
        }
        let spot = page::spot(&self.page.layout, x, y - BAR + self.page.scroll);
        if let (Some(end), Some(selection)) = (spot, &mut self.selection) {
            selection.end = end;
        }
        Next::Draw
    }

    /// O que está escolhido, se houver alguma coisa.
    fn selected(&self) -> Option<String> {
        let (from, to) = self.selection?.sorted();
        Some(page::text_between(&self.page.layout, from, to)).filter(|text| !text.is_empty())
    }

    fn copy(&mut self, text: Option<String>) {
        if let Some(text) = text {
            self.status = String::from(if system::copy(&text).is_ok() { "Copiado." } else { "Isso é grande demais para copiar." });
        }
    }

    /// O botão direito: o que se pode fazer com o que está debaixo do rato.
    fn open_menu(&mut self, x: i32, y: i32) {
        use choice::*;
        let mut names = Vec::new();
        self.pointed = None;
        if y < BAR {
            if x >= FIELD_X {
                self.focus_on(Focus::Address);
                names.extend([abi::PASTE_LABEL, COPY_ADDRESS]);
            }
        } else {
            match self.pointed_at(x, y) {
                Some((node, true)) if matches!(page::field(&self.page.document, node), Some(Field::Text | Field::Secret | Field::Area)) => {
                    self.focus_on(Focus::Field(node));
                    names.extend([abi::PASTE_LABEL, ""]);
                }
                Some((node, false)) => {
                    self.pointed = Some(node);
                    names.extend([OPEN, COPY_LINK, ""]);
                }
                _ => {}
            }
            if self.selected().is_some() {
                names.extend([COPY, ""]);
            }
            names.extend((!self.back.is_empty()).then_some(BACK));
            names.extend((!self.forward.is_empty()).then_some(FORWARD));
            names.extend([RELOAD, FIND, NUMBERS, "", COPY_PAGE, COPY_CLEAN, COPY_ADDRESS]);
        }
        if !names.is_empty() {
            self.window.menu(x, y, &names);
        }
        self.menu = names;
    }

    fn chosen(&mut self, index: usize) -> Next {
        use choice::*;
        match self.menu.get(index).copied().unwrap_or("") {
            OPEN => return self.pointed.map_or(Next::Nothing, |node| self.follow(node)),
            COPY_LINK => {
                let link = self.pointed.and_then(|node| self.page.document.nodes[node].attribute("href")).map(str::trim);
                let full = link.map(|link| self.page.place.join(link).map_or(link.to_string(), |place| place.show()));
                self.copy(full);
            }
            COPY => self.copy(self.selected()),
            COPY_PAGE => {
                let all = page::text_between(&self.page.layout, (0, 0), (usize::MAX, usize::MAX));
                self.copy(Some(all));
            }
            COPY_CLEAN => {
                let all = self.whole_text();
                self.copy(Some(all));
            }
            NUMBERS => self.shows_numbers ^= true,
            COPY_ADDRESS => self.copy(Some(self.page.place.show())),
            BACK => self.travel(true),
            FORWARD => self.travel(false),
            RELOAD => return self.reload(),
            FIND => self.focus_on(Focus::Find),
            abi::PASTE_LABEL => return self.key(Key::Ctrl('v')),
            _ => return Next::Nothing,
        }
        Next::Draw
    }

    fn drag(&mut self, y: i32) -> Next {
        let (Some(grip), Some((_, height))) = (self.dragging, thumb(&self.window, &self.page)) else { return Next::Nothing };
        let view = self.window.height - BAR;
        let place = i64::from((y - grip - BAR).clamp(0, view - height));
        self.page.scroll = (place * i64::from(self.page.layout.height - view) / i64::from((view - height).max(1))) as i32;
        self.scroll_by(0);
        Next::Draw
    }

    fn key(&mut self, key: Key) -> Next {
        let view = self.window.height - BAR;
        // Estas são do navegador, e as outras são primeiro dos programas da página.
        if !matches!(key, Key::Ctrl('l' | 'r' | 'f' | 'g' | 'c' | 'v' | 'n')) && !self.offer(key) {
            return Next::Draw;
        }
        match key {
            Key::Ctrl('l') => self.focus_on(Focus::Address),
            Key::Ctrl('r') => return self.reload(),
            Key::Ctrl('f') => self.focus_on(Focus::Find),
            Key::Ctrl('g') | Key::Down | Key::Enter if self.focus == Focus::Find => self.next_found(true),
            Key::Ctrl('g') => self.next_found(true),
            Key::Ctrl('n') => self.shows_numbers ^= true,
            Key::Up if self.focus == Focus::Find => self.next_found(false),
            Key::Tab => self.next_field(),
            Key::Escape => {
                self.search = Search::default();
                self.focus = Focus::Page;
                self.status.clear();
                if self.stop_waiting() {
                    self.status = String::from("Parei. A página pode ficar por acabar.");
                }
            }
            Key::Ctrl('c') if self.focus == Focus::Page => self.copy(self.selected()),
            Key::Ctrl('v') if self.focus != Focus::Page => {
                let text = system::clipboard();
                for letter in text.chars() {
                    if letter == '\n' && self.is_area() {
                        self.write(Key::Enter);
                    } else if !letter.is_control() {
                        self.write(Key::Char(letter));
                    }
                }
            }
            Key::Enter if self.focus == Focus::Address => {
                return understand(self.line.text()).map_or(Next::Nothing, |place| Next::Go(place, None));
            }
            Key::Enter if !self.is_area() => {
                let Focus::Field(node) = self.focus else { return Next::Nothing };
                return if self.confirm(node) { Next::Draw } else { self.submit_from(node, None) };
            }
            key if self.focus != Focus::Page => self.write(key),
            Key::Backspace => self.travel(true),
            Key::Up => self.scroll_by(-STEP),
            Key::Down => self.scroll_by(STEP),
            Key::PageUp => self.scroll_by(STEP - view),
            Key::PageDown | Key::Char(' ') => self.scroll_by(view - STEP),
            Key::Home => self.scroll_by(i32::MIN / 2),
            Key::End => self.scroll_by(i32::MAX / 2),
            Key::Char('+') | Key::Char('=') if self.size < 28 => {
                self.size += 2;
                self.arrange();
            }
            Key::Char('-') if self.size > 12 => {
                self.size -= 2;
                self.arrange();
            }
            _ => return Next::Nothing,
        }
        Next::Draw
    }

    fn is_area(&self) -> bool {
        matches!(self.focus, Focus::Field(node) if page::field(&self.page.document, node) == Some(Field::Area))
    }

    /// Escreve na barra ou no campo onde se está.
    fn write(&mut self, key: Key) {
        if self.is_area() {
            // Numa caixa de texto só se escreve no fim.
            let Focus::Field(node) = self.focus else { return };
            let mut text = page::value(&self.page.document, &self.page.values, node).text;
            let letter = match key {
                Key::Char(letter) => Some(letter),
                Key::Enter => Some('\n'),
                Key::Backspace => None,
                _ => return,
            };
            match letter {
                Some(letter) => text.push(letter),
                None => drop(text.pop()),
            }
            return self.put(node, text, letter);
        }
        if matches!(key, Key::Ctrl('c')) {
            return;
        }
        self.line.press(key);
        if self.focus == Focus::Find && self.line.text() != self.search.wanted {
            self.look_for(self.line.text().to_string());
        }
        if let Focus::Field(node) = self.focus {
            let text = self.line.text().to_string();
            if text != page::value(&self.page.document, &self.page.values, node).text {
                self.put(node, text, if let Key::Char(letter) = key { Some(letter) } else { None });
            }
        }
    }

    fn run(&mut self) {
        // Quando se desenhou, para uma página que não para de mudar não gastar o tempo todo.
        let mut drawn = 0;
        self.obey();
        while !self.closed {
            if let Some(trip) = self.trip.take() {
                self.go(trip);
                continue;
            }
            self.tell();
            self.report();
            // Só se desenha quando já não há nada à espera: quem escreve depressa não
            // fica a ver as letras chegarem atrasadas.
            let is_loading = !self.page.waiting.is_empty();
            let event = scripts::missed_event().inspect(|event| self.window.notice(*event));
            let Some((kind, a, b)) = event.or_else(|| self.window.wait(if self.is_old || is_loading { 0 } else { self.spare_time().min(self.nap()) })) else {
                let is_time = system::time() >= drawn + FRAME;
                if !(self.is_old && is_time) && self.work() {
                    continue;
                }
                if self.is_old {
                    self.is_old = false;
                    self.draw();
                    drawn = system::time();
                } else if is_loading {
                    self.load_picture();
                    self.is_old = true;
                }
                continue;
            };
            let next = match kind {
                abi::EVENT_CLOSE => return,
                abi::EVENT_KEY => key_of(a as u32).map_or(Next::Nothing, |key| self.key(key)),
                abi::EVENT_PRESS => self.click(a, b),
                abi::EVENT_DRAG if self.selecting => self.select_to(a, b),
                abi::EVENT_DRAG => self.drag(b),
                abi::EVENT_MENU => {
                    self.status.clear();
                    self.open_menu(a, b);
                    Next::Draw
                }
                abi::EVENT_CHOSEN => self.chosen(a as usize),
                abi::EVENT_RELEASE => {
                    (self.dragging, self.selecting) = (None, false);
                    Next::Nothing
                }
                abi::EVENT_WHEEL => {
                    self.scroll_by(-a * STEP);
                    Next::Draw
                }
                abi::EVENT_RESIZED => {
                    self.arrange();
                    Next::Draw
                }
                abi::EVENT_ORDER => {
                    self.obey();
                    Next::Nothing
                }
                _ => Next::Nothing,
            };
            self.follow_up(next);
        }
    }

    fn follow_up(&mut self, next: Next) {
        match next {
            Next::Nothing => {}
            Next::Draw => self.is_old = true,
            Next::Go(place, form) => self.open(place, form, ""),
        }
    }
}

/// As imagens de uma página, cada uma com os nós onde aparece.
fn pictures_of(document: &Document, place: &Place) -> VecDeque<(Place, Vec<usize>)> {
    let mut found: VecDeque<(Place, Vec<usize>)> = VecDeque::new();
    let all = document.inside(0).into_iter().map(|index| (index, &document.nodes[index]));
    for (index, node) in all.filter(|(_, node)| node.name == "img") {
        // Muitos sites só põem a imagem verdadeira quando se chega perto dela.
        let real = node.attribute("src").filter(|link| !link.starts_with("data:"));
        let Some(link) = real.or(node.attribute("data-src")).or(node.attribute("data-original")) else { continue };
        let name = link.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        if [".svg", ".webp", ".avif", ".ico"].iter().any(|end| name.ends_with(end)) {
            continue;
        }
        let Some(from) = place.join(link) else { continue };
        match found.iter().position(|(other, _)| *other == from) {
            Some(known) => found[known].1.push(index),
            None if found.len() < MAX_PICTURES => found.push_back((from, Vec::from([index]))),
            None => {}
        }
    }
    found
}

fn title_of(page: &Page) -> String {
    if page.title.is_empty() { TITLE.to_string() } else { format!("{} - {TITLE}", page.title) }
}

/// O HTML a mostrar para o que veio do servidor ou do disco.
fn is_picture(data: &[u8]) -> bool {
    [&b"\x89PNG\r\n"[..], b"\xff\xd8\xff", b"GIF8"].iter().any(|start| data.starts_with(start))
}

/// Uma página só com esta imagem.
fn picture_page(path: &str, address: &str) -> String {
    let name = path.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or("");
    format!("<title>{}</title><img src=\"{}\" alt=\"Esta imagem está estragada\">", escape(name), escape(address))
}

fn source_of(path: &str, kind: &str, response: &Response) -> String {
    let name = path.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or("");
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension).to_ascii_lowercase();
    let is_html = kind.contains("html") || kind.contains("xml") || kind.is_empty() && matches!(&extension[..], "html" | "htm" | "xhtml");
    if is_html {
        return response.text();
    }
    let is_text = kind.starts_with("text/") || kind.contains("json") || kind.contains("javascript");
    if is_text || kind.is_empty() && core::str::from_utf8(&response.body).is_ok() {
        return format!("<title>{}</title><pre>{}</pre>", escape(name), escape(&response.text()));
    }
    if kind.is_empty() {
        return message("Isto não é texto", "O navegador só sabe mostrar páginas e texto.");
    }
    // Tudo o resto guarda-se no disco, sem estragar o que já lá estiver.
    let clean: String = name.chars().filter(|letter| letter.is_alphanumeric() || "._-".contains(*letter)).take(60).collect();
    let clean = if clean.trim_matches('.').is_empty() { String::from("ficheiro") } else { clean };
    // Sempre na mesma pasta: um site não pode escolher onde escreve.
    let _ = system::make_folder(DOWNLOADS);
    let names = core::iter::once(format!("{DOWNLOADS}/{clean}")).chain((2..100).map(|number| format!("{DOWNLOADS}/{number}-{clean}")));
    for path in names {
        if system::read_file(&path).is_ok() {
            continue;
        }
        return match system::write_file(&path, &response.body) {
            Ok(()) => message("Guardado", &format!("Isto não é uma página. Ficou no disco em {path}, com {} KiB.", response.body.len().div_ceil(1024))),
            Err(_) => message("Não deu", "O ficheiro não cabe no disco."),
        };
    }
    message("Não deu", "Já há ficheiros a mais com este nome.")
}

fn key_of(code: u32) -> Option<Key> {
    Some(match code {
        abi::KEY_ENTER => Key::Enter,
        abi::KEY_TAB => Key::Tab,
        abi::KEY_BACKSPACE => Key::Backspace,
        abi::KEY_DELETE => Key::Delete,
        abi::KEY_ESCAPE => Key::Escape,
        abi::KEY_UP => Key::Up,
        abi::KEY_DOWN => Key::Down,
        abi::KEY_LEFT => Key::Left,
        abi::KEY_RIGHT => Key::Right,
        abi::KEY_HOME => Key::Home,
        abi::KEY_END => Key::End,
        abi::KEY_PAGE_UP => Key::PageUp,
        abi::KEY_PAGE_DOWN => Key::PageDown,
        code if code >= abi::KEY_CTRL => Key::Ctrl(char::from_u32(code - abi::KEY_CTRL)?),
        code => Key::Char(char::from_u32(code)?),
    })
}

#[no_mangle]
fn main() {
    let Ok(window) = Window::open(TITLE, 960, 620) else {
        println!("O navegador precisa do ambiente de trabalho.");
        return;
    };
    let mut browser = Browser::new(window);
    let argument = system::arguments();
    if let Some(place) = understand(&argument).filter(|place| *place != Place::Home) {
        browser.open(place, None, "");
    }
    browser.run();
}
