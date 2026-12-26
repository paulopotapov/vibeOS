//! O ficheiro PDF: onde está cada peça, e as páginas por ordem. Se a lista do fim estiver
//! estragada procuram-se as peças uma a uma, que é o que os outros leitores também fazem.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::filters;
use super::lock::{Lock, Trouble};
use super::things::{is_space, readable, Flow, Map, Piece, Scanner, Thing};

const MAX_PAGES: usize = 20_000;
/// Quantas ligações seguidas se seguem até uma peça.
const MAX_LINKS: usize = 20;
/// Quantas partes do índice de um livro se mostram.
const MAX_CHAPTERS: usize = 2_000;

#[derive(Clone, Copy, Debug)]
enum Spot {
    At(usize),
    /// Dentro de outra peça, comprimida com mais, e que lugar tem lá.
    Inside(u32, usize),
    Free,
}

/// As peças que vêm juntas dentro de outra, e onde começa cada uma.
struct Pack {
    data: Vec<u8>,
    starts: Vec<(u32, usize)>,
}

pub struct Page {
    pub id: u32,
    pub map: Rc<Map>,
    pub stock: Rc<Map>,
    /// A parte que se vê, em pontos de 1/72 de polegada: esquerda, baixo, direita, cima.
    pub area: [f32; 4],
    /// Quartos de volta, no sentido dos ponteiros do relógio.
    pub turns: u8,
}

/// Uma linha do índice do livro: em que nível está, e para onde leva.
pub struct Chapter {
    pub level: usize,
    pub title: String,
    pub goal: Option<Goal>,
}

/// Uma página, a contar do zero, e a altura nela, se a disserem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub page: usize,
    pub top: Option<f32>,
}

/// Uma parte da página em que se pode carregar, e para onde leva.
pub struct Link {
    /// Dois cantos opostos, nas medidas da página.
    pub area: [f32; 4],
    pub aim: Aim,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    Inside(Goal),
    Address(String),
}

pub enum Failure {
    /// Não é um PDF, ou está tão estragado que não se encontra uma página.
    Broken,
    Password,
    Lock,
}

pub struct Book {
    data: Rc<[u8]>,
    spots: RefCell<BTreeMap<u32, Spot>>,
    known: RefCell<BTreeMap<u32, Thing>>,
    /// As que se estão a ler agora, para não andar à roda.
    busy: RefCell<BTreeSet<u32>>,
    packs: RefCell<BTreeMap<u32, Rc<Pack>>>,
    trailer: RefCell<Map>,
    lock: Option<Lock>,
    is_rebuilt: Cell<bool>,
    pub pages: Vec<Page>,
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let first = *what.first()?;
    let mut at = from;
    while at + what.len() <= data.len() {
        at += data[at..].iter().position(|byte| *byte == first)?;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
    None
}

fn find_last(data: &[u8], what: &[u8]) -> Option<usize> {
    (0..=data.len().checked_sub(what.len())?).rev().find(|at| data[*at..].starts_with(what))
}

impl Book {
    pub fn open(data: Vec<u8>, password: &[u8]) -> Result<Book, Failure> {
        // Pode haver lixo antes do princípio, e então tudo se conta a partir dele.
        let start = find(&data[..data.len().min(2048)], b"%PDF-", 0).ok_or(Failure::Broken)?;
        let data: Rc<[u8]> = if start > 0 { data[start..].into() } else { data.into() };
        let mut book = Book {
            data,
            spots: RefCell::default(),
            known: RefCell::default(),
            busy: RefCell::default(),
            packs: RefCell::default(),
            trailer: RefCell::default(),
            lock: None,
            is_rebuilt: Cell::new(false),
            pages: Vec::new(),
        };
        let from = book.data.len().saturating_sub(4096);
        let start = find_last(&book.data[from..], b"startxref").and_then(|at| Scanner::new(&book.data, from + at + 9).count());
        if start.and_then(|start| book.read_index(start as usize)).is_none() {
            book.rebuild();
        }
        book.unlock(password)?;
        book.pages = book.find_pages();
        if book.pages.is_empty() && !book.is_rebuilt.get() {
            book.rebuild();
            book.unlock(password)?;
            book.pages = book.find_pages();
        }
        if book.pages.is_empty() { Err(Failure::Broken) } else { Ok(book) }
    }

