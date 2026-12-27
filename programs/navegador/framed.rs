//! Os `<iframe>`: cada um é uma página inteira, com o seu documento, estilos e programas, na
//! sua máquina. Para tratar de uma, põe-se no lugar da de fora, com a janela do tamanho da
//! caixa: assim serve-lhe tudo o que serve às outras. Entre elas só passam recados, e é o
//! navegador que diz de onde vem cada um.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::dom::{node, text, world, Wish};
use super::http::Url;
use super::js::library::Methods;
use super::js::value::*;

/// O que se escreveu de fora numa página em branco, ou o endereço para onde a mandaram.
#[derive(Debug, PartialEq)]
pub enum Content {
    Written(String),
    Address(String),
}

/// A origem de um endereço: o esquema, o nome e a porta, se não for a do costume.
pub fn origin_of(url: &Url) -> String {
    let whole = url.show();
    whole[..whole.len().saturating_sub(url.path.len())].to_string()
}

/// Uma origem dita numa lista de `frame-ancestors`: `*`, um esquema, ou um nome, que pode começar
/// por `*.`.
fn matches(source: &str, origin: &str, own: &str) -> bool {
    let source = source.to_ascii_lowercase();
    let (scheme, host) = origin.split_once("://").unwrap_or(("", origin));
    match &source[..] {
        "*" => !scheme.is_empty(),
        "'self'" => origin == own,
        "'none'" => false,
        _ if source.ends_with(':') => source.strip_suffix(':') == Some(scheme),
        _ => {
            let (wanted, source) = source.split_once("://").unwrap_or(("", &source));
            let source = source.split('/').next().unwrap_or("");
            let is_scheme = wanted.is_empty() || wanted == scheme || wanted == "http" && scheme == "https";
            let (name, port) = host.split_once(':').unwrap_or((host, ""));
            let (wanted_name, wanted_port) = source.split_once(':').unwrap_or((source, ""));
            let is_name = match wanted_name.strip_prefix("*.") {
                Some(end) => name.strip_suffix(end).is_some_and(|start| start.ends_with('.')),
                None => name == wanted_name,
            };
            is_scheme && is_name && (wanted_port == "*" || wanted_port == port)
        }
    }
}

/// O site deixa que o ponham dentro destas páginas? `ancestors` são as origens de todas as que o
/// teriam dentro, `headers` os cabeçalhos da resposta dele e `own` a origem dele.
pub fn may_frame(headers: &[(String, String)], own: &str, ancestors: &[String]) -> bool {
    let all = |wanted: &'static str| headers.iter().filter(move |(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| &value[..]);
    let mut is_told = false;
    // Várias políticas juntam-se: todas têm de deixar.
    for policy in all("content-security-policy").flat_map(|value| value.split(',')) {
        for directive in policy.split(';') {
            let mut words = directive.split_ascii_whitespace();
            if words.next().is_some_and(|name| name.eq_ignore_ascii_case("frame-ancestors")) {
                let sources: Vec<&str> = words.collect();
                if !ancestors.iter().all(|origin| sources.iter().any(|source| matches(source, origin, own))) {
                    return false;
                }
                is_told = true;
                break;
            }
        }
    }
    // Quem diz `frame-ancestors` manda mais do que o cabeçalho antigo.
    is_told
        || all("x-frame-options").flat_map(|value| value.split(',')).all(|value| match &value.trim().to_ascii_lowercase()[..] {
            "deny" => false,
            "sameorigin" => ancestors.iter().all(|origin| origin == own),
            _ => true,
        })
}

