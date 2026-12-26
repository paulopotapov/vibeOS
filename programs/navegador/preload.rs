//! O que já se sabe que vai fazer falta (programas, folhas de estilo, módulos, imagens) vai-se
//! buscar de uma vez, até seis por sítio e sem parar a página. Fica guardado por endereço até
//! chegar a vez de o usar: a ordem em que as coisas correm não muda. O que corre mal aqui
//! pede-se depois outra vez pelo caminho normal, que é quem conta o que falhou.

use alloc::collections::VecDeque;

use super::decode::{Decoder, ACCEPTED};
use super::http::{self, Incoming, Share};
use super::scripts::place_of;
use super::transfers::site_of;
use super::*;

pub const PER_SITE: usize = 6;
const MOST: usize = 12;
/// Quantas ligações há ao todo, a contar com as dos pedidos dos programas.
const ALL: usize = 18;
pub const EVERY_MS: u64 = 4;
/// Quanto se espera por mais um bocado, e pela resposta inteira.
const SILENCE_MS: u64 = 30_000;
const TOTAL_MS: u64 = 120_000;
/// Limites do que fica guardado.
const MAX_ITEMS: usize = 512;
const MAX_BYTES: usize = 48 << 20;

enum State {
    Coming,
    Here(Response),
    Failed,
}

struct Get {
    key: String,
    url: Url,
    connection: Option<Connection>,
    /// O pedido que ainda não seguiu, porque a ligação não está feita.
    unsent: Option<Vec<u8>>,
    is_reused: bool,
    has_heard: bool,
    incoming: Incoming,
    body: Vec<u8>,
    since: u64,
    began: u64,
    hops: u8,
    cookies: Share,
}

#[derive(Default)]
pub struct Preload {
    states: Vec<(String, State)>,
    waiting: VecDeque<(String, Url)>,
    live: Vec<Get>,
    /// A página que pede, se veio da rede.
    home: Option<Url>,
    bytes: usize,
    next: u64,
    /// Muda sempre que alguma coisa chega ou falha.
    pub version: u64,
    /// O próximo programa está à espera, e desde que versão se sabe isso.
    pub held: Option<u64>,
}

impl Preload {
    pub fn is_good(&self, url: &Url) -> bool {
        let key = url.show();
        self.state(&key).is_some_and(|at| matches!(&self.states[at].1, State::Here(response) if response.status < 400))
    }

    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || !self.live.is_empty()
    }

    pub fn live(&self) -> usize {
        self.live.len()
    }

    pub fn nap(&self) -> u64 {
        if self.is_busy() { EVERY_MS } else { u64::MAX }
    }

    /// Outra página, ou a pessoa desistiu.
    pub fn clear(&mut self, home: Option<Url>) {
        *self = Self { home, version: self.version + 1, ..Self::default() };
    }

    fn state(&self, key: &str) -> Option<usize> {
        self.states.iter().position(|(other, _)| other == key)
    }

    fn settle(&mut self, key: &str, state: State) {
        if let Some(at) = self.state(key) {
            self.states[at].1 = state;
        }
        self.version += 1;
    }
}

impl Browser {
    /// Começa a ir buscar este endereço, se ainda não se foi. Verdadeiro enquanto não chega.
    pub fn hold(&mut self, url: &Url) -> bool {
        // Os `<iframe>` têm outra origem: vão pelo caminho normal.
        if self.depth > 0 {
            return false;
        }
        let key = url.show();
        if let Some(at) = self.preload.state(&key) {
            return matches!(self.preload.states[at].1, State::Coming);
        }
        // Uma página segura não vai buscar nada às claras.
        let is_refused = self.preload.home.as_ref().is_some_and(|home| home.secure && !url.secure);
        if is_refused || self.preload.states.len() >= MAX_ITEMS || self.preload.bytes >= MAX_BYTES || self.session.cached(url).is_some() {
            return false;
        }
        self.preload.states.push((key.clone(), State::Coming));
        self.preload.waiting.push_back((key, url.clone()));
        true
    }

    pub fn hold_place(&mut self, place: &Place) -> bool {
        match place {
            Place::Web(url) => self.hold(url),
            _ => false,
        }
    }

    pub fn hold_address(&mut self, address: &str) -> bool {
        place_of(address).is_some_and(|place| self.hold_place(&place))
    }