    fn unlock(&mut self, password: &[u8]) -> Result<(), Failure> {
        self.lock = None;
        let lock = self.end("Encrypt");
        let Some(map) = lock.map() else { return Ok(()) };
        let id = self.end("ID").list().and_then(|list| self.get(list.first()?).text().map(<[u8]>::to_vec));
        let lock = Lock::new(&self.deep(map, 3), &id.unwrap_or_default(), password);
        self.lock = Some(lock.map_err(|trouble| match trouble {
            Trouble::Unknown => Failure::Lock,
            Trouble::Password => Failure::Password,
        })?);
        // O que se leu até agora ainda estava fechado, menos a própria fechadura.
        self.known.borrow_mut().clear();
        self.packs.borrow_mut().clear();
        Ok(())
    }

    /// Lê as listas que dizem onde está cada peça, da mais nova para a mais velha.
    fn read_index(&self, start: usize) -> Option<()> {
        let (mut next, mut seen) = (Vec::from([start]), BTreeSet::new());
        while let Some(at) = next.pop() {
            if !seen.insert(at) || at >= self.data.len() {
                // A última lista pode apontar mal, mas a primeira não.
                if seen.len() == 1 { return None } else { continue }
            }
            let mut scanner = Scanner::new(&self.data, at);
            let map = if scanner.eat(b"xref") {
                self.read_table(&mut scanner)?
            } else {
                let Thing::Flow(flow) = self.read_at(at, None)? else { return None };
                self.read_packed(&flow)?;
                flow.map.clone()
            };
            let link = |name: &str| map.raw(name).size();
            next.extend(link("Prev"));
            // Alguns trazem as duas listas, uma para os leitores velhos.
            next.extend(link("XRefStm"));
            let mut trailer = self.trailer.borrow_mut();
            for (name, thing) in &map.0 {
                trailer.0.entry(name.clone()).or_insert_with(|| thing.clone());
            }
        }
        (!self.end("Root").is_nothing()).then_some(())
    }

    fn read_table(&self, scanner: &mut Scanner) -> Option<Rc<Map>> {
        while !scanner.eat(b"trailer") {
            let (mut first, count) = (scanner.count()?, scanner.count()?);
            for index in 0..count {
                let (at, _) = (scanner.count()?, scanner.count()?);
                scanner.skip_spaces();
                let kind = scanner.word();
                // Há quem comece a contar em um a peça que é a zero.
                if index == 0 && first == 1 && kind == b"f" && at == 0 {
                    first = 0;
                }
                let spot = if kind == b"n" && at > 0 { Spot::At(at as usize) } else { Spot::Free };
                self.spots.borrow_mut().entry(u32::try_from(first + index).ok()?).or_insert(spot);
            }
        }
        scanner.thing()?.map().cloned()
    }

    fn read_packed(&self, flow: &Flow) -> Option<()> {
        let sizes: Vec<usize> = flow.map.raw("W").list()?.iter().map(|size| size.size().unwrap_or(0)).collect();
        let [a, b, c] = sizes[..] else { return None };
        if a.max(b).max(c) > 8 || b == 0 {
            return None;
        }
        let ranges = match flow.map.raw("Index").list() {
            Some(list) => list.iter().map(|value| value.size().unwrap_or(0)).collect(),
            None => Vec::from([0, flow.map.raw("Size").size()?]),
        };
        let data = self.unpack(flow);
        let mut lines = data.chunks_exact(a + b + c);
        for range in ranges.chunks_exact(2) {
            for (id, line) in (range[0]..range[0].checked_add(range[1])?).zip(&mut lines) {
                let read = |part: &[u8]| part.iter().fold(0usize, |value, byte| value << 8 | usize::from(*byte));
                let (kind, place, more) = (if a == 0 { 1 } else { read(&line[..a]) }, read(&line[a..a + b]), read(&line[a + b..]));
                let spot = match kind {
                    1 => Spot::At(place),
                    2 => Spot::Inside(place as u32, more),
                    _ => Spot::Free,
                };
                self.spots.borrow_mut().entry(u32::try_from(id).ok()?).or_insert(spot);
            }
        }
        Some(())
    }