pub const BRIDGE: Methods<'static> = &[
    ("nodeId", 1, |machine, call| Ok((node(machine, call, 0)? as f64).into())),
    // Só logo a seguir a um clique é que se abre outra janela.
    ("popup", 1, |machine, call| {
        let address = text(machine, call, 0)?;
        let page = world(machine);
        if page.is_gesture {
            page.wishes.push(Wish::Popup(address));
        }
        Ok(page.is_gesture.into())
    }),
    ("frameWrite", 2, |machine, call| {
        let (node, html) = (node(machine, call, 0)?, text(machine, call, 1)?);
        world(machine).wishes.push(Wish::Frame { node, content: Content::Written(html) });
        Ok(Value::Undefined)
    }),
    ("visit", 2, |machine, call| {
        let number = machine.argument(call, 0);
        let (node, address) = (machine.to_number(&number)? as usize, text(machine, call, 1)?);
        world(machine).wishes.push(Wish::Frame { node, content: Content::Address(address) });
        Ok(Value::Undefined)
    }),
];

#[cfg(not(test))]
pub use browser::Inner;

#[cfg(not(test))]
mod browser {
    use alloc::boxed::Box;
    use core::mem::{replace, swap, take};

    use super::super::js::value::Value as Thing;
    use super::super::painter::{plain, Painter};
    use super::super::page::{self, Area};
    use super::super::scripts::{self, Task, Trip};
    use super::super::workers::Letter;
    use super::super::*;
    use super::*;

    /// Cada página de dentro leva a sua memória: mais fundo ou mais do que isto não se abre.
    const DEEPEST: u32 = 4;
    const MOST: usize = 12;

    /// O que o navegador sabe do que a pessoa faz numa página, que cada uma tem o seu.
    struct Held {
        focus: Focus,
        line: Line<'static>,
        hover: Option<usize>,
        active: Option<usize>,
        felt: Touch,
        is_felt: bool,
        pressed: Option<usize>,
        pointer: Option<(i32, i32)>,
        selection: Option<Selection>,
        selecting: bool,
        entry: Entry,
        popup: Option<Popup>,
        hint: Option<String>,
    }

    impl Held {
        fn new() -> Self {
            Held { focus: Focus::Page, line: Line::with_text(""), hover: None, active: None, felt: Touch::default(), is_felt: false, pressed: None, pointer: None, selection: None, selecting: false, entry: Entry::default(), popup: None, hint: None }
        }

        fn swap(&mut self, browser: &mut Browser) {
            swap(&mut self.focus, &mut browser.focus);
            swap(&mut self.line, &mut browser.line);
            swap(&mut self.hover, &mut browser.hover);
            swap(&mut self.active, &mut browser.active);
            swap(&mut self.felt, &mut browser.felt);
            swap(&mut self.is_felt, &mut browser.is_felt);
            swap(&mut self.pressed, &mut browser.pressed);
            swap(&mut self.pointer, &mut browser.pointer);
            swap(&mut self.selection, &mut browser.selection);
            swap(&mut self.selecting, &mut browser.selecting);
            swap(&mut self.entry, &mut browser.entry);
            swap(&mut self.popup, &mut browser.popup);
            swap(&mut self.hint, &mut browser.hint);
        }
    }

    /// Um `<iframe>` e a página que lá está.
    pub struct Inner {
        node: usize,
        /// O que a etiqueta pede: se mudar, a página é outra.
        key: String,
        /// O que se escreveu de fora, ou para onde o mandaram.
        given: Option<Content>,
        /// Nada, enquanto não se foi buscar.
        page: Option<Box<Page>>,
        /// O tamanho da caixa.
        size: (i32, i32),
        held: Held,
        going: Option<Trip>,
        /// Os recados que chegaram antes da página.
        inbox: Vec<Letter>,
        /// Se quem está de fora já soube que chegou, e o que pode ver dela.
        is_told: bool,
        source: Option<String>,
    }

    impl Page {
        pub fn frames_busy(&self) -> bool {
            self.frames.iter().any(|inner| match &inner.page {
                None => true,
                Some(page) => {
                    !inner.is_told
                        || inner.going.is_some()
                        || !page.waiting.is_empty()
                        || page.frames_busy()
                        || page.script.as_ref().is_some_and(|script| !script.tasks.is_empty() || script.hub.is_busy() || script.crew.is_busy())
                }
            })
        }

