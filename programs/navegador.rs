//! O navegador. É um programa como os outros: uma página com más intenções só lhe
//! pode estragar a memória a ele.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "navegador/audio/mod.rs"]
#[allow(dead_code)]
mod audio;
#[path = "navegador/bend.rs"]
mod bend;
#[path = "navegador/board.rs"]
mod board;
#[path = "navegador/boxes.rs"]
mod boxes;
#[path = "navegador/brush.rs"]
mod brush;
#[path = "../src/crc.rs"]
mod crc;
#[path = "navegador/css/mod.rs"]
#[allow(dead_code)]
mod css;
#[path = "navegador/dom.rs"]
mod dom;
#[path = "navegador/editable.rs"]
mod editable;
#[path = "navegador/entries.rs"]
mod entries;
#[path = "navegador/fields.rs"]
mod fields;
#[path = "navegador/forms.rs"]
mod forms;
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
#[path = "navegador/layout.rs"]
mod layout;
#[path = "navegador/library.rs"]
mod library;
#[path = "../src/line.rs"]
#[allow(dead_code)]
mod line;
#[path = "navegador/easel.rs"]
mod easel;
#[path = "navegador/gradient.rs"]
mod gradient;
#[path = "navegador/grounds.rs"]
mod grounds;
#[path = "navegador/frames.rs"]
mod frames;
#[path = "navegador/rounds.rs"]
mod rounds;
#[path = "navegador/typed.rs"]
mod typed;
#[path = "navegador/veils.rs"]
mod veils;
#[path = "navegador/glass.rs"]
mod glass;
#[path = "navegador/scrolls.rs"]
mod scrolls;
#[path = "navegador/shades.rs"]
mod shades;
#[path = "navegador/faces/mod.rs"]
mod faces;
#[path = "navegador/folds.rs"]
mod folds;
#[path = "../src/font.rs"]
#[allow(dead_code)]
mod font;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
#[path = "navegador/orders.rs"]
mod orders;
#[path = "navegador/page.rs"]
mod page;
#[path = "navegador/painter.rs"]
mod painter;
#[path = "navegador/popup.rs"]
mod popup;
#[path = "navegador/preload.rs"]
mod preload;
#[path = "navegador/press.rs"]
mod press;
#[path = "navegador/print.rs"]
mod print;
#[path = "../src/picture/mod.rs"]
mod picture;
#[path = "../src/picture/write.rs"]
#[allow(dead_code)]
mod picture_writer;
#[path = "navegador/reader.rs"]
mod reader;
#[path = "navegador/reels.rs"]
mod reels;
#[path = "navegador/scripts.rs"]
mod scripts;
#[path = "navegador/transfers.rs"]
mod transfers;
#[path = "navegador/decode.rs"]
mod decode;
#[path = "navegador/selector.rs"]
mod selector;
#[path = "navegador/sheets.rs"]
mod sheets;
#[path = "navegador/saved.rs"]
mod saved;
#[path = "navegador/shapes.rs"]
mod shapes;
#[path = "navegador/speakers.rs"]
mod speakers;
#[path = "navegador/cipher.rs"]
#[allow(dead_code)]
mod cipher;
#[path = "navegador/motion.rs"]
mod motion;
#[path = "navegador/studio.rs"]
mod studio;
#[path = "navegador/svg.rs"]
mod svg;
#[path = "navegador/workers.rs"]
mod workers;
#[path = "navegador/framed.rs"]
mod framed;
#[path = "wav.rs"]
#[allow(dead_code)]
mod wav;

core::arch::global_asm!(include_str!("../crc.s"));

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use board::Board;
use css::look::Cursor;
use css::{Sheet, Styles};
use entries::Entry;
use html::Document;
use http::{Response, Session, Stream, Url};
use keys::Key;
use line::Line;
use orders::Pending;
use page::{colors, Area, Field, Item, Kind, Layout, Mark, Sizes, Spot, Value, Values};
use painter::Painter;
use picture::Picture;
use popup::Popup;
use scrolls::{Align, Step};
use reader::Numbers;
use selector::Touch;
use scripts::{Script, Trip};
use sheets::{Image, Ready};
use system::{abi, Connection, Window};
use typed::{draw_line, key_of};

const TITLE: &str = "Navegador";
const TABS: i32 = 30;
const BAR: i32 = 76;
const SCROLL: i32 = 12;
const STEP: i32 = 60;
/// Os milésimos entre dois desenhos da janela.
const FRAME: u64 = 30;
/// O mesmo para o que as folhas de estilo mexem: a que se vê, e a que está fora da janela.
const MOVE: u64 = 16;
const FAR_MOVE: u64 = 400;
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
<tr><td><code>Ctrl+P</code><td>guardar a página em PDF
<tr><td><code>Ctrl+M</code><td>calar as páginas, ou voltar a ouvi-las
<tr><td><code>Backspace</code><td>voltar atrás
<tr><td><code>Tab</code><td>saltar de campo em campo
<tr><td><code>+</code> e <code>-</code><td>letras maiores ou mais pequenas
<tr><td><code>Escape</code><td>desistir de uma página que não chega, ou parar os programas dela</table>
<p><small>As páginas aparecem com as cores e a arrumação delas, e os programas que trazem também correm. O som ouve-se; vídeos e alguns desenhos ainda não se veem.</small></p>";

#[derive(Clone, Copy, PartialEq)]
enum Internal {
    Bookmarks,
    History,
}

impl Internal {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_end_matches('/');
        if text.eq_ignore_ascii_case("vibe://favoritos") {
            Some(Self::Bookmarks)
        } else if text.eq_ignore_ascii_case("vibe://historico") {
            Some(Self::History)
        } else {
            None
        }
    }

    fn show(self) -> &'static str {
        match self {
            Self::Bookmarks => "vibe://favoritos",
            Self::History => "vibe://historico",
        }
    }
}

#[derive(Clone, PartialEq)]
enum Place {
    Home,
    /// Uma página do próprio navegador (`vibe://favoritos`, `vibe://historico`).
    Internal(Internal),
    /// Um ficheiro do disco. Só se chega lá pela barra ou a partir de outro ficheiro.
    File(String),
    Web(Url),
    /// O que vem escrito no próprio endereço. Serve para imagens e folhas de estilo, e não para
    /// abrir páginas.
    Data(String),
    Vibe(String),
}

impl Place {
    fn show(&self) -> String {
        match self {
            Place::Home => String::new(),
            Place::Internal(internal) => internal.show().to_string(),
            Place::File(path) => path.clone(),
            Place::Web(url) => url.show(),
            Place::Data(link) => link.clone(),
            Place::Vibe(name) => alloc::format!("vibe://{name}"),
        }
    }