    /// Procura as peças pelo ficheiro fora. Das repetidas vale a última.
    fn rebuild(&self) {
        self.is_rebuilt.set(true);
        self.known.borrow_mut().clear();
        self.packs.borrow_mut().clear();
        let mut spots = BTreeMap::new();
        let mut trailer = Map::default();
        let mut at = 0;
        let mut packs = Vec::new();
        while at < self.data.len() {
            let byte = self.data[at];
            let is_start = at == 0 || is_space(self.data[at - 1]) || self.data[..at].ends_with(b"endobj");
            if is_start && byte.is_ascii_digit() {
                let mut scanner = Scanner::new(&self.data, at);
                if let (Some(id), Some(_), true) = (scanner.count(), scanner.count(), scanner.eat(b"obj")) {
                    if let Ok(id) = u32::try_from(id) {
                        spots.insert(id, Spot::At(at));
                        // As que trazem outras lá dentro, ou que fazem de lista.
                        let map = Scanner::new(&self.data, scanner.at).thing().and_then(|thing| thing.map().cloned());
                        match map.as_ref().and_then(|map| map.raw("Type").name()) {
                            Some("ObjStm") => packs.push(id),
                            Some("XRef") => map.iter().flat_map(|map| &map.0).for_each(|(name, thing)| _ = trailer.0.insert(name.clone(), thing.clone())),
                            Some("Catalog") => _ = trailer.0.insert("Root".into(), Thing::Link(id)),
                            _ => {}
                        }
                    }
                    // Os dados não se percorrem, que podem ter lá dentro outro PDF.
                    at = scanner.at;
                    let end = find(&self.data, b"endobj", at).unwrap_or(self.data.len());
                    if let Some(flow) = find(&self.data[..end], b"stream", at) {
                        at = find(&self.data, b"endstream", flow).unwrap_or(end);
                    }
                    continue;
                }
            }
            if is_start && self.data[at..].starts_with(b"trailer") {
                if let Some(map) = Scanner::new(&self.data, at + 7).thing().and_then(|thing| thing.map().cloned()) {
                    map.0.iter().for_each(|(name, thing)| _ = trailer.0.insert(name.clone(), thing.clone()));
                }
            }
            at += 1;
        }
        *self.spots.borrow_mut() = spots;
        for id in packs {
            for (place, (inner, _)) in self.pack(id).iter().flat_map(|pack| pack.starts.iter()).enumerate() {
                self.spots.borrow_mut().entry(*inner).or_insert(Spot::Inside(id, place));
            }
        }
        *self.trailer.borrow_mut() = trailer;
        if self.end("Root").is_nothing() {
            // Nem se sabe por onde começa: procura-se.
            let ids: Vec<u32> = self.spots.borrow().keys().copied().collect();
            let root = ids.into_iter().find(|id| self.get(&Thing::Link(*id)).map().is_some_and(|map| map.raw("Type").name() == Some("Catalog")));
            if let Some(id) = root {
                self.trailer.borrow_mut().0.insert("Root".into(), Thing::Link(id));
            }
        }
    }

    /// Lê a peça que começa neste sítio com `12 0 obj`. Se se souber o número, tem de ser esse.
    fn read_at(&self, at: usize, wanted: Option<u32>) -> Option<Thing> {
        let mut scanner = Scanner::new(&self.data, at);
        let (id, part) = (u32::try_from(scanner.count()?).ok()?, scanner.count()? as u16);
        if !scanner.eat(b"obj") || wanted.is_some_and(|wanted| wanted != id) {
            return None;
        }
        let thing = scanner.thing().unwrap_or(Thing::Nothing);
        let thing = match &self.lock {
            Some(lock) => open_texts(thing, lock, id, part),
            None => thing,
        };
        let Thing::Map(map) = &thing else { return Some(thing) };
        if !scanner.eat(b"stream") {
            return Some(thing);
        }
        // Depois da palavra vem uma mudança de linha, e a seguir os dados.
        let mut start = scanner.at;
        while matches!(self.data.get(start), Some(b' ')) {
            start += 1;
        }
        start += match self.data.get(start..start + 2) {
            Some(b"\r\n") => 2,
            Some([b'\n' | b'\r', _]) => 1,
            _ => 0,
        };
        let is_end = |end: usize| Scanner::new(&self.data, end).eat(b"endstream");
        let len = self.look(map, "Length").size();
        let end = len.and_then(|len| start.checked_add(len)).filter(|end| *end <= self.data.len() && is_end(*end));
        let end = end.unwrap_or_else(|| {
            let end = find(&self.data, b"endstream", start).or_else(|| find(&self.data, b"endobj", start)).unwrap_or(self.data.len());
            end - self.data[start..end].iter().rev().take(2).take_while(|byte| matches!(byte, 10 | 13)).count()
        });
        let data = &self.data[start..end];
        let is_open = map.raw("Type").name() == Some("XRef") || filters::chain(&self.look(map, "Filter"), &Thing::Nothing).first().is_some_and(|(name, _)| &**name == "Crypt");
        let data = match &self.lock {
            Some(lock) if !is_open => lock.open_flow(id, part, data).into(),
            _ => data.into(),
        };
        Some(Thing::Flow(Rc::new(Flow { map: map.clone(), id, data })))
    }