        pub fn frames_due(&self) -> Option<u64> {
            let due = |page: &Page| [page.script.as_ref().and_then(|script| script.due), page.script.as_ref().and_then(|script| script.crew.due()), page.frames_due()].into_iter().flatten().min();
            self.frames.iter().filter_map(|inner| due(inner.page.as_ref()?)).min()
        }

        /// Onde está na folha a caixa de um `<iframe>`.
        fn frame_area(&self, node: usize) -> Option<Area> {
            let item = self.layout.items.iter().find(|item| item.kind == Kind::Picture(node))?;
            Some(Area { x: item.x, y: item.y, w: item.w, h: item.h })
        }

        fn frame_at(&self, node: usize) -> Option<usize> {
            self.frames.iter().position(|inner| inner.node == node)
        }
    }

    /// A origem de uma página, como os recados a dizem.
    fn told_origin(page: &Page) -> String {
        match &page.place {
            Place::Web(url) if !page.is_opaque => origin_of(url),
            _ => String::from("null"),
        }
    }

    /// Este recado é para esta página?
    fn is_for(letter: &Letter, page: &Page) -> bool {
        match &letter.target[..] {
            "" | "*" => true,
            "/" => letter.origin == told_origin(page) && letter.origin != "null",
            target => Url::parse(target).is_some_and(|url| origin_of(&url) == told_origin(page)),
        }
    }

    /// Entrega um recado aos programas de uma página, se for para ela.
    fn hand(page: &mut Page, from: f64, letter: Letter) {
        if !is_for(&letter, page) {
            return;
        }
        if let Some(script) = &mut page.script {
            script.tasks.push_back(Task::Letter { from, letter });
        }
    }

    impl Browser {
        /// Faz algo na página de um `<iframe>`, com ela no lugar da de fora.
        fn inside<T>(&mut self, at: usize, work: impl FnOnce(&mut Browser) -> T) -> Option<T> {
            if self.depth >= DEEPEST || self.page.frames.get(at)?.page.is_none() {
                return None;
            }
            let mut inner = self.page.frames.remove(at);
            let mut page = inner.page.take()?;
            self.ancestors.push(told_origin(&self.page));
            swap(&mut self.page, &mut *page);
            inner.held.swap(self);
            let window = (self.window.width, self.window.height);
            (self.window.width, self.window.height) = (inner.size.0 + SCROLL, inner.size.1 + BAR);
            let (trip, wet, was_old) = (self.trip.take(), self.wet.take(), self.is_old);
            self.depth += 1;
            let answer = work(self);
            self.depth -= 1;
            // O que se pintou lá dentro volta a pintar-se com tudo.
            self.is_old |= was_old || self.wet.is_some();
            self.wet = wet;
            if let Some(trip) = replace(&mut self.trip, trip) {
                inner.going = Some(trip);
            }
            (self.window.width, self.window.height) = window;
            inner.held.swap(self);
            swap(&mut self.page, &mut *page);
            self.ancestors.pop();
            let letters = take(&mut page.outbox);
            let from = -(inner.node as f64 + 2.0);
            letters.into_iter().for_each(|letter| hand(&mut self.page, from, letter));
            inner.page = Some(page);
            self.page.frames.insert(at.min(self.page.frames.len()), inner);
            Some(answer)
        }

        /// Um recado de `window.postMessage`: -1 é para quem nos tem, o resto para um `<iframe>`.
        pub fn send_window(&mut self, to: f64, mut letter: Letter) {
            letter.origin = told_origin(&self.page);
            if to == -1.0 {
                if self.depth > 0 {
                    self.page.outbox.push(letter);
                }
                return;
            }
            let node = (-to - 2.0) as usize;
            self.tend_frames();
            let Some(at) = self.page.frame_at(node) else { return };
            let inner = &mut self.page.frames[at];
            match &mut inner.page {
                Some(page) => hand(page, -1.0, letter),
                None => inner.inbox.push(letter),
            }
        }