    /// Se o endereço está a caminho ou já chegou, espera por ele e tira-o da reserva.
    pub fn take_preloaded(&mut self, url: &Url) -> Result<Option<Response>, i64> {
        let key = url.show();
        let Some(at) = self.preload.state(&key).filter(|_| self.depth == 0) else { return Ok(None) };
        if matches!(self.preload.states[at].1, State::Coming) {
            // Este passa à frente.
            if let Some(at) = self.preload.waiting.iter().position(|(other, _)| *other == key) {
                if let Some(first) = self.preload.waiting.remove(at) {
                    self.preload.waiting.push_front(first);
                }
            }
        }
        loop {
            let Some(at) = self.preload.state(&key) else { return Ok(None) };
            if !matches!(self.preload.states[at].1, State::Coming) {
                self.preload.version += 1;
                return Ok(match self.preload.states.remove(at).1 {
                    State::Here(response) => {
                        self.preload.bytes = self.preload.bytes.saturating_sub(response.body.len());
                        Some(response)
                    }
                    _ => None,
                });
            }
            while let Some(event) = self.window.wait(0) {
                match event.0 {
                    abi::EVENT_CLOSE => return Err(CLOSED),
                    abi::EVENT_KEY if event.1 as u32 == abi::KEY_ESCAPE => {
                        let home = self.preload.home.take();
                        self.preload.clear(home);
                        return Err(GAVE_UP);
                    }
                    _ => scripts::keep_event(event),
                }
            }
            self.preload.next = 0;
            self.pump_preload();
            system::sleep(2);
        }
    }

    /// Avança o que está a caminho, sem esperar por nada.
    pub fn pump_preload(&mut self) {
        let now = system::time();
        if now < self.preload.next || !self.preload.is_busy() {
            return;
        }
        self.preload.next = now + EVERY_MS;
        self.session.cookies.date = system::date();
        self.session.now = now;
        self.begin_preloads();
        let mut at = 0;
        while at < self.preload.live.len() {
            let mut get = self.preload.live.swap_remove(at);
            match self.advance_preload(&mut get) {
                None => {
                    self.preload.live.push(get);
                    let last = self.preload.live.len() - 1;
                    self.preload.live.swap(at, last);
                    at += 1;
                }
                Some(state) => {
                    if let Some(state) = state {
                        self.preload.settle(&get.key.clone(), state);
                    }
                }
            }
        }
    }

    fn begin_preloads(&mut self) {
        let mut at = 0;
        let others = self.page.script.as_ref().map_or(0, |script| script.hub.live());
        while at < self.preload.waiting.len() && self.preload.live.len() < MOST.min(ALL.saturating_sub(others).max(1)) {
            let url = &self.preload.waiting[at].1;
            let same = |other: &&Get| (other.url.secure, &other.url.host, other.url.port) == (url.secure, &url.host, url.port);
            if self.preload.live.iter().filter(same).count() >= PER_SITE {
                at += 1;
                continue;
            }
            let Some((key, url)) = self.preload.waiting.remove(at) else { return };
            let mut get = Get {
                key, url, connection: None, unsent: None, is_reused: false, has_heard: false, incoming: Incoming::new(false),
                body: Vec::new(), since: 0, began: system::time(), hops: 0, cookies: Share::Home,
            };
            match self.send_preload(&mut get, false) {
                Ok(()) => self.preload.live.push(get),
                Err(abi::NO_ROOM) if !self.preload.live.is_empty() => return self.preload.waiting.push_front((get.key, get.url)),
                Err(_) => self.preload.settle(&get.key, State::Failed),
            }
        }
    }

    /// O mesmo pedido que o caminho normal faria.
    fn send_preload(&mut self, get: &mut Get, is_fresh: bool) -> Result<(), i64> {
        let home = self.preload.home.as_ref();
        // A outro site não vão cookies, nem voltam a ir depois de lá se ter estado.
        if home.is_some_and(|home| !home.same_origin(&get.url)) {
            get.cookies = Share::Never;
        }
        self.session.cookies.top = site_of(home.unwrap_or(&get.url));
        let headers = Vec::from([(String::from("Accept-Encoding"), String::from(ACCEPTED))]);
        let request = http::Request { headers, cookies: get.cookies, ..Default::default() }.write(&get.url, &self.session);
        let old = if is_fresh { None } else { self.session.take(&get.url) };
        get.is_reused = old.is_some();
        get.connection = Some(match old {
            Some(connection) => connection.with_impatience(1),
            None => Connection::start(&get.url.host, get.url.port, get.url.secure, 1)?,
        });
        (get.unsent, get.has_heard, get.incoming, get.since) = (Some(request), false, Incoming::new(false), system::time());
        get.body.clear();
        Ok(())
    }