    fn pack(&self, id: u32) -> Option<Rc<Pack>> {
        if let Some(pack) = self.packs.borrow().get(&id) {
            return Some(pack.clone());
        }
        let thing = self.get(&Thing::Link(id));
        let flow = thing.flow()?;
        let data = self.unpack(flow);
        let (count, first) = (self.look(&flow.map, "N").size()?, self.look(&flow.map, "First").size()?);
        let mut scanner = Scanner::new(&data, 0);
        let mut starts = Vec::new();
        for _ in 0..count {
            let (Some(id), Some(at)) = (scanner.count(), scanner.count()) else { break };
            starts.push((u32::try_from(id).ok()?, first + at as usize));
        }
        let pack = Rc::new(Pack { data, starts });
        self.packs.borrow_mut().insert(id, pack.clone());
        // A peça que os trazia já não faz falta.
        self.known.borrow_mut().remove(&id);
        Some(pack)
    }

    fn load(&self, id: u32) -> Option<Thing> {
        let spot = *self.spots.borrow().get(&id)?;
        match spot {
            Spot::At(at) => self.read_at(at, Some(id)),
            Spot::Inside(outer, place) => {
                let pack = self.pack(outer)?;
                let own = pack.starts.get(place).filter(|(other, _)| *other == id).or_else(|| pack.starts.iter().find(|(other, _)| *other == id))?;
                Scanner::new(&pack.data, own.1).thing()
            }
            Spot::Free => Some(Thing::Nothing),
        }
    }

    /// A peça verdadeira, se isto for uma ligação.
    pub fn get(&self, thing: &Thing) -> Thing {
        let mut thing = thing.clone();
        for _ in 0..MAX_LINKS {
            let Thing::Link(id) = thing else { return thing };
            let known = self.known.borrow().get(&id).cloned();
            thing = match known {
                Some(known) => known,
                None => {
                    if !self.busy.borrow_mut().insert(id) {
                        return Thing::Nothing;
                    }
                    let mut found = self.load(id);
                    if found.is_none() && !self.is_rebuilt.get() && self.spots.borrow().contains_key(&id) {
                        // A lista mente: procuram-se as peças todas, uma vez.
                        let old = core::mem::take(&mut *self.trailer.borrow_mut());
                        self.rebuild();
                        old.0.into_iter().for_each(|(name, thing)| _ = self.trailer.borrow_mut().0.insert(name, thing));
                        found = self.load(id);
                    }
                    self.busy.borrow_mut().remove(&id);
                    let found = found.unwrap_or(Thing::Nothing);
                    self.known.borrow_mut().insert(id, found.clone());
                    found
                }
            };
        }
        Thing::Nothing
    }

    /// O que um dicionário tem com este nome, esteja onde estiver.
    pub fn look(&self, map: &Map, name: &str) -> Thing {
        self.get(map.raw(name))
    }

    /// O primeiro destes nomes que lá estiver: há nomes compridos e curtos para o mesmo.
    pub fn look_any(&self, map: &Map, names: &[&str]) -> Thing {
        names.iter().map(|name| self.look(map, name)).find(|thing| !thing.is_nothing()).unwrap_or(Thing::Nothing)
    }

    pub fn numbers(&self, thing: &Thing) -> Vec<f32> {
        let thing = self.get(thing);
        thing.list().map_or(Vec::new(), |list| list.iter().map(|value| self.get(value).number().unwrap_or(0.0)).collect())
    }