        pub fn popup_window(&mut self, address: &str) {
            if system::open(address).is_err() {
                self.status = String::from("Não consegui abrir outra janela.");
            }
        }

        /// Um programa de fora escreveu numa página em branco, ou mandou uma para outro sítio.
        pub fn fill_frame(&mut self, node: usize, content: Content) {
            self.tend_frames();
            let Some(at) = self.page.frame_at(node) else { return };
            let inner = &mut self.page.frames[at];
            // O que se escreve não conta como chegar outra vez.
            inner.is_told &= matches!(content, Content::Written(_));
            (inner.given, inner.page) = (Some(content), None);
        }

        /// Há um por cada `<iframe>` que está na página, e nenhum a mais.
        fn tend_frames(&mut self) {
            if !take(&mut self.page.wants_frames) {
                return;
            }
            let document = &self.page.document;
            let found: Vec<(usize, String)> = document
                .inside(0)
                .into_iter()
                .filter(|node| document.nodes[*node].name == "iframe")
                .take(MOST)
                .map(|node| {
                    let element = &document.nodes[node];
                    let part = |name: &str| element.attribute(name).unwrap_or("\u{1}");
                    (node, alloc::format!("{}\n{}\n{}", part("sandbox"), part("src"), part("srcdoc")))
                })
                .collect();
            let frames = &mut self.page.frames;
            frames.retain(|inner| found.iter().any(|(node, _)| *node == inner.node));
            for (node, key) in found {
                match frames.iter_mut().find(|inner| inner.node == node) {
                    Some(inner) if inner.key == key => {}
                    Some(inner) => (inner.key, inner.given, inner.page, inner.is_told) = (key, None, None, false),
                    None => frames.push(Inner { node, key, given: None, page: None, size: (300, 150), held: Held::new(), going: None, inbox: Vec::new(), is_told: false, source: None }),
                }
            }
        }

        /// Vai buscar o que vai num `<iframe>` e faz a página dele.
        fn load_frame(&mut self, at: usize, trip: Option<Trip>) {
            let inner = &self.page.frames[at];
            let node = inner.node;
            let element = &self.page.document.nodes[node];
            let sandbox = element.attribute("sandbox").map(str::to_ascii_lowercase);
            let allows = |wanted: &str| sandbox.as_ref().is_none_or(|all| all.split_ascii_whitespace().any(|one| one == wanted));
            let (can_run, mut is_opaque) = (allows("allow-scripts"), !allows("allow-same-origin") || self.page.is_opaque);
            let size = self.page.frame_area(node).map_or((300, 150), |area| (area.w.max(1), area.h.max(1)));
            let srcdoc = element.attribute("srcdoc").map(str::to_string);
            let link = element.attribute("src").map(str::trim).filter(|link| !link.is_empty() && !link.starts_with("about:") && !link.starts_with("javascript:")).map(str::to_string);
            // Uma página em branco é do site de quem a tem.
            let parent = self.page.place.clone();
            let form = trip.as_ref().and_then(|trip| trip.form.clone());
            let wanted = match (trip, &inner.given) {
                (Some(trip), _) => Ok(Some(trip.place)),
                (None, Some(Content::Written(html))) => Err(html.clone()),
                (None, Some(Content::Address(address))) => Ok(scripts::place_of(address)),
                (None, None) => match (srcdoc, link) {
                    (Some(html), _) => Err(html),
                    (None, Some(link)) => match self.page.lent.get(&link).and_then(|data| page::unpack(data)) {
                        Some(data) => Err(String::from_utf8_lossy(&data).into_owned()),
                        None => Ok(self.page.join(&link)),
                    },
                    (None, None) => Err(String::new()),
                },
            };
            let (place, source) = match wanted {
                Err(html) => (parent.clone(), html),
                Ok(Some(Place::Data(link))) => {
                    is_opaque = true;
                    let data = page::unpack(&link).unwrap_or_default();
                    (Place::Data(link), String::from_utf8_lossy(&data).into_owned())
                }
                Ok(Some(Place::File(path))) if matches!(parent, Place::File(_)) => {
                    let data = system::read_file(&path).unwrap_or_default();
                    (Place::File(path), String::from_utf8_lossy(&data).into_owned())
                }
                // Uma página que se põe a si mesma cá dentro não acabava.
                Ok(Some(Place::Web(url))) if Place::Web(url.clone()) != parent => self.fetch_frame(url, form),
                _ => (parent.clone(), String::new()),
            };
            let can_see = !is_opaque && scripts::origin(&place) == scripts::origin(&parent);
            let mut fresh = Page::new(Place::Home, Document::parse(""));
            fresh.is_opaque = is_opaque;
            let inner = &mut self.page.frames[at];
            (inner.size, inner.held, inner.source) = (size, Held::new(), can_see.then(|| source.clone()));
            let letters = take(&mut inner.inbox);
            inner.page = Some(Box::new(fresh));
            self.inside(at, |browser| {
                let mut page = browser.build(place, &source);
                page.is_opaque = is_opaque;
                browser.page = page;
                browser.seek_pictures();
                if can_run {
                    browser.start_scripts();
                    browser.script(|machine, bridge| super::super::dom::ask(machine, bridge, "asFrame", &[is_opaque.into()]));
                    let document = &browser.page.document;
                    browser.tell_sheets((0..document.nodes.len()).filter(|node| document.nodes[*node].name == "link").collect());
                }
                letters.into_iter().for_each(|letter| hand(&mut browser.page, -1.0, letter));
            });
            self.is_old = true;
        }