    /// Onde vai dar uma ligação que está nesta página.
    fn join(&self, link: &str) -> Option<Self> {
        match self {
            _ if link.starts_with("data:") => Some(Place::Data(link.to_string())),
            Place::Web(url) => url.join(link).map(Place::Web),
            Place::Internal(_) if link.starts_with('/') => Some(Place::File(link.to_string())),
            Place::Home | Place::Internal(_) if Internal::parse(link).is_some() => Internal::parse(link).map(Place::Internal),
            _ if link.contains("://") => Url::parse(link).map(Place::Web),
            Place::File(path) => {
                // As contas com `..` são as mesmas dos endereços.
                let url = Url { secure: false, host: "disco".into(), port: 80, path: path.clone() };
                url.join(link).filter(|url| url.host == "disco").map(|url| Place::File(url.path))
            }
            Place::Home | Place::Internal(_) | Place::Data(_) | Place::Vibe(_) => None,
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
    /// Que linha está em cima nas caixas de texto e nas listas que têm mais do que se vê.
    rolls: BTreeMap<usize, i32>,
    styles: Styles,
    /// Podem faltar folhas de estilo que se pediram depois de a página chegar.
    wants_sheets: bool,
    layout: Layout,
    scroll: i32,
    marked: Option<editable::Marked>,
    title: String,
    /// As imagens que faltam: de onde vêm e em que nós aparecem.
    waiting: VecDeque<(Place, Vec<usize>)>,
    /// Que imagem é a de cada nó, das que já se pediram.
    wanted: BTreeMap<usize, Place>,
    sizes: Sizes,
    /// Já no tamanho em que se mostram; a chave é o nó.
    pictures: BTreeMap<usize, Rc<Shown>>,
    /// De como estava cada desenho da página quando se pintou, e em que tamanho.
    drawn: BTreeMap<usize, (u64, i32, i32)>,
    /// As folhas onde os programas dela pintam.
    easels: BTreeMap<usize, brush::Canvas>,
    /// As imagens que eles fizeram, pelo endereço que lhes deram.
    lent: BTreeMap<String, String>,
    /// O que ela tem a tocar.
    hall: Rc<audio::hall::Hall>,
    dots: usize,
    /// As imagens dela que se mexem.
    reels: Vec<reels::Moving>,
    /// As imagens dos fundos, pelo endereço. Nada se não prestarem.
    backdrops: BTreeMap<String, Option<Rc<Image>>>,
    waiting_backdrops: VecDeque<String>,
    ready: Ready,
    /// O número de cada coisa que se pode usar.
    numbers: Numbers,
    /// Porque é que esta página não é a que se pediu.
    problem: Option<String>,
    /// As páginas que tem nos `<iframe>`, e se é preciso ver se mudaram.
    frames: Vec<framed::Inner>,
    wants_frames: bool,
    /// Em qual delas se carregou, para onde vão as teclas, e por cima de qual anda o rato.
    active_frame: Option<usize>,
    pressed_frame: Option<usize>,
    hovered_frame: Option<usize>,
    /// Está numa caixa de areia sem origem sua.
    is_opaque: bool,
    /// Os recados para quem a tem dentro, que saem quando essa volta ao seu lugar.
    outbox: Vec<workers::Letter>,
    /// De quem é a vez de ter programas a correr.
    turn: u32,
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
            rolls: BTreeMap::new(),
            styles: Styles::default(),
            wants_sheets: false,
            layout: Layout::default(),
            scroll: 0,
            marked: None,
            waiting: VecDeque::new(),
            wanted: BTreeMap::new(),
            sizes: Sizes::new(),
            pictures: BTreeMap::new(),
            drawn: BTreeMap::new(),
            easels: BTreeMap::new(),
            lent: BTreeMap::new(),
            hall: Rc::default(),
            dots: 0,
            reels: Vec::new(),
            backdrops: BTreeMap::new(),
            waiting_backdrops: VecDeque::new(),
            ready: Ready::default(),
            numbers: Numbers::default(),
            problem: None,
            frames: Vec::new(),
            wants_frames: true,
            active_frame: None,
            pressed_frame: None,
            hovered_frame: None,
            is_opaque: false,
            outbox: Vec::new(),
            turn: 0,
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
    /// Deixa ver o que está por trás.
    is_clear: bool,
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
    pub const PRINT: &str = "Guardar em PDF";
}

const PREVIEW_INTERVAL: u64 = 300;

struct Preview {
    entry: Place,
    watch: String,
    revision: Option<u64>,
    next: u64,
}

impl Preview {
    fn new(path: &str) -> Self {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        // A raiz e as pastas onde o navegador escreve não são pastas de projeto.
        let own = folder.split('/').nth(1).unwrap_or("");
        let watch = if matches!(own, "" | "sites" | "transferencias") { path } else { folder };
        Self {
            entry: Place::File(path.to_string()),
            watch: watch.to_string(),
            revision: system::file_revision(watch),
            next: system::time() + PREVIEW_INTERVAL,
        }
    }

    fn delay(&self, place: &Place) -> u64 {
        if place == &self.entry { self.next.saturating_sub(system::time()) } else { u64::MAX }
    }

    fn changed(&mut self, place: &Place) -> bool {
        if self.delay(place) != 0 {
            return false;
        }
        self.next = system::time() + PREVIEW_INTERVAL;
        let revision = system::file_revision(&self.watch);
        revision.is_some() && core::mem::replace(&mut self.revision, revision) != revision
    }
}

struct Tab {
    address: String,
    title: String,
    scroll: i32,
    back: Vec<Page>,
    forward: Vec<Page>,
}

struct Browser {
    window: Window,
    tabs: Vec<Tab>,
    active_tab: usize,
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
    /// Para onde vai a ligação debaixo do rato.
    hint: Option<String>,
    /// A que altura da barra se agarrou, enquanto se puxa por ela.
    dragging: Option<i32>,
    /// A barra de uma caixa que se está a arrastar: ver `Layout::grab`.
    grip: Option<(usize, bool, i32)>,
    /// Algo mudou de sítio ou de tamanho desde que os programas olharam.
    look_again: bool,
    selection: Option<Selection>,
    /// Se o cursor de um `contenteditable` está pintado.
    blink: bool,
    /// O rato está a escolher texto.
    selecting: bool,
    /// Quando e onde foi o último clique no texto, para o duplo clique.
    last_press: (u64, Spot),
    /// O menu aberto, e a ligação que estava debaixo do rato.
    menu: Vec<&'static str>,
    pointed: Option<usize>,
    /// Onde anda o rato, a forma que tem e a etiqueta que está por baixo dele.
    pointer: Option<(i32, i32)>,
    shape: u64,
    hover: Option<usize>,
    /// A etiqueta em que se está a carregar.
    active: Option<usize>,
    /// Falso se o rato ou a página mudaram de sítio desde a última vez que se viu.
    is_felt: bool,
    /// Quando é que as animações podem andar outra vez.
    next_move: u64,
    /// O que `touched` dizia quando se arrumou a página.
    felt: Touch,
    closed: bool,
    /// O que se vê já não é o que está na janela.
    is_old: bool,
    /// O nó da página onde se carregou no botão do rato, enquanto não se larga.
    pressed: Option<usize>,
    /// Se a última tecla veio com shift.
    has_shift: bool,
    /// O bocado da página que os programas dela pintaram de novo, se for só isso que mudou.
    wet: Option<Area>,
    /// O que cada site guarda, para sempre e só enquanto a janela está aberta.
    stored: BTreeMap<String, [BTreeMap<String, String>; 2]>,
    /// As bases de dados (`indexedDB`) de cada site, já escritas como texto.
    databases: BTreeMap<String, String>,
    /// Os sites com coisas que ainda não estão no disco, e quando se guardam.
    unsaved: Vec<(String, u64)>,
    /// A pessoa calou as páginas, e se há alguma coisa para calar.
    is_muted: bool,
    has_sound: bool,
    /// Quando se volta a dizer à página onde vai a música.
    next_told: u64,
    /// Para onde um programa da página quer ir.
    trip: Option<Trip>,
    /// Os números das coisas veem-se por cima da página.
    shows_numbers: bool,
    /// A folha para que se arruma a página, enquanto se guarda em PDF.
    paper: Option<css::View>,
    /// A última vez que se carregou na página ou numa tecla: só logo a seguir é que ela pode pedir
    /// para se guardar em PDF, e só uma vez.
    pressed_at: Option<u64>,
    wants_print: bool,
    /// Aquilo em que uma ordem do terminal acabou de mexer, e até quando fica marcado.
    glow: Option<(usize, u64)>,
    pending: Option<Pending>,
    /// O que se está a fazer num campo, e o balão que ele abriu.
    entry: Entry,
    popup: Option<Popup>,
    /// Quantas páginas já se abriram.
    visits: u32,
    /// O último recado de uma página, dos que ela mostra numa janela.
    said: String,
    /// Quantas páginas há por fora da que está em `page`, enquanto se trata de uma de dentro, e
    /// de onde são.
    depth: u32,
    ancestors: Vec<String>,
    /// As últimas folhas de estilo, e de onde vieram.
    /// O que se vai buscar antes de fazer falta.
    preload: preload::Preload,
    sheets: Vec<(String, Rc<Sheet>)>,
    /// As letras que os sites trouxeram, por endereço.
    faces: Vec<(String, Rc<faces::Face>)>,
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

/// Quantas ligações ficam abertas à espera de mais pedidos. Um programa pode ter vinte e quatro.
const CONNECTIONS: usize = 6;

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
    fn now_ms() -> u64 { system::time() }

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
        http::Error::Timeout => "O servidor demorou demasiado.",
        http::Error::UnsafeRedirect => "O redirecionamento foi bloqueado por segurança.",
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
fn transfers_page() -> String {
    let folder = "/transferencias";
    match system::list_files(folder) {
        Ok(files) if !files.is_empty() => {
            let mut html = String::from("<title>Transferências</title><h1>Transferências</h1><ul>");
            for name in files {
                let path = format!("{folder}/{}", name);
                html.push_str(&format!("<li><a href='{}'>{}</a>", escape(&path), escape(&name)));
            }
            html.push_str("</ul>");
            html
        }
        Ok(_) => String::from("<title>Transferências</title><h1>Transferências</h1><p>Não há transferências.</p>"),
        Err(_) => String::from("<title>Transferências</title><h1>Transferências</h1><p>Não há transferências.</p>"),
    }
}

fn understand(text: &str) -> Option<Place> {
    let text = text.trim();
    if text.is_empty() {
        return Some(Place::Home);
    }
    if text == "vibe://transferencias" {
        return Some(Place::Vibe(String::from("transferencias")));
    }
    if text.starts_with('/') {
        return Some(Place::File(text.to_string()));
    }
    if let Some(internal) = Internal::parse(text) {
        return Some(Place::Internal(internal));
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

/// Onde está o puxador da barra de deslizar, se a página não couber toda.
fn thumb(window: Board, page: &Page) -> Option<(i32, i32)> {
    let view = window.height - BAR;
    if page.layout.height <= view || view < 40 || page.layout.is_still {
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
    fn sync_tab(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.back = core::mem::take(&mut self.back);
            tab.forward = core::mem::take(&mut self.forward);
            tab.address = self.page.trail.get(self.page.step).cloned().unwrap_or_default();
            tab.title = if self.page.title.is_empty() { String::from("Início") } else { self.page.title.chars().take(16).collect() };
            tab.scroll = self.page.scroll;
        }
    }

    fn new_tab(&mut self) -> Next {
        if self.tabs.len() >= 8 { return Next::Nothing; }
        self.sync_tab();
        self.tabs.push(Tab { address: String::new(), title: String::from("Início"), scroll: 0, back: Vec::new(), forward: Vec::new() });
        self.active_tab = self.tabs.len() - 1;
        self.focus_on(Focus::Address);
        self.line = Line::with_text("");
        Next::Go(Place::Home, None)
    }

    fn close_tab(&mut self) -> Next {
        if self.tabs.len() == 1 {
            self.closed = true;
            return Next::Nothing;
        }
        self.sync_tab();
        self.tabs.remove(self.active_tab);
        if self.active_tab >= self.tabs.len() { self.active_tab = self.tabs.len().saturating_sub(1); }
        let tab_address = self.tabs[self.active_tab].address.clone();
        self.back = core::mem::take(&mut self.tabs[self.active_tab].back);
        self.forward = core::mem::take(&mut self.tabs[self.active_tab].forward);
        if tab_address.is_empty() {
            Next::Go(Place::Home, None)
        } else {
            understand(&tab_address).map_or(Next::Go(Place::Home, None), |place| Next::Go(place, None))
        }
    }

    fn choose_tab(&mut self, index: usize) -> Next {
        if index >= self.tabs.len() { return Next::Nothing; }
        self.sync_tab();
        self.active_tab = index;
        let tab_address = self.tabs[index].address.clone();
        self.back = core::mem::take(&mut self.tabs[index].back);
        self.forward = core::mem::take(&mut self.tabs[index].forward);
        if tab_address.is_empty() {
            Next::Go(Place::Home, None)
        } else {
            understand(&tab_address).map_or(Next::Go(Place::Home, None), |place| Next::Go(place, None))
        }
    }

    fn new(window: Window) -> Self {
        let mut browser = Self {
            window,
            tabs: Vec::from([Tab { address: String::new(), title: String::from("Início"), scroll: 0, back: Vec::new(), forward: Vec::new() }]),
            active_tab: 0,
            page: Page::new(Place::Home, Document::parse("")),
            back: Vec::new(),
            forward: Vec::new(),
            search: Search::default(),
            session: Session::new(CONNECTIONS),
            focus: Focus::Address,
            line: Line::with_text(""),
            size: 16,
            status: String::new(),
            hint: None,
            dragging: None, grip: None, look_again: false,
            selection: None,
            blink: false,
            selecting: false,
            last_press: (0, (0, 0)),
            menu: Vec::new(),
            pointed: None,
            pointer: None,
            shape: abi::POINTER_ARROW,
            hover: None,
            active: None,
            is_felt: true,
            next_move: 0,
            felt: Touch::default(),
            closed: false,
            is_old: true,
            wet: None,
            pressed: None,
            has_shift: false,
            stored: BTreeMap::new(),
            databases: BTreeMap::new(),
            unsaved: Vec::new(),
            is_muted: false,
            has_sound: false,
            next_told: 0,
            trip: None,
            shows_numbers: false,
            paper: None,
            pressed_at: None,
            wants_print: false,
            glow: None,
            pending: None,
            entry: Entry::default(),
            popup: None,
            visits: 0,
            said: String::new(),
            depth: 0,
            ancestors: Vec::new(),
            sheets: Vec::new(),
            faces: Vec::new(),
            preload: Default::default(),
        };
        browser.page = browser.build(Place::Home, HOME);
        browser
    }

    fn build(&mut self, place: Place, source: &str) -> Page {
        let mut document = Document::parse(source);
        document.complete(0);
        let mut page = Page::new(place, document);
        page.styles.is_framed = self.depth > 0;
        self.preload_page(&page);
        self.load_sheets(&mut page);
        page.arrange(self.view(), Touch::default());
        page
    }

    /// As imagens novas, e as que passaram a ser outras.
    fn seek_pictures(&mut self) {
        let view = self.view();
        let page = &mut self.page;
        for (place, mut nodes) in pictures_of(page, &view) {
            nodes.retain(|node| page.wanted.get(node) != Some(&place));
            for node in &nodes {
                page.sizes.remove(node);
                page.pictures.remove(node);
                page.wanted.insert(*node, place.clone());
                page.unwatch(*node);
            }
            if !nodes.is_empty() {
                page.waiting.push_back((place, nodes));
            }
        }
    }

    /// A primeira das que faltam que já cá está. Começa a ir buscar as outras.
    fn ready_picture(&mut self) -> Option<usize> {
        let places: Vec<Place> = self.page.waiting.iter().map(|(place, _)| place.clone()).collect();
        let mut ready = None;
        for (at, place) in places.iter().enumerate() {
            if !self.hold_place(place) && ready.is_none() {
                ready = Some(at);
            }
        }
        ready
    }

    /// Vai buscar a próxima imagem que falta. Se entretanto houver algo para fazer, fica
    /// para depois.
    fn load_picture(&mut self) {
        let Some(at) = self.ready_picture() else { return };
        let Some((place, mut nodes)) = self.page.waiting.remove(at) else { return };
        // Entretanto podem ter passado a ser outras.
        nodes.retain(|node| self.page.wanted.get(node) == Some(&place));
        if nodes.is_empty() {
            return;
        }
        let data = match &place {
            Place::File(path) => system::read_file(path).map_err(http::Error::Network),
            Place::Web(url) => self.ask(url.clone(), None, Errand::Shy).map(|(_, response)| response.body),
            Place::Data(link) => page::unpack(link).ok_or(http::Error::Network(GAVE_UP - 1)),
            Place::Home | Place::Internal(_) | Place::Vibe(_) => return,
        };
        if matches!(data, Err(http::Error::Network(GAVE_UP))) {
            return self.page.waiting.push_front((place, nodes));
        }
        self.place_picture(data.ok().as_deref(), &nodes);
    }

    fn place_picture(&mut self, data: Option<&[u8]>, nodes: &[usize]) {
        let room = MAX_PAGE_DOTS.saturating_sub(self.page.dots);
        let picture = data.and_then(|data| Image::read(data, MAX_DOTS));
        let size = picture.as_ref().map_or((0, 0), Image::size);
        let known = |page: &Page, node: &usize| page.layout.items.iter().any(|item| item.kind == Kind::Picture(*node));
        // Se a página já guardou lugar para ela, não é preciso arrumar tudo outra vez.
        let ready = size.0 > 0 && nodes.iter().all(|node| known(&self.page, node));
        self.page.sizes.extend(nodes.iter().map(|node| (*node, size)));
        if !ready {
            self.arrange_around(self.page.scroll);
        }
        let is_good = picture.is_some();
        if let Some(picture) = &picture {
            self.keep(picture, nodes, room);
        }
        if let (Some(Image::Dots(_)), Some(data)) = (&picture, data) {
            self.page.watch(data, nodes, None);
        }
        self.tell_picture(nodes, is_good, picture.map(|picture| picture.whole()));
    }

    /// Guarda a imagem no tamanho em que cada nó a mostra.
    fn keep(&mut self, picture: &Image, nodes: &[usize], room: usize) {
        let mut done: Vec<((i32, i32), Rc<Shown>)> = Vec::new();
        let zoom = self.size as f32 / 16.0;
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
                    let (fit, corners, is_blocky) = self.page.frame_of(item, node);
                    let shown = Rc::new(picture.fitted((item.w, item.h), fit, corners, zoom, is_blocky));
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
        let texts = |layout: &Layout| -> Vec<i32> { layout.items.iter().filter(|item| item.pin == 0 && item.scroll == 0 && matches!(item.kind, Kind::Text { .. })).map(|item| item.y).collect() };
        let before = texts(&self.page.layout);
        let mark = before.iter().position(|y| *y >= line).filter(|_| line > 0);
        self.lay();
        let after = texts(&self.page.layout);
        if let Some(moved) = mark.and_then(|mark| Some(after.get(mark)? - before[mark])).filter(|_| before.len() == after.len()) {
            self.page.scroll += moved;
        }
        self.scroll_by(0);
    }

    fn arrange(&mut self) {
        self.selection = None;
        let old = self.page.layout.height.max(1);
        self.lay();
        // Com outro tamanho podem servir outras folhas.
        self.page.wants_sheets = true;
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

    /// Onde estão o cursor, o rato e o botão dele.
    fn touched(&self) -> Touch {
        [if let Focus::Field(node) = self.focus { Some(node) } else { None }, self.hover, self.active]
    }

    /// A página é outra: o que estava debaixo do rato já não existe.
    fn lift_pointer(&mut self) {
        (self.hover, self.active, self.felt, self.is_felt, self.pressed) = (None, None, Touch::default(), false, None);
        (self.entry, self.popup) = (Entry::default(), None);
    }

    /// Vê por cima de que é que está o rato, e se isso ou o cursor mudam o aspeto da página.
    fn feel(&mut self) {
        let (width, bar) = (self.window.width, BAR);
        let spot = self.pointer.filter(|(x, y)| *y >= bar && *x < width - SCROLL).map(|(x, y)| (x, y - bar + self.page.scroll));
        let layout = &self.page.layout;
        // O que está debaixo de um balão não dá por nada.
        let is_covered = self.pointer.is_some_and(|(x, y)| self.popup.as_ref().is_some_and(|popup| popup.has(x, y)));
        let spot = spot.filter(|_| !is_covered);
        let old = self.hover;
        self.hover = spot.and_then(|(x, y)| page::at(&self.page.document, layout, x, y));
        // As setas de um campo de números só se veem com o rato em cima.
        let has_arrows = |node: Option<usize>| node.is_some_and(|node| page::field(&self.page.document, node) == Some(Field::Number));
        self.is_old |= self.hover != old && (has_arrows(old) || has_arrows(self.hover));
        let is_text = || spot.and_then(|(x, y)| page::top(layout, x, y)).is_some_and(|item| matches!(item.kind, Kind::Text { .. }));
        let look = self.hover.and_then(|node| layout.looks.get(node)?.as_ref());
        let shape = match look.map_or(Cursor::Auto, |look| look.letters.cursor) {
            Cursor::Hand => abi::POINTER_HAND,
            Cursor::Beam => abi::POINTER_BEAM,
            Cursor::Auto if is_text() || self.pointer.is_some_and(|(x, y)| y < bar && x >= FIELD_X) => abi::POINTER_BEAM,
            _ => abi::POINTER_ARROW,
        };
        if core::mem::replace(&mut self.shape, shape) != shape {
            self.window.point(shape);
        }
        let hint = self.hover.and_then(|node| self.link_around(node));
        if hint != self.hint {
            (self.hint, self.is_old) = (hint, true);
        }
        self.restyle();
        if self.page.script.is_some() {
            self.tell_pointer();
        }
        self.feel_frame();
        // O que mudou agora só se volta a ver quando houver outra razão: senão nunca mais acabava.
        self.is_felt = true;
    }

    /// Para onde vai a ligação onde este nó está.
    fn link_around(&self, node: usize) -> Option<String> {
        let document = &self.page.document;
        let mut around = core::iter::successors(Some(node), |node| document.nodes[*node].parent);
        let link = around.find_map(|node| document.nodes[node].attribute("href").filter(|_| document.nodes[node].name == "a"))?;
        self.page.join(link).map(|place| place.show())
    }

    /// Mexe o que se estiver a mexer.
    fn animate(&mut self) {
        let began = system::time();
        if self.page.styles.next(began) != Some(0) {
            return self.tell_moves();
        }
        // O que não se vê só anda de vez em quando.
        let (top, bottom) = (self.page.scroll - 60, self.page.scroll + self.window.height + 60);
        let is_near = self.page.styles.movers().any(|node| page::place(&self.page.document, &self.page.layout, node).is_none_or(|area| area.y < bottom && area.y + area.h > top));
        if self.page.step(self.view(), self.felt) {
            self.scroll_by(0);
            self.draw();
            self.is_old = false;
        }
        // Numa página pesada, um terço do tempo fica sempre para o resto.
        let now = system::time();
        self.next_move = now + ((now - began) / 2).max(if is_near { MOVE } else { FAR_MOVE });
        self.tell_moves();
    }

    /// Quanto se pode esperar sem deixar nada parado a meio.
    fn stillness(&self) -> u64 {
        let now = system::time();
        self.page.styles.next(now).map_or(u64::MAX, |left| left.max(self.next_move.saturating_sub(now)))
    }

    /// Arruma a página outra vez, se alguma regra quiser saber por onde anda o rato ou o cursor.
    fn restyle(&mut self) {
        let (old, new) = (self.felt, self.touched());
        if old == new {
            return;
        }
        let document = &self.page.document;
        let around = |node: Option<usize>| core::iter::successors(node, |node| document.nodes[*node].parent).collect::<Vec<_>>();
        let mut changed = Vec::new();
        for (old, new) in old.into_iter().zip(new) {
            let (old, new) = (around(old), around(new));
            changed.extend(old.iter().filter(|node| !new.contains(node)));
            changed.extend(new.iter().filter(|node| !old.contains(node)));
        }
        self.felt = new;
        if !self.page.styles.minds(document, &changed) {
            return;
        }
        let count = self.page.layout.items.len();
        self.lay();
        if self.page.layout.items.len() != count {
            self.selection = None;
        }
        self.scroll_by(0);
        self.is_old = true;
    }

    fn scroll_by(&mut self, amount: i32) {
        self.is_felt = false;
        let last = (self.page.layout.height - (self.window.height - BAR)).max(0);
        let old = self.page.scroll;
        self.page.scroll = self.page.scroll.saturating_add(amount).clamp(0, last);
        if self.page.scroll != old {
            self.close_popup();
        }
        self.page.layout.hold(self.page.scroll);
    }

    /// A pessoa quer andar: primeiro nas caixas à volta de `node` e, quando chegam ao fim, na página.
    fn user_scroll(&mut self, node: Option<usize>, is_down: bool, step: Step) {
        if node.is_some_and(|node| self.page.layout.wheel(&mut self.page.document, node, is_down, step)) {
            self.boxes_moved();
        } else if is_down && !self.page.layout.is_still {
            let view = self.window.height - BAR;
            self.scroll_by(match step {
                Step::Dots(dots) => dots,
                Step::Page(way) => way * (view - STEP),
                Step::End(way) => way * (i32::MAX / 2),
            });
        }
    }

    /// Uma caixa deslizou: o que está debaixo do rato é outro.
    fn boxes_moved(&mut self) {
        self.is_felt = false;
        self.close_popup();
    }

    /// Onde carregam as teclas que deslizam: onde está o cursor dos programas, ou o rato.
    fn keys_at(&mut self) -> Option<usize> {
        let focus = self.focused_by_scripts();
        let (document, layout) = (&self.page.document, &self.page.layout);
        let is_inside = |node: &usize| core::iter::successors(Some(*node), |node| document.nodes[*node].parent).any(|node| layout.scroller(node).is_some());
        focus.filter(is_inside).or(self.hover)
    }

    /// Onde está no ecrã o nó mais de dentro debaixo deste ponto da janela.
    fn node_under(&self, x: i32, y: i32) -> Option<usize> {
        page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll).filter(|_| y >= BAR)
    }

    /// Desliza as caixas à volta de um nó até se ver o que está em `area`, e diz onde ficou.
    fn reveal(&mut self, node: usize, area: Area) -> Area {
        self.page.layout.reveal(&mut self.page.document, node, area, Align::Center, Align::Nearest)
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
        let item = &self.page.layout.items[mark.item];
        let (source, area) = (item.source, Area { x: item.x, y: item.y, w: item.w, h: item.h });
        let y = self.reveal(source, area).y;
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

    fn painter(&self) -> Painter<'_> {
        Painter { window: Board::screen(&self.window), page: &self.page, focus: self.focus, line: &self.line, search: &self.search, selection: self.selection.map(Selection::sorted), shows_numbers: self.shows_numbers, glow: self.glow.map(|(node, _)| node), hover: self.hover, active: self.active, entry: &self.entry }
    }

    /// Pinta só este bocado da folha. Falso se houver algo por cima dela, e tiver de ser tudo.
    fn draw_part(&mut self, area: Area) -> bool {
        if self.shows_numbers || self.popup.is_some() || self.glow.is_some() || self.focus == Focus::Find || !self.status.is_empty() || self.hint.is_some() || self.page.layout.is_misty() {
            return false;
        }
        let view = Area { x: 0, y: BAR, w: self.window.width - SCROLL, h: self.window.height - BAR };
        let area = Area { y: area.y - self.page.scroll + BAR, ..area }.meet(view);
        if area.w > 0 && area.h > 0 {
            self.painter().part(area);
            self.window.show_part(area.x, area.y, area.w, area.h);
        }
        true
    }

    fn draw(&mut self) {
        // Quem está dentro de outra não pinta a janela sozinho.
        if self.depth > 0 {
            self.is_old = true;
            return;
        }
        self.update_search();
        if self.shows_numbers {
            self.number_things();
        }
        self.wet = None;
        self.check_popup();
        self.painter().page();
        let window = &self.window;
        window.fill(0, 0, window.width, BAR, PANEL);
        for (index, tab) in self.tabs.iter().enumerate() {
            let x = index as i32 * 160;
            if x >= window.width - 180 { break; }
            window.rounded(x + 4, 4, 152, TABS - 8, if index == self.active_tab { ACCENT } else { BUTTON });
            let title: String = tab.title.chars().take(14).collect();
            window.text(x + 12, 12, 14, LIGHT, &title);
            window.text(x + 136, 12, 14, LIGHT, "×");
        }
        let plus_x = ((self.tabs.len() as i32 * 160).min(window.width - 180)).max(4);
        window.rounded(plus_x + 4, 4, 28, TABS - 8, BUTTON);
        window.text(plus_x + 13, 12, 16, LIGHT, "+");
        for (index, label) in BUTTONS.iter().enumerate() {
            let usable = match index {
                0 | 1 => self.can_travel(index == 0),
                _ => true,
            };
            window.rounded(button_x(index), TABS + 8, 30, 30, BUTTON);
            window.text(button_x(index) + 11, TABS + 15, 16, if usable { LIGHT } else { 0x5a6078 }, label);
        }
        let width = window.width - FIELD_X - 8;
        window.rounded(FIELD_X, TABS + 8, width, 30, DARK);
        let room = ((width - if self.has_sound { 60 } else { 32 }) / 8).max(1) as usize;
        if self.has_sound {
            speakers::draw_speaker(window, window.width - 34, TABS + 15, self.is_muted);
        }
        if self.focus == Focus::Address {
            draw_line(window, (FIELD_X + 12, TABS + 15), room, 16, LIGHT, self.line.text(), Some(self.line.after_cursor()));
        } else {
            let text = &self.page.trail[self.page.step];
            let color = match &self.page.place {
                Place::Web(url) if url.secure && self.page.problem.is_none() => GOOD,
                Place::Web(_) => WARNING,
                _ => DIM,
            };
            // O "https" vai a verde e o "http" a amarelo, para se reparar.
            let scheme = text.find("://").unwrap_or(0);
            let shown: String = text.chars().take(room).collect();
            window.text(FIELD_X + 12, TABS + 15, 16, LIGHT, &shown);
            if scheme > 0 && scheme <= shown.len() {
                window.fill(FIELD_X + 12, TABS + 15, scheme as i32 * 8, 17, DARK);
                window.text(FIELD_X + 12, TABS + 15, 16, color, &text[..scheme]);
            }
        }
        if self.focus == Focus::Find {
            self.draw_search();
        }
        if !self.status.is_empty() {
            draw_status(window, &self.status);
        } else if let Some(hint) = &self.hint {
            draw_status(window, hint);
        }
        self.draw_popup();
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
        match focus {
            Focus::Field(node) => self.begin_entry(node),
            _ => self.close_popup(),
        }
    }

    /// Vai buscar e mostra uma página nova, a partir do sítio com este nome.
    fn open(&mut self, place: Place, form: Option<String>, fragment: &str) {
        if let Place::File(path) = &place {
            // Os PDFs são com o Leitor.
            if path.to_lowercase().ends_with(".pdf") && system::open(path).is_ok() {
                self.status = format!("{path} abriu no Leitor.");
                self.is_old = true;
                return;
            }
        }
        self.go(Trip { place, form, fragment: fragment.to_string(), is_new: true });
    }

    fn go(&mut self, trip: Trip) {
        let Some((page, picture)) = self.fetch(trip.place, trip.form) else { return };
        let old = core::mem::replace(&mut self.page, page);
        // O que se carregou foi na outra.
        self.pressed_at = None;
        self.lift_pointer();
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
        if self.depth == 0 && trip.is_new {
            self.record_history();
        }
    }

    fn current_entry(&self) -> Option<(String, String)> {
        let url = match &self.page.place {
            Place::Web(url) => url.show(),
            Place::File(path) => path.clone(),
            _ => return None,
        };
        let title = if self.page.title.is_empty() { url.clone() } else { self.page.title.clone() };
        Some((url, title))
    }

    fn toggle_bookmark(&mut self) {
        let Some((url, title)) = self.current_entry() else {
            self.status = String::from("Esta página não se guarda nos favoritos.");
            return;
        };
        let mut entries = read_library(library::BOOKMARKS);
        let added = library::toggle(&mut entries, &url, &title);
        self.status = match write_library(library::BOOKMARKS, &entries) {
            Ok(()) if added => String::from("Guardado nos favoritos"),
            Ok(()) => String::from("Removido dos favoritos"),
            Err(_) => String::from("Não foi possível guardar os favoritos."),
        };
    }

    fn record_history(&self) {
        let Some((url, title)) = self.current_entry() else { return };
        let mut entries = read_library(library::HISTORY);
        let before = entries.first().cloned();
        library::record(&mut entries, &url, &title);
        if entries.first() == before.as_ref() {
            return;
        }
        let _ = write_library(library::HISTORY, &entries);
    }

    fn internal_page(&self, internal: Internal) -> String {
        match internal {
            Internal::Bookmarks => {
                let entries = read_library(library::BOOKMARKS);
                library::render_page("Favoritos", "Ainda não há favoritos. Carrega em Ctrl+D numa página para a guardar.", &entries, Internal::History.show(), "Histórico")
            }
            Internal::History => {
                let entries = read_library(library::HISTORY);
                library::render_page("Histórico", "Ainda não há páginas no histórico.", &entries, Internal::Bookmarks.show(), "Favoritos")
            }
        }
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
                let document = &self.page.document;
                self.tell_sheets((0..document.nodes.len()).filter(|node| document.nodes[*node].name == "link").collect());
            }
        }
        self.page.wants_frames = true;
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
            Place::Internal(internal) => self.build(Place::Internal(internal), &self.internal_page(internal)),
            Place::Vibe(_) => {
                let source = transfers_page();
                self.build(Place::Vibe(String::from("transferencias")), &source)
            }
            Place::Data(_) => {
                self.status = String::from("O navegador não abre páginas escritas no endereço.");
                return None;
            }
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

    fn request(&mut self, url: Url, mut request: http::Request<'_>, errand: Errand) -> Result<(Url, Response), http::Error<i64>> {
        if let Place::Web(source) = &self.page.place {
            if source.secure && !url.secure && errand != Errand::Page {
                return Err(http::Error::BadUrl);
            }
            if !source.same_origin(&url) && request.cookies == http::Share::Always {
                request.cookies = if errand == Errand::Page && request.method == "GET" {
                    http::Share::Navigation
                } else {
                    http::Share::Never
                };
            }
        }
        if errand != Errand::Page && request.cookies == http::Share::Always {
            request.cookies = http::Share::Home;
        }
        self.session.cookies.date = system::date();
        self.session.cookies.top = transfers::site_of(if let (Place::Web(here), false) = (&self.page.place, errand == Errand::Page) { here } else { &url });
        let is_get = request.method == "GET";
        if let Some(response) = self.session.cached(&url).filter(|_| is_get) {
            return Ok((url, response));
        }
        if is_get && errand != Errand::Page && request.body.is_empty() {
            if let Some(response) = self.take_preloaded(&url).map_err(http::Error::Network)? {
                return Ok((url, response));
            }
        }
        request.headers.push((String::from("Accept-Encoding"), String::from(decode::ACCEPTED)));
        if errand == Errand::Page && transfers::is_trusted(&url) {
            let navigation = [("Sec-Fetch-Site", "none"), ("Sec-Fetch-Mode", "navigate"), ("Sec-Fetch-Dest", "document"), ("Sec-Fetch-User", "?1")];
            request.headers.extend(navigation.map(|(name, value)| (String::from(name), String::from(value))));
        }
        let window = RefCell::new(&mut self.window);
        let impatience = if errand == Errand::Shy { 2 } else { 1 };
        self.session.now = system::time();
        let (url, mut response) = request.send(url, &mut self.session, |url, old| {
            let connection = match old {
                Some(old) => old.with_impatience(impatience),
                None => Connection::open_impatiently(&url.host, url.port, url.secure, impatience)?,
            };
            let mut watched = Watched { errand, connection, window: &window, received: 0, shown: system::time() };
            watched.look()?;
            Ok(watched)
        })?;
        if let Some(decoder) = response.header("content-encoding").and_then(decode::Decoder::for_encoding).filter(|_| !response.body.is_empty()) {
            response.body = decoder.whole(&response.body).ok_or(http::Error::BadAnswer)?;
        }
        if is_get {
            self.session.remember(&url, &response);
        }
        Ok((url, response))
    }

    fn load(&mut self, url: Url, form: Option<&str>) -> Result<(Url, Response), http::Error<i64>> {
        self.ask(url, form, Errand::Page)
    }

    fn can_travel(&self, backwards: bool) -> bool {
        if backwards { !self.back.is_empty() || self.page.step > 0 } else { !self.forward.is_empty() || self.page.step + 1 < self.page.trail.len() }
    }

    /// Anda na lista das páginas já vistas.
    fn travel(&mut self, backwards: bool) {
        // Uma página de dentro não leva a de fora a lado nenhum.
        if self.depth > 0 {
            return;
        }
        if self.step_inside(backwards) {
            return;
        }
        let (from, to) = if backwards { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let Some(page) = from.pop() else { return };
        let home = if let Place::Web(url) = &page.place { Some(url.clone()) } else { None };
        self.preload.clear(home);
        let has_programs = page.has_programs;
        to.push(core::mem::replace(&mut self.page, page).retired());
        self.lift_pointer();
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
            self.lift_pointer();
            self.settle(picture, "");
        }
    }

    fn reload(&mut self) -> Next {
        self.sheets.clear();
        Next::Go(self.page.place.clone(), None)
    }

    /// A que altura está o sítio da página com este nome.
    fn mark(&self, name: &str) -> Option<i32> {
        let document = &self.page.document;
        let nodes = &document.nodes;
        let is_it = |node: &usize| nodes[*node].attribute("id") == Some(name) || nodes[*node].name == "a" && nodes[*node].attribute("name") == Some(name);
        let found = document.inside(0).into_iter().find(is_it).and_then(|node| page::place(document, &self.page.layout, node)).map(|area| area.y);
        found.or((name == "top" || name.is_empty()).then_some(0))
    }

    /// Salta para lá.
    fn jump(&mut self, name: &str) {
        if let Some(y) = self.mark(name) {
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
        match self.page.join(&link) {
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
        let action = document.nodes[form].attribute("action").unwrap_or("");
        let is_post = document.nodes[form].attribute("method").is_some_and(|method| method.eq_ignore_ascii_case("post"));
        let destination = self.page.join(action);
        let secret = document.inside(0).into_iter().any(|id| {
            page::field(document, id) == Some(Field::Secret) && document.form(id) == Some(form)
        });
        if secret && !matches!((&self.page.place, &destination),
            (Place::Web(source), Some(Place::Web(target))) if is_post && source.secure && source.same_origin(target))
        {
            self.status = String::from("Uma palavra-passe só pode seguir por POST para o mesmo site seguro.");
            return Next::Draw;
        }
        let data = page::encode_form(document, &self.page.values, form, pressed);
        match destination {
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

    /// `spot` é o sítio do rato, se foi mesmo no campo que se carregou.
    fn press_field(&mut self, node: usize, spot: Option<(i32, i32)>) -> Next {
        let document = &self.page.document;
        let Some(kind) = page::field(document, node) else { return Next::Nothing };
        if document.is_disabled(node) {
            return Next::Nothing;
        }
        match kind {
            Field::Check => {
                let value = page::value(document, &self.page.values, node);
                self.page.values.insert(node, Value { on: !value.on, ..value });
                // Há páginas em que marcar uma caixa abre um menu.
                self.arrange_around(self.page.scroll);
            }
            Field::Radio => {
                page::choose(document, &mut self.page.values, node);
                self.arrange_around(self.page.scroll);
            }
            Field::Submit => return self.submit_from(node, Some(node)),
            Field::Button => self.status = String::from("Este botão não faz nada: a página não diz o quê."),
            _ => match spot {
                Some((x, y)) => _ = self.grab(node, x, y),
                None if page::takes_keys(document, node) => self.focus_on(Focus::Field(node)),
                None => {}
            },
        }
        Next::Draw
    }

    /// O próximo campo onde se pode escrever.
    fn next_field(&mut self) {
        let document = &self.page.document;
        // Com uma janela da página aberta, só se anda pelos campos dela.
        let modal = page::modal(document);
        let is_free = |node: &usize| page::takes_keys(document, *node) && modal.is_none_or(|modal| document.is_inside(*node, modal));
        let fields: Vec<(usize, i32)> = self.page.layout.items.iter().filter(|item| matches!(item.kind, Kind::Field(_))).filter_map(|item| Some((item.node?, item.y))).filter(|(node, _)| is_free(node)).collect();
        let now = match self.focus {
            Focus::Field(node) => fields.iter().position(|(other, _)| *other == node).map_or(0, |at| at + 1),
            _ => 0,
        };
        match fields.get(now) {
            Some((node, y)) => {
                let (node, y) = (*node, *y);
                self.focus_on(Focus::Field(node));
                let y = self.reveal(node, Area { x: 0, y, w: 0, h: 20 }).y;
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
        // Carrega-se no que se via com o rato ali.
        if self.pointer.replace((x, y)) != Some((x, y)) || !self.is_felt {
            self.feel();
        }
        self.status.clear();
        self.pressed_at = Some(system::time());
        if let Some(popup) = &mut self.popup {
            if popup.has(x, y) {
                let outcome = popup.press(x, y);
                self.take_outcome(outcome);
                return Next::Draw;
            }
            let node = popup.node;
            // Carregar outra vez no campo fecha o que ele abriu.
            let hit = page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll).filter(|_| y >= BAR);
            let is_own = hit.is_some_and(|hit| self.page.document.is_inside(hit, node));
            if !is_own || !popup.is_hint() {
                self.close_popup();
            }
            if is_own && !matches!(page::field(&self.page.document, node), Some(Field::Text | Field::Moment(_))) {
                return Next::Draw;
            }
        }
        if y < TABS {
            let plus_x = ((self.tabs.len() as i32 * 160).min(self.window.width - 180)).max(4);
            if x >= plus_x + 4 && x <= plus_x + 32 { return self.new_tab(); }
            for index in 0..self.tabs.len() {
                let x0 = index as i32 * 160;
                if x0 >= self.window.width - 180 { break; }
                if (x0 + 4..x0 + 156).contains(&x) {
                    if x >= x0 + 132 && x <= x0 + 156 { return self.close_tab(); }
                    return self.choose_tab(index);
                }
            }
            return Next::Draw;
        }
        if y < BAR {
            match (0..BUTTONS.len()).find(|index| (button_x(*index)..button_x(*index) + 32).contains(&x)) {
                Some(0) => self.travel(true),
                Some(1) => self.travel(false),
                Some(2) => return self.reload(),
                Some(_) => return Next::Go(Place::Home, None),
                None if self.has_sound && x >= self.window.width - 40 => self.mute(),
                None if x >= FIELD_X => self.focus_on(Focus::Address),
                None => {}
            }
            return Next::Draw;
        }
        if x >= self.window.width - SCROLL {
            if let Some((top, height)) = thumb(Board::screen(&self.window), &self.page) {
                self.dragging = Some(if (top..top + height).contains(&y) { y - top } else { height / 2 });
                return self.drag(y);
            }
        }
        let grip = self.node_under(x, y).and_then(|node| self.page.layout.grab(&self.page.document, node, x, y - BAR + self.page.scroll));
        if grip.is_some() {
            self.grip = grip;
            return self.drag_bar(x, y);
        }
        self.selection = None;
        self.active = self.hover;
        if self.press_frame(x, y) {
            return Next::Draw;
        }
        if self.page.script.is_some() {
            return self.press_page(x, y);
        }
        self.focus = Focus::Page;
        match self.pointed_at(x, y) {
            Some((node, true)) => {
                let hit = page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll);
                self.press_field(node, hit.filter(|hit| self.page.document.is_inside(*hit, node)).map(|_| (x, y)))
            }
            Some((node, false)) if self.page.document.nodes[node].name == "summary" => {
                self.unfold(node);
                Next::Draw
            }
            Some((node, false)) => self.follow(node),
            None => {
                self.press_text(x, y);
                Next::Draw
            }
        }
    }

    /// A ligação, o título que se abre ou o campo debaixo do rato, e se é um campo.
    fn pointed_at(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        let document = &self.page.document;
        let mut at = page::at(document, &self.page.layout, x, y - BAR + self.page.scroll);
        while let Some(node) = at {
            let element = &document.nodes[node];
            if page::field(document, node).is_some_and(Field::is_live) {
                return Some((node, true));
            }
            // O texto ao lado de um campo também serve para lhe acertar.
            if element.name == "label" {
                let wanted = element.attribute("for");
                let is_it = |other: &usize| page::field(document, *other).is_some_and(Field::is_live) && (wanted.is_none() || document.nodes[*other].attribute("id") == wanted);
                return document.inside(if wanted.is_some() { 0 } else { node }).into_iter().find(is_it).map(|field| (field, true));
            }
            if element.name == "a" && element.attribute("href").is_some() || element.name == "summary" {
                return Some((node, false));
            }
            at = element.parent;
        }
        None
    }

    /// Abre ou fecha um `<details>`.
    fn unfold(&mut self, title: usize) {
        let document = &mut self.page.document;
        let Some(details) = document.nodes[title].parent.filter(|outer| document.nodes[*outer].name == "details") else { return };
        let attributes = &mut document.nodes[details].attributes;
        let count = attributes.len();
        attributes.retain(|(name, _)| name != "open");
        if attributes.len() == count {
            attributes.push((String::from("open"), String::new()));
        }
        self.arrange_around(self.page.scroll);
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
                Some((node, true)) if matches!(page::field(&self.page.document, node), Some(Field::Text | Field::Secret | Field::Area | Field::Number)) => {
                    self.focus_on(Focus::Field(node));
                    names.extend([abi::PASTE_LABEL, ""]);
                }
                Some((node, false)) if self.page.document.nodes[node].name == "a" => {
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
            names.extend([RELOAD, FIND, NUMBERS, "", COPY_PAGE, COPY_CLEAN, COPY_ADDRESS, "", PRINT]);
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
                let full = link.map(|link| self.page.join(link).map_or(link.to_string(), |place| place.show()));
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
            PRINT => self.print_and_show(),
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

    /// Arrasta a barra de uma caixa que desliza.
    fn drag_bar(&mut self, x: i32, y: i32) -> Next {
        let Some(grip) = self.grip else { return Next::Nothing };
        self.page.layout.drag_bar(&mut self.page.document, grip, x, y - BAR + self.page.scroll);
        self.boxes_moved();
        Next::Draw
    }

    fn drag(&mut self, y: i32) -> Next {
        let (Some(grip), Some((_, height))) = (self.dragging, thumb(Board::screen(&self.window), &self.page)) else { return Next::Nothing };
        let view = self.window.height - BAR;
        let place = i64::from((y - grip - BAR).clamp(0, view - height));
        self.page.scroll = (place * i64::from(self.page.layout.height - view) / i64::from((view - height).max(1))) as i32;
        self.scroll_by(0);
        Next::Draw
    }

    fn key(&mut self, key: Key) -> Next {
        if let Some(outcome) = self.popup.as_mut().and_then(|popup| popup.key(key)) {
            self.take_outcome(outcome);
            return Next::Draw;
        }
        if self.key_frame(key) || self.write_rich(key) {
            return Next::Draw;
        }
        // Estas são do navegador, e as outras são primeiro dos programas da página.
        if !matches!(key, Key::Ctrl('l' | 'r' | 'f' | 'g' | 'c' | 'v' | 'n' | 'd' | 'b' | 'h' | 't' | 'w' | 'j' | '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8')) && !self.offer(key) {
            return Next::Draw;
        }
        match key {
            Key::Ctrl('t') => return self.new_tab(),
            Key::Ctrl('w') => return self.close_tab(),
            Key::Ctrl('1') => return self.choose_tab(0),
            Key::Ctrl('2') => return self.choose_tab(1),
            Key::Ctrl('3') => return self.choose_tab(2),
            Key::Ctrl('4') => return self.choose_tab(3),
            Key::Ctrl('5') => return self.choose_tab(4),
            Key::Ctrl('6') => return self.choose_tab(5),
            Key::Ctrl('7') => return self.choose_tab(6),
            Key::Ctrl('8') => return self.choose_tab(7),
            Key::Ctrl('l') => self.focus_on(Focus::Address),
            Key::Ctrl('j') => return Next::Go(Place::Vibe(String::from("transferencias")), None),
            Key::Ctrl('r') => return self.reload(),
            Key::Ctrl('f') => self.focus_on(Focus::Find),
            Key::Ctrl('g') | Key::Down | Key::Enter if self.focus == Focus::Find => self.next_found(true),
            Key::Ctrl('g') => self.next_found(true),
            Key::Ctrl('n') => self.shows_numbers ^= true,
            Key::Ctrl('p') => self.print_and_show(),
            Key::Ctrl('m') => self.mute(),
            Key::Ctrl('d') => self.toggle_bookmark(),
            Key::Ctrl('b') => return Next::Go(Place::Internal(Internal::Bookmarks), None),
            Key::Ctrl('h') => return Next::Go(Place::Internal(Internal::History), None),
            Key::Up if self.focus == Focus::Find => self.next_found(false),
            Key::Tab => self.next_field(),
            Key::Escape if self.escape() => {}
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
                // Nestes, abre o que há para escolher.
                if matches!(page::field(&self.page.document, node), Some(Field::Choice | Field::Color)) && self.show_choices(node) {
                    return Next::Draw;
                }
                return if self.confirm(node) { Next::Draw } else { self.submit_from(node, None) };
            }
            key if self.focus != Focus::Page => self.write(key),
            Key::Backspace => self.travel(true),
            Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Char(' ') => {
                let (is_down, step) = match key {
                    Key::Up => (true, Step::Dots(-STEP)),
                    Key::Down => (true, Step::Dots(STEP)),
                    Key::Left => (false, Step::Dots(-STEP)),
                    Key::Right => (false, Step::Dots(STEP)),
                    Key::PageUp => (true, Step::Page(-1)),
                    Key::Home => (true, Step::End(-1)),
                    Key::End => (true, Step::End(1)),
                    _ => (true, Step::Page(1)),
                };
                let node = self.keys_at();
                self.user_scroll(node, is_down, step);
            }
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
        if let Focus::Field(node) = self.focus {
            // As setas para cima e para baixo não têm aqui nada para fazer.
            if self.write_entry(node, key) || matches!(key, Key::Up | Key::Down) {
                return;
            }
            let most = self.page.document.nodes[node].attribute("maxlength").and_then(|most| most.trim().parse::<usize>().ok());
            if matches!(key, Key::Char(_)) && most.is_some_and(|most| self.line.text().encode_utf16().count() >= most) {
                return;
            }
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
                if page::field(&self.page.document, node) == Some(Field::Text) {
                    self.offer_ideas(node, false);
                }
            }
        }
    }

    fn run(&mut self, mut preview: Option<Preview>) {
        // Quando se desenhou, para uma página que não para de mudar não gastar o tempo todo.
        let mut drawn = 0;
        // Quantas vezes se pintou à frente do que ainda falta ir buscar.
        let mut draws = 0;
        self.obey();
        while !self.closed {
            if let Some(trip) = self.trip.take() {
                draws = 0;
                self.go(trip);
                continue;
            }
            if preview.as_mut().is_some_and(|preview| preview.changed(&self.page.place)) {
                let fragment = self.page.trail[self.page.step].split_once('#').map_or("", |(_, fragment)| fragment).to_string();
                self.sheets.clear();
                self.faces.clear();
                self.go(Trip { place: self.page.place.clone(), form: None, fragment, is_new: false });
                draws = 0;
            }
            if core::mem::take(&mut self.wants_print) {
                self.print_and_show();
            }
            self.tell();
            self.pump_preload();
            if self.page.wants_sheets && self.are_sheets_here() {
                self.page.wants_sheets = false;
                self.add_sheets();
            }
            self.report();
            self.sound();
            self.save(false);
            if [self.touched()[0], self.touched()[2]] != [self.felt[0], self.felt[2]] {
                self.restyle();
            }
            // Só se desenha quando já não há nada à espera: quem escreve depressa não
            // fica a ver as letras chegarem atrasadas.
            // Só conta o que já chegou: pelo resto não se fica parado.
            let next_face = self.page.styles.book.next().filter(|key| !self.hold_face(key));
            let has_picture = self.ready_picture().is_some();
            let has_backdrop = self.ready_backdrop().is_some();
            let is_loading = next_face.is_some() || has_picture || has_backdrop;
            let event = scripts::missed_event().inspect(|event| self.window.notice(*event));
            let repeat = self.repeat_entry();
            let blink = self.blink();
            let Some((kind, a, b)) = event.or_else(|| self.window.wait(if self.is_old || self.wet.is_some() || is_loading || !self.is_felt { 0 } else { self.spare_time().min(self.nap()).min(self.rest()).min(self.stillness()).min(self.quiet_time()).min(self.page.next_reel()).min(repeat).min(blink).min(self.preload.nap()).min(preview.as_ref().map_or(u64::MAX, |preview| preview.delay(&self.page.place))) })) else {
                if !self.is_felt {
                    self.feel();
                }
                // Só um bocado custa pouco, e é nos jogos que faz falta depressa.
                let is_time = system::time() >= drawn + if self.is_old { FRAME } else { FRAME / 2 };
                if !self.is_old && system::time() >= self.next_move {
                    self.animate();
                }
                let seen = (self.page.scroll, self.page.scroll + self.window.height - BAR);
                if let Some(area) = self.page.roll(seen, self.size as f32 / 16.0) {
                    self.wet = Some(self.wet.map_or(area, |wet| wet.join(area)));
                }
                // De duas em duas pinturas vem uma coisa das que faltam: numa página que nunca para
                // quieta há sempre que pintar, e elas não chegavam.
                let is_turn = is_loading && draws >= 2;
                if !is_turn && !((self.is_old || self.wet.is_some()) && is_time) && self.work() {
                    continue;
                }
                let wet = if is_turn { None } else { self.wet.take() };
                if !is_turn && (self.is_old || wet.is_some()) {
                    if self.is_old || !wet.is_some_and(|area| self.draw_part(area)) {
                        self.is_old = false;
                        self.draw();
                    }
                    drawn = system::time();
                    draws = if is_loading { draws + 1 } else { 0 };
                } else if let Some(key) = next_face {
                    draws = 0;
                    self.load_face(key);
                } else if has_backdrop && !has_picture {
                    draws = 0;
                    self.load_backdrop();
                    self.is_old = true;
                } else if is_loading {
                    draws = 0;
                    self.load_picture();
                    self.is_old = true;
                }
                continue;
            };
            let next = match kind {
                abi::EVENT_CLOSE => return,
                abi::EVENT_KEY => {
                    self.has_shift = b != 0;
                    key_of(a as u32).map_or(Next::Nothing, |key| self.key(key))
                }
                abi::EVENT_LIFT => {
                    key_of(a as u32).into_iter().for_each(|key| self.lift(key));
                    Next::Nothing
                }
                abi::EVENT_PRESS => self.click(a, b),
                abi::EVENT_DRAG if self.grip.is_some() => self.drag_bar(a, b),
                abi::EVENT_DRAG if self.pressed.is_some() => {
                    (self.pointer, self.is_felt) = (Some((a, b)), false);
                    self.drag_entry(a, b);
                    if self.selecting { self.select_to(a, b) } else { Next::Nothing }
                }
                abi::EVENT_DRAG if self.drag_entry(a, b) => Next::Draw,
                abi::EVENT_DRAG if self.selecting => self.select_to(a, b),
                abi::EVENT_DRAG => self.drag(b),
                abi::EVENT_POINT => {
                    (self.pointer, self.is_felt) = (Some((a, b)).filter(|(x, y)| (*x, *y) != (-1, -1)), false);
                    match self.popup.as_mut().filter(|popup| popup.has(a, b)) {
                        Some(popup) => {
                            popup.point(b);
                            Next::Draw
                        }
                        None => Next::Nothing,
                    }
                }
                abi::EVENT_MENU => {
                    self.status.clear();
                    self.open_menu(a, b);
                    Next::Draw
                }
                abi::EVENT_CHOSEN => self.chosen(a as usize),
                abi::EVENT_RELEASE => {
                    (self.dragging, self.grip, self.selecting, self.active) = (None, None, false, None);
                    self.drop_entry();
                    if self.release_frame(a, b) { Next::Draw } else { self.release_page(a, b) }
                }
                abi::EVENT_WHEEL if self.wheel_entry(a) => Next::Draw,
                abi::EVENT_WHEEL if self.wheel_frame(-a * STEP) => Next::Draw,
                abi::EVENT_WHEEL => {
                    let node = self.pointer.and_then(|(x, y)| self.node_under(x, y));
                    self.user_scroll(node, true, Step::Dots(-a * STEP));
                    Next::Draw
                }
                abi::EVENT_RESIZED => {
                    self.close_popup();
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
fn pictures_of(page: &Page, view: &css::View) -> VecDeque<(Place, Vec<usize>)> {
    let mut found: VecDeque<(Place, Vec<usize>)> = VecDeque::new();
    let document = &page.document;
    let all = document.inside(0).into_iter().map(|index| (index, &document.nodes[index]));
    for (index, node) in all.filter(|(_, node)| node.name == "img") {
        // Muitos sites só põem a imagem verdadeira quando se chega perto dela. Outros têm
        // várias versões, e uma delas pode ser a única que se sabe ler.
        let real = node.attribute("src").filter(|link| !link.starts_with("data:"));
        let real = real.or(node.attribute("data-src")).or(node.attribute("data-original")).filter(|link| sheets::is_readable(link));
        let set = |node: usize| {
            let node = &document.nodes[node];
            node.attribute("srcset").or(node.attribute("data-srcset")).and_then(|set| sheets::offered(set, page.layout.width))
        };
        let Some(link) = sheets::sources(document, index, view).find_map(set).or(real).or_else(|| set(index)).or(node.attribute("src").filter(|link| sheets::is_readable(link))) else { continue };
        let Some(from) = page.join(link) else { continue };
        match found.iter().position(|(other, _)| *other == from) {
            Some(known) => found[known].1.push(index),
            None if found.len() < MAX_PICTURES => found.push_back((from, Vec::from([index]))),
            None => {}
        }
    }
    found
}

fn read_library(path: &str) -> Vec<(String, String)> {
    system::read_file(path)
        .ok()
        .and_then(|data| String::from_utf8(data).ok())
        .map_or_else(Vec::new, |text| library::parse(&text))
}

fn write_library(path: &str, entries: &[(String, String)]) -> Result<(), i64> {
    let _ = system::make_folder(library::FOLDER);
    system::write_file(path, library::format_entries(entries).as_bytes())
}

fn title_of(page: &Page) -> String {
    if page.title.is_empty() { TITLE.to_string() } else { format!("{} - {TITLE}", page.title) }
}

/// O HTML a mostrar para o que veio do servidor ou do disco.
fn is_picture(data: &[u8]) -> bool {
    [&b"\x89PNG\r\n"[..], b"\xff\xd8\xff", b"GIF8", b"<svg"].iter().any(|start| data.starts_with(start)) || data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") || data.starts_with(b"<?xml") && svg::Drawing::read(data).is_some()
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
            Ok(()) if path.to_lowercase().ends_with(".pdf") => format!("<title>{0}</title><br><h2>{0}</h2><p>É um PDF, e ficou guardado no disco em {1}.<p><a href='{1}'>Abrir no Leitor</a>", escape(name), path),
            Ok(()) => message("Guardado", &format!("Isto não é uma página. Ficou no disco em {path}, com {} KiB.", response.body.len().div_ceil(1024))),
            Err(_) => message("Não deu", "O ficheiro não cabe no disco."),
        };
    }
    message("Não deu", "Já há ficheiros a mais com este nome.")
}

#[no_mangle]
fn main() {
    let Ok(window) = Window::open(TITLE, 960, 620) else {
        println!("O navegador precisa do ambiente de trabalho.");
        return;
    };
    // A arrumação das páginas anda por dentro das caixas até onde a pilha deixar.
    layout::FLOOR.store(system::stack_limit() + (32 << 10), core::sync::atomic::Ordering::Relaxed);
    window.point(abi::POINTER_ARROW);
    let mut browser = Browser::new(window);
    let argument = system::arguments();
    let preview = argument.strip_prefix("--preview\n").filter(|path| path.starts_with('/')).map(Preview::new);
    let place = preview.as_ref().map(|preview| preview.entry.clone()).or_else(|| understand(&argument));
    if let Some(place) = place.filter(|place| *place != Place::Home) {
        browser.open(place, None, "");
    }
    browser.run(preview);
    browser.save(true);
}