    /// Tudo o que está lá dentro, já sem ligações.
    fn deep(&self, map: &Map, depth: usize) -> Map {
        let copy = |thing: &Thing| match self.get(thing) {
            Thing::Map(inner) if depth > 0 => Thing::Map(Rc::new(self.deep(&inner, depth - 1))),
            other => other,
        };
        Map(map.0.iter().map(|(name, thing)| (name.clone(), copy(thing))).collect())
    }

    /// Os dados já abertos. Se forem uma fotografia, ficam como ela vem, e diz-se de que tipo.
    pub fn open_flow<'a>(&self, flow: &'a Flow) -> (Cow<'a, [u8]>, Option<(Rc<str>, Rc<Map>)>) {
        let resolved = |names: &[&str]| match self.look_any(&flow.map, names) {
            Thing::List(list) => Thing::List(Rc::new(list.iter().map(|thing| self.get(thing)).collect())),
            other => other,
        };
        let chain = filters::chain(&resolved(&["Filter", "F"]), &resolved(&["DecodeParms", "DP"]));
        let mut data = Cow::Borrowed(&flow.data[..]);
        for (name, options) in chain {
            if &*name == "Crypt" {
                continue;
            }
            let options = Rc::new(self.deep(&options, 0));
            match filters::undo(&name, &data, &options) {
                Some(open) => data = Cow::Owned(open),
                None => return (data, Some((name, options))),
            }
        }
        (data, None)
    }

    pub fn unpack(&self, flow: &Flow) -> Vec<u8> {
        self.open_flow(flow).0.into_owned()
    }

    /// O que o fim do ficheiro diz com este nome.
    fn end(&self, name: &str) -> Thing {
        let raw = self.trailer.borrow().raw(name).clone();
        self.get(&raw)
    }

    fn root(&self) -> Option<Rc<Map>> {
        self.end("Root").map().cloned()
    }

    fn find_pages(&self) -> Vec<Page> {
        let mut pages = Vec::new();
        if let Some(root) = self.root() {
            let mut seen = BTreeSet::new();
            self.walk(root.raw("Pages"), &Map::default(), &mut seen, &mut pages, 0);
        }
        if pages.is_empty() && self.is_rebuilt.get() {
            // Sem a árvore, ficam as que se encontrarem, pela ordem dos números.
            let ids: Vec<u32> = self.spots.borrow().keys().copied().collect();
            for id in ids {
                if let Some(map) = self.get(&Thing::Link(id)).map().filter(|map| map.raw("Type").name() == Some("Page")) {
                    pages.push(self.page(id, map, map));
                }
            }
        }
        pages
    }