        /// A página de outro sítio, se ele deixar que a ponham aqui.
        fn fetch_frame(&mut self, url: Url, form: Option<String>) -> (Place, String) {
            let nothing = (Place::Web(url.clone()), String::new());
            let is_secure = matches!(&self.page.place, Place::Web(page) if page.secure);
            if is_secure && !url.secure {
                println!("Mixed Content: blocked insecure frame '{}'", url.show());
                return nothing;
            }
            let Ok((url, response)) = self.ask(url.clone(), form.as_deref(), Errand::Program) else { return nothing };
            let mut ancestors = self.ancestors.clone();
            ancestors.push(told_origin(&self.page));
            if !may_frame(&response.headers, &origin_of(&url), &ancestors) {
                println!("Refused to display '{}' in a frame.", url.show());
                return (Place::Web(url), String::new());
            }
            let kind = response.header("content-type").unwrap_or("text/html").to_ascii_lowercase();
            let source = source_of(&url.path, &kind, &response);
            (Place::Web(url), source)
        }

        /// Um bocadinho do que há para fazer nas páginas de dentro.
        pub fn work_frames(&mut self) -> bool {
            self.tend_frames();
            for at in 0..self.page.frames.len() {
                if self.page.frames[at].page.is_none() || self.page.frames[at].going.is_some() {
                    let trip = self.page.frames[at].going.take();
                    if trip.is_some() {
                        self.page.frames[at].is_told = false;
                    }
                    self.load_frame(at, trip);
                    return true;
                }
                let inner = &self.page.frames[at];
                // A caixa pode ter mudado de tamanho.
                let size = self.page.frame_area(inner.node).map(|area| (area.w.max(1), area.h.max(1)));
                let is_resized = size.is_some_and(|size| size != inner.size);
                if let (true, Some(size)) = (is_resized, size) {
                    self.page.frames[at].size = size;
                }
                let did = self.inside(at, |browser| {
                    if is_resized {
                        browser.arrange();
                    }
                    if take(&mut browser.page.wants_sheets) {
                        browser.add_sheets();
                    }
                    browser.tell();
                    if browser.work() {
                        return true;
                    }
                    if !browser.page.waiting.is_empty() {
                        browser.load_picture();
                        browser.is_old = true;
                        return true;
                    }
                    is_resized
                });
                if did == Some(true) || self.announce(at) {
                    // Para os outros terem a sua vez.
                    let done = self.page.frames.remove(at);
                    self.page.frames.push(done);
                    return true;
                }
            }
            false
        }