    /// Nada enquanto não acaba. `Some(None)` é quando vai para outro endereço e volta à fila.
    fn advance_preload(&mut self, get: &mut Get) -> Option<Option<State>> {
        let failed = Some(Some(State::Failed));
        let now = system::time();
        if now.saturating_sub(get.since) > SILENCE_MS || now.saturating_sub(get.began) > TOTAL_MS {
            return failed;
        }
        let Some(connection) = &mut get.connection else { return failed };
        let mut is_over = false;
        if let Some(request) = &get.unsent {
            match connection.write_now(request) {
                Ok(false) => return None,
                Ok(true) => get.unsent = None,
                Err(_) => is_over = true,
            }
        }
        let mut buffer = alloc::vec![0; 16 << 10];
        let mut read = 0;
        while !is_over && read < 256 << 10 && !get.incoming.is_done {
            match connection.read_now(&mut buffer) {
                Ok(None) => break,
                Ok(Some(0)) | Err(_) => is_over = true,
                Ok(Some(count)) => {
                    (get.has_heard, get.since) = (true, now);
                    read += count;
                    if get.incoming.push(&buffer[..count], &mut get.body).is_err() || get.body.len() > http::MAX_BODY {
                        return failed;
                    }
                }
            }
        }
        if !get.incoming.is_done && !is_over {
            return None;
        }
        if !get.has_heard && get.is_reused {
            // O servidor já se tinha cansado de esperar.
            return match self.send_preload(get, true) {
                Ok(()) => None,
                Err(_) => failed,
            };
        }
        if !get.incoming.is_done && !(get.incoming.has_head && get.incoming.end()) {
            return failed;
        }
        self.finish_preload(get)
    }

    fn finish_preload(&mut self, get: &mut Get) -> Option<Option<State>> {
        let mut response = get.incoming.response.clone();
        response.body = core::mem::take(&mut get.body);
        if let Some(connection) = get.connection.take().filter(|_| get.incoming.is_reusable) {
            self.session.keep(&get.url, connection);
        }
        if get.cookies != Share::Never {
            for (_, line) in response.headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie")) {
                self.session.cookies.learn(&get.url, line, true);
            }
        }
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(next) = response.header("location").and_then(|link| get.url.join(link)) {
                get.hops += 1;
                if get.hops >= 10 || get.url.secure && !next.secure {
                    return Some(Some(State::Failed));
                }
                if !get.url.same_origin(&next) {
                    get.cookies = Share::Never;
                }
                get.url = next;
                return match self.send_preload(get, false) {
                    Ok(()) => {
                        self.preload.live.push(core::mem::replace(get, Get {
                            key: String::new(), url: get.url.clone(), connection: None, unsent: None, is_reused: false, has_heard: false,
                            incoming: Incoming::new(false), body: Vec::new(), since: 0, began: 0, hops: 0, cookies: Share::Never,
                        }));
                        Some(None)
                    }
                    Err(_) => Some(Some(State::Failed)),
                };
            }
        }
        if let Some(decoder) = response.header("content-encoding").and_then(Decoder::for_encoding).filter(|_| !response.body.is_empty()) {
            let Some(body) = decoder.whole(&response.body) else { return Some(Some(State::Failed)) };
            response.body = body;
        }
        self.session.remember(&get.url, &response);
        self.preload.bytes += response.body.len();
        // As folhas que esta pede vêm já a caminho.
        if response.status < 400 && response.header("content-type").is_some_and(|kind| kind.starts_with("text/css")) {
            for (link, _) in css::imports(&response.text()).0.into_iter().take(16) {
                if let Some(other) = get.url.join(&link) {
                    self.hold(&other);
                }
            }
        }
        Some(Some(State::Here(response)))
    }
}