    /// Desce a árvore das páginas. O que um ramo diz vale para as páginas dele.
    fn walk(&self, thing: &Thing, outer: &Map, seen: &mut BTreeSet<u32>, pages: &mut Vec<Page>, depth: usize) {
        let id = if let Thing::Link(id) = thing { *id } else { 0 };
        if id > 0 && !seen.insert(id) || pages.len() >= MAX_PAGES || depth > 60 {
            return;
        }
        let thing = self.get(thing);
        let Some(map) = thing.map() else { return };
        let mut whole = Map::default();
        for name in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            let own = map.raw(name);
            let value = if self.get(own).is_nothing() { outer.raw(name) } else { own };
            if !value.is_nothing() {
                whole.0.insert(name.into(), value.clone());
            }
        }
        match self.look(map, "Kids").list() {
            Some(kids) if map.raw("Type").name() != Some("Page") => kids.iter().for_each(|kid| self.walk(kid, &whole, seen, pages, depth + 1)),
            _ => pages.push(self.page(id, map, &whole)),
        }
    }

    fn page(&self, id: u32, map: &Rc<Map>, whole: &Map) -> Page {
        let area = |name: &str| {
            let values = self.numbers(whole.raw(name));
            let [a, b, c, d] = values[..] else { return None };
            let area = [a.min(c), b.min(d), a.max(c), b.max(d)];
            (area[2] - area[0] >= 1.0 && area[3] - area[1] >= 1.0).then_some(area)
        };
        let paper = area("MediaBox").unwrap_or([0.0, 0.0, 595.0, 842.0]);
        let seen = area("CropBox").map(|seen| [seen[0].max(paper[0]), seen[1].max(paper[1]), seen[2].min(paper[2]), seen[3].min(paper[3])]);
        let seen = seen.filter(|seen| seen[2] - seen[0] >= 1.0 && seen[3] - seen[1] >= 1.0).unwrap_or(paper);
        let turns = self.look(whole, "Rotate").whole().unwrap_or(0).div_euclid(90).rem_euclid(4) as u8;
        let stock = self.look(whole, "Resources").map().cloned().unwrap_or_default();
        Page { id, map: map.clone(), stock, area: seen, turns }
    }

    /// O que está escrito numa página: o programa que a desenha.
    pub fn content(&self, page: &Page) -> Vec<u8> {
        let mut out = Vec::new();
        let content = self.look(&page.map, "Contents");
        let parts = match &content {
            Thing::List(list) => list.to_vec(),
            other => Vec::from([other.clone()]),
        };
        for part in parts {
            if let Thing::Flow(flow) = self.get(&part) {
                out.extend(self.unpack(&flow));
                out.push(b'\n');
            }
        }
        out
    }

    /// Uma camada que se possa esconder está à vista?
    pub fn is_shown(&self, layer: &Thing) -> bool {
        let is_off = |layer: &Thing| {
            let all = self.root().map(|root| self.look(&root, "OCProperties"));
            let usual = all.as_ref().and_then(Thing::map).map(|all| self.look(all, "D"));
            let Some(usual) = usual.as_ref().and_then(Thing::map) else { return false };
            let listed = |name: &str| self.look(usual, name).list().is_some_and(|list| list.contains(layer));
            listed("OFF") || self.look(usual, "BaseState").name() == Some("OFF") && !listed("ON")
        };
        let thing = self.get(layer);
        let Some(map) = thing.map().filter(|map| map.raw("Type").name() == Some("OCMD")) else { return !is_off(layer) };
        // Várias juntas, e basta uma ou são precisas todas.
        let layers = match map.raw("OCGs") {
            Thing::Link(id) => match self.get(&Thing::Link(*id)) {
                Thing::List(list) => list.to_vec(),
                _ => Vec::from([Thing::Link(*id)]),
            },
            Thing::List(list) => list.to_vec(),
            _ => return true,
        };
        match self.look(map, "P").name() {
            Some("AllOn") => layers.iter().all(|layer| !is_off(layer)),
            Some("AnyOff") => layers.iter().any(is_off),
            Some("AllOff") => layers.iter().all(is_off),
            _ => layers.is_empty() || layers.iter().any(|layer| !is_off(layer)),
        }
    }

    pub fn title(&self) -> Option<String> {
        let info = self.end("Info");
        let title = self.look(info.map()?, "Title");
        let title = readable(title.text()?);
        Some(title.trim().into()).filter(|title: &String| !title.is_empty())
    }

    /// Onde leva uma ligação ou uma linha do índice.
    pub fn goal(&self, thing: &Thing) -> Option<Goal> {
        let mut thing = self.get(thing);
        for _ in 0..4 {
            thing = match &thing {
                Thing::List(list) => {
                    let page = match list.first()? {
                        Thing::Link(id) => self.pages.iter().position(|page| page.id == *id)?,
                        other => other.size()?,
                    };
                    let place = match list.get(1).and_then(Thing::name) {
                        Some("XYZ") => list.get(3),
                        Some("FitH" | "FitBH") => list.get(2),
                        Some("FitR") => list.get(5),
                        _ => None,
                    };
                    return (page < self.pages.len()).then(|| Goal { page, top: place.and_then(|place| self.get(place).number()) });
                }
                Thing::Map(map) => self.look(map, "D"),
                Thing::Name(name) => self.look(self.look(&*self.root()?, "Dests").map()?, name),
                Thing::Text(name) => {
                    let names = self.look(&*self.root()?, "Names");
                    self.named(names.map()?.raw("Dests"), name, 0)?
                }
                _ => return None,
            };
        }
        None
    }

    pub fn links(&self, page: &Page) -> Vec<Link> {
        let notes = self.look(&page.map, "Annots");
        let mut out = Vec::new();
        for note in notes.list().map_or(&[][..], |list| &list[..]) {
            let note = self.get(note);
            let Some(map) = note.map().filter(|map| self.look(map, "Subtype").name() == Some("Link")) else { continue };
            let Ok(area) = self.numbers(map.raw("Rect")).try_into() else { continue };
            let act = self.look(map, "A");
            let address = act.map().and_then(|act| self.look(act, "URI").text().map(|text| String::from_utf8_lossy(text).trim().into()));
            let aim = address.map(Aim::Address).or_else(|| self.goal(map.raw("Dest")).or_else(|| self.goal(map.raw("A"))).map(Aim::Inside));
            out.extend(aim.map(|aim| Link { area, aim }));
        }
        out
    }

    /// Procura um nome numa árvore deles.
    fn named(&self, tree: &Thing, name: &[u8], depth: usize) -> Option<Thing> {
        let tree = self.get(tree);
        let map = tree.map().filter(|_| depth < 30)?;
        if let Some(list) = self.look(map, "Names").list() {
            if let Some(pair) = list.chunks_exact(2).find(|pair| self.get(&pair[0]).text() == Some(name)) {
                return Some(self.get(&pair[1]));
            }
        }
        let kids = self.look(map, "Kids");
        kids.list()?.iter().find_map(|kid| {
            let inner = self.get(kid);
            let limits = self.look(inner.map()?, "Limits");
            let is_out = limits.list().is_some_and(|limits| match (limits.first().map(|low| self.get(low)), limits.get(1).map(|high| self.get(high))) {
                (Some(low), Some(high)) => low.text().is_some_and(|low| name < low) || high.text().is_some_and(|high| name > high),
                _ => false,
            });
            if is_out { None } else { self.named(&inner, name, depth + 1) }
        })
    }

    pub fn chapters(&self) -> Vec<Chapter> {
        let mut out = Vec::new();
        let first = self.root().map(|root| self.look(&root, "Outlines")).and_then(|all| all.map().map(|map| map.raw("First").clone()));
        let mut seen = BTreeSet::new();
        self.read_chapters(first.unwrap_or(Thing::Nothing), 0, &mut seen, &mut out);
        out
    }

    fn read_chapters(&self, mut next: Thing, level: usize, seen: &mut BTreeSet<u32>, out: &mut Vec<Chapter>) {
        while let Thing::Link(id) = next {
            if !seen.insert(id) || out.len() >= MAX_CHAPTERS || level > 20 {
                return;
            }
            let thing = self.get(&next);
            let Some(map) = thing.map() else { return };
            let title = self.look(map, "Title").text().map(readable).unwrap_or_default();
            let goal = self.goal(map.raw("Dest")).or_else(|| self.goal(map.raw("A")));
            out.push(Chapter { level, title: title.split_whitespace().collect::<Vec<_>>().join(" "), goal });
            self.read_chapters(map.raw("First").clone(), level + 1, seen, out);
            next = map.raw("Next").clone();
        }
    }
}