        /// Quem está de fora fica a saber que a página de dentro já chegou.
        fn announce(&mut self, at: usize) -> bool {
            let inner = &self.page.frames[at];
            let Some(page) = &inner.page else { return false };
            let is_ready = page.script.as_ref().is_none_or(|script| script.is_complete && script.tasks.is_empty());
            if inner.is_told || !is_ready {
                return false;
            }
            let (node, source) = (inner.node, inner.source.clone());
            let href = source.is_some().then(|| page.place.show());
            self.page.frames[at].is_told = true;
            self.script(|machine, bridge| {
                let node = super::super::dom::wrap(machine, node);
                let (href, source) = (href.map_or(Thing::Null, |href| href[..].into()), source.map_or(Thing::Null, |source| source[..].into()));
                super::super::dom::ask(machine, bridge, "loaded", &[node, href, source])
            });
            true
        }

        // O que a pessoa faz.

        /// Onde fica, dentro de um `<iframe>`, este ponto da janela.
        fn point_inside(&self, node: usize, x: i32, y: i32) -> Option<(i32, i32)> {
            let area = self.page.frame_area(node)?;
            Some((x - area.x, y - (area.y - self.page.scroll + BAR) + BAR))
        }

        /// Um clique numa página de dentro. Falso se não foi em nenhuma.
        pub fn press_frame(&mut self, x: i32, y: i32) -> bool {
            let at = self.hover.and_then(|node| self.page.frame_at(node));
            self.page.active_frame = at.map(|at| self.page.frames[at].node);
            let (Some(at), Some(node)) = (at, self.page.active_frame) else { return false };
            let Some((x, y)) = self.point_inside(node, x, y) else { return false };
            self.focus = Focus::Page;
            self.page.pressed_frame = Some(node);
            let pressed_at = self.pressed_at;
            let next = self.inside(at, |browser| {
                browser.pressed_at = pressed_at;
                browser.click(x, y)
            });
            // Uma ligação ou um formulário lá de dentro é lá dentro que abre.
            if let (Some(Next::Go(place, form)), Some(at)) = (next, self.page.frame_at(node)) {
                self.page.frames[at].going = Some(Trip { place, form, fragment: String::new(), is_new: true });
            }
            true
        }

        pub fn release_frame(&mut self, x: i32, y: i32) -> bool {
            let Some(node) = self.page.pressed_frame.take() else { return false };
            let (Some(at), Some((x, y))) = (self.page.frame_at(node), self.point_inside(node, x, y)) else { return false };
            let next = self.inside(at, |browser| {
                (browser.dragging, browser.selecting, browser.active) = (None, false, None);
                browser.drop_entry();
                if browser.release_frame(x, y) { Next::Draw } else { browser.release_page(x, y) }
            });
            if let (Some(Next::Go(place, form)), Some(at)) = (next, self.page.frame_at(node)) {
                self.page.frames[at].going = Some(Trip { place, form, fragment: String::new(), is_new: true });
            }
            true
        }

        /// As teclas vão para a página de dentro onde se carregou. Falso se não houver.
        pub fn key_frame(&mut self, key: Key) -> bool {
            if self.focus != Focus::Page || matches!(key, Key::Ctrl('l' | 'r' | 'f' | 'g' | 'n' | 'p' | 'm' | 'd' | 'b' | 'h')) {
                return false;
            }
            let Some(at) = self.page.active_frame.and_then(|node| self.page.frame_at(node)) else { return false };
            let (node, has_shift) = (self.page.frames[at].node, self.has_shift);
            let next = self.inside(at, |browser| {
                browser.has_shift = has_shift;
                let next = browser.key(key);
                // Aqui não há largar de tecla a chegar: larga-se logo.
                browser.lift(key);
                next
            });
            if let (Some(Next::Go(place, form)), Some(at)) = (next, self.page.frame_at(node)) {
                self.page.frames[at].going = Some(Trip { place, form, fragment: String::new(), is_new: true });
            }
            true
        }