fn open_texts(thing: Thing, lock: &Lock, id: u32, part: u16) -> Thing {
    match thing {
        Thing::Text(text) => Thing::Text(lock.open_text(id, part, &text).into()),
        Thing::List(list) => Thing::List(Rc::new(list.iter().map(|thing| open_texts(thing.clone(), lock, id, part)).collect())),
        Thing::Map(map) => Thing::Map(Rc::new(Map(map.0.iter().map(|(name, thing)| (name.clone(), open_texts(thing.clone(), lock, id, part))).collect()))),
        other => other,
    }
}

/// Lê um programa de uma página, ordem a ordem, com o que vem antes de cada uma.
pub fn orders<'a>(data: &'a [u8], mut act: impl FnMut(&[u8], &[Thing], &mut Scanner<'a>) -> bool) {
    let mut scanner = Scanner::new(data, 0);
    scanner.has_links = false;
    let mut stack = Vec::new();
    while let Some(piece) = scanner.piece() {
        match piece {
            Piece::Thing(thing) => {
                // Nenhuma ordem precisa de tantas.
                if stack.len() < 512 {
                    stack.push(thing);
                }
            }
            Piece::Word(word) => {
                if !act(word, &stack, &mut scanner) {
                    return;
                }
                stack.clear();
            }
        }
    }
}