        /// O rato anda por cima de uma página de dentro, ou deixou de andar.
        pub fn feel_frame(&mut self) {
            let now = self.hover.filter(|node| self.page.frame_at(*node).is_some());
            let old = replace(&mut self.page.hovered_frame, now);
            let pointer = self.pointer;
            for node in [old.filter(|old| Some(*old) != now), now].into_iter().flatten() {
                let Some(at) = self.page.frame_at(node) else { continue };
                let spot = pointer.filter(|_| Some(node) == now).and_then(|(x, y)| self.point_inside(node, x, y));
                self.inside(at, |browser| {
                    browser.pointer = spot;
                    browser.feel();
                });
            }
        }

        /// A roda anda primeiro com a página de dentro, se ela ainda tiver para onde ir.
        pub fn wheel_frame(&mut self, amount: i32) -> bool {
            let Some(at) = self.page.hovered_frame.and_then(|node| self.page.frame_at(node)) else { return false };
            self.inside(at, |browser| {
                if browser.wheel_frame(amount) {
                    return true;
                }
                let old = browser.page.scroll;
                browser.scroll_by(amount);
                browser.tell();
                browser.page.scroll != old
            }) == Some(true)
        }
    }

    impl Painter<'_> {
        /// Pinta a página que está neste `<iframe>`, cortada pela caixa dele. Falso se o nó não
        /// for um.
        pub fn inner(&self, node: usize, (x, y, w, h): (i32, i32, i32, i32), clip: Area) -> bool {
            let Some(inner) = self.page.frames.iter().find(|inner| inner.node == node) else { return false };
            let Some(page) = &inner.page else { return true };
            let shown = Area { x, y, w, h }.meet(clip);
            if shown.w <= 0 || shown.h <= 0 {
                return true;
            }
            // A página de dentro pensa que começa onde a janela começa a folha.
            let shift = (x, y - BAR);
            let view = Area { x: shown.x - shift.0, y: shown.y - shift.1, w: shown.w, h: shown.h };
            let search = Search::default();
            let held = &inner.held;
            let painter = Painter {
                window: self.window.within(shift, shown),
                page,
                focus: held.focus,
                line: &held.line,
                search: &search,
                selection: held.selection.map(Selection::sorted),
                shows_numbers: false,
                glow: None,
                hover: held.hover,
                active: held.active,
                entry: &held.entry,
            };
            painter.window.clip(view.x, view.y, view.w, view.h);
            painter.window.fill(view.x, view.y, view.w, view.h, plain(page.layout.paper));
            painter.run(&page.layout.order, 0, view, false);
            painter.window.clip(view.x, view.y, view.w, view.h);
            painter.marks();
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_choose_who_may_frame_them() {
        let may = |name: &str, value: &str, ancestors: &[&str]| {
            let ancestors: Vec<String> = ancestors.iter().map(|one| one.to_string()).collect();
            may_frame(&[(name.to_string(), value.to_string())], "https://a.test", &ancestors)
        };
        let (own, other) = ("https://a.test", "https://b.test");
        assert!(may("content-type", "text/html", &[other]));
        assert!(!may("X-Frame-Options", "DENY", &[own]));
        assert!(may("x-frame-options", "SAMEORIGIN", &[own]));
        assert!(!may("x-frame-options", "SAMEORIGIN", &[other, own]));
        let policy = "Content-Security-Policy";
        assert!(!may(policy, "default-src 'self'; frame-ancestors 'none'", &[own]));
        assert!(may(policy, "frame-ancestors 'self' https://*.c.test", &[own, "https://x.c.test"]));
        assert!(!may(policy, "frame-ancestors https://*.c.test", &["https://c.test"]));
        assert!(!may(policy, "frame-ancestors https://b.test", &["http://b.test"]));
        assert!(may(policy, "frame-ancestors b.test:*", &["https://b.test:8443"]));
    }
}
