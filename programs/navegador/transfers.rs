//! Os pedidos que os programas de uma página fazem, todos ao mesmo tempo. Cada um avança um
//! bocado de cada vez, sem ficar à espera da rede: a resposta vai chegando à página aos pedaços
//! e a janela continua a atender a pessoa. Também leva os `WebSocket`, que depois de atendidos
//! são só bytes para um lado e para o outro.
//!
//! Só a ligação e a combinação das chaves é que se fazem de uma assentada.

use alloc::collections::VecDeque;

use super::decode::{Decoder, ACCEPTED};
use super::dom::{self, Job, Manner};
use super::http::{self, Incoming, Share};
use super::js::value::Value as Thing;
use super::scripts::{origin, place_of};
use super::*;

/// Quantos pedidos vão ao mesmo tempo para o mesmo sítio, e quantas ligações ao todo.
const PER_SITE: usize = 6;
const MOST: usize = 18;
/// De quanto em quanto se vai ver o que chegou.
const EVERY_MS: u64 = 8;
/// Quanto se entrega de uma vez a um pedido, para os outros não ficarem à espera.
const SLICE: usize = 256 << 10;
/// Quanto pode ter uma resposta inteira.
const MAX_ANSWER: usize = 64 << 20;
/// Quanto se espera pelo cabeçalho, e depois por mais um bocado.
const HEAD_MS: u64 = 120_000;
const SILENCE_MS: u64 = 300_000;

struct Transfer {
    job: Job,
    url: Url,
    connection: Option<Connection>,
    /// O pedido que ainda não seguiu, porque a ligação não está feita.
    unsent: Option<Vec<u8>>,
    /// A ligação já tinha servido: se falhar sem dizer nada, tenta-se por uma nova.
    is_reused: bool,
    has_heard: bool,
    incoming: Incoming,
    decoder: Option<Decoder>,
    /// Está-se a perguntar ao outro site se deixa.
    is_asking: bool,
    hops: u8,
    /// Passou por um site que não é o da página e saiu dele: já não diz de onde vem.
    is_tainted: bool,
    /// A última vez que chegou alguma coisa.
    since: u64,
    received: usize,
    /// Fica aberta enquanto o servidor quiser.
    is_lasting: bool,
    /// Uma resposta que se pode vir a guardar, com o que já veio dela.
    kept: Option<Response>,
}

#[derive(Default)]
pub struct Hub {
    waiting: VecDeque<Job>,
    live: Vec<Transfer>,
    /// Quando se volta a ir ver.
    next: u64,
}

/// O que há para contar à página.
enum News {
    Head { id: f64, status: u16, headers: Vec<(String, String)>, address: String, kind: &'static str },
    Chunk(f64, Vec<u8>),
    End(f64, Option<&'static str>),
}

impl Hub {
    pub fn live(&self) -> usize {
        self.live.len()
    }

    pub fn add(&mut self, job: Job) {
        self.waiting.push_back(job);
    }

    /// Manda bytes por um `WebSocket`, ou, sem nada, desiste do pedido.
    pub fn wire(&mut self, id: f64, data: Option<Vec<u8>>) {
        let Some(data) = data else {
            self.waiting.retain(|job| job.id != id);
            return self.live.retain(|transfer| transfer.job.id != id);
        };
        let found = self.live.iter_mut().find(|transfer| transfer.job.id == id);
        if let Some(connection) = found.and_then(|transfer| transfer.connection.as_mut()) {
            // Se falhar, a leitura seguinte dá por isso.
            let _ = connection.write(&data);
        }
    }

    /// Há algo de que a página ainda está à espera? O que fica aberto para sempre não conta.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || self.live.iter().any(|transfer| !transfer.is_lasting)
    }

    /// Daqui a quantos milésimos se tem de ir ver.
    pub fn nap(&self) -> Option<u64> {
        let is_quick = self.is_busy();
        (!self.waiting.is_empty() || !self.live.is_empty()).then_some(if is_quick { EVERY_MS } else { 3 * EVERY_MS })
    }

    /// Escape: desiste-se do que estava a caminho. Diz os que eram.
    pub fn stop(&mut self) -> Vec<f64> {
        let mut gone: Vec<f64> = self.waiting.drain(..).map(|job| job.id).collect();
        gone.extend(self.live.iter().filter(|transfer| !transfer.is_lasting).map(|transfer| transfer.job.id));
        self.live.retain(|transfer| transfer.is_lasting);
        gone
    }
}

/// O site, sem contar com o que vem antes do nome dele: `a.exemplo.pt` e `exemplo.pt` são o mesmo.
pub fn site_of(url: &Url) -> String {
    let parts: Vec<&str> = url.host.split('.').collect();
    let is_number = parts.iter().all(|part| part.bytes().all(|byte| byte.is_ascii_digit()));
    let count = match parts[..] {
        // Coisas como `co.uk` ou `com.br`.
        [.., second, last] if last.len() == 2 && second.len() <= 3 => 3,
        _ => 2,
    };
    let start = if is_number { 0 } else { parts.len().saturating_sub(count) };
    format!("{}://{}", if url.secure { "https" } else { "http" }, parts[start..].join("."))
}

/// Só a estes é que os navegadores dizem de onde vêm os pedidos.
pub fn is_trusted(url: &Url) -> bool {
    url.secure || url.host == "localhost" || url.host.starts_with("127.")
}

fn own_of(url: &Url) -> String {
    origin(&Place::Web(url.clone()))
}

/// Estes qualquer formulário podia mandar, e por isso não é preciso perguntar.
fn is_usual(name: &str, value: &str) -> bool {
    match &name.to_ascii_lowercase()[..] {
        "accept" | "accept-language" | "content-language" => true,
        "content-type" => {
            let kind = value.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
            matches!(&kind[..], "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain")
        }
        _ => false,
    }
}

/// Os cabeçalhos em que os programas das páginas não mandam.
fn is_reserved(name: &str, is_socket: bool) -> bool {
    let name = name.to_ascii_lowercase();
    if is_socket && (name == "sec-websocket-key" || name == "sec-websocket-protocol") {
        return false;
    }
    let fixed = ["host", "connection", "content-length", "transfer-encoding", "cookie", "origin", "referer", "date", "expect", "keep-alive", "te", "trailer", "upgrade", "via", "accept-encoding", "user-agent"];
    fixed.contains(&&name[..]) || ["sec-", "proxy-", "access-control-"].iter().any(|start| name.starts_with(start))
}

/// Os que a página deu e vão mesmo.
fn given(job: &Job) -> impl Iterator<Item = &(String, String)> {
    job.headers.iter().filter(|(name, _)| !is_reserved(name, job.manner == Manner::Socket))
}

/// O que se sabe da página que pede.
struct Page {
    /// O endereço dela, se veio da rede.
    url: Option<Url>,
    origin: String,
}

impl Transfer {
    fn is_cross(&self, page: &Page) -> bool {
        self.is_tainted || own_of(&self.url) != page.origin
    }

    /// Vão cookies, e guardam-se os que vierem?
    fn has_cookies(&self, page: &Page) -> bool {
        self.job.credentials == 2 || self.job.credentials == 1 && !self.is_cross(page)
    }

    /// A outro site pergunta-se primeiro se deixa, se for um pedido fora do normal.
    fn needs_asking(&self, page: &Page) -> bool {
        matches!(self.job.manner, Manner::Open) && self.is_cross(page)
            && (!matches!(&self.job.method[..], "GET" | "HEAD" | "POST") || given(&self.job).any(|(name, value)| !is_usual(name, value)))
    }

    /// O site deixa que esta página veja a resposta?
    fn is_allowed(&self, page: &Page, response: &Response) -> bool {
        let from = if self.is_tainted { "null" } else { &page.origin };
        let allowed = response.header("access-control-allow-origin");
        if self.job.credentials != 2 {
            return allowed.is_some_and(|one| one == "*" || one == from);
        }
        allowed == Some(from) && response.header("access-control-allow-credentials") == Some("true")
    }

    /// O pedido, pronto a mandar.
    fn bytes(&self, page: &Page, session: &Session<Connection>) -> Vec<u8> {
        let job = &self.job;
        let is_socket = job.manner == Manner::Socket;
        let is_cross = self.is_cross(page);
        let mut headers: Vec<(String, String)> = Vec::new();
        let add = |headers: &mut Vec<(String, String)>, name: &str, value: &str| headers.push((name.to_string(), value.to_string()));
        let from = if self.is_tainted { "null" } else { &page.origin };
        if self.is_asking {
            add(&mut headers, "Accept", "*/*");
            add(&mut headers, "Access-Control-Request-Method", &job.method);
            let mut special: Vec<String> = given(job).filter(|(name, value)| !is_usual(name, value)).map(|(name, _)| name.to_ascii_lowercase()).collect();
            special.sort();
            if !special.is_empty() {
                add(&mut headers, "Access-Control-Request-Headers", &special.join(","));
            }
        } else {
            headers.extend(given(job).cloned());
            if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("accept")) {
                add(&mut headers, "Accept", "*/*");
            }
        }
        if is_socket {
            add(&mut headers, "Upgrade", "websocket");
            add(&mut headers, "Connection", "Upgrade");
            add(&mut headers, "Sec-WebSocket-Version", "13");
        } else {
            add(&mut headers, "Accept-Encoding", ACCEPTED);
        }
        if self.is_asking || is_socket || is_cross && job.manner != Manner::Blind || !matches!(&job.method[..], "GET" | "HEAD") {
            add(&mut headers, "Origin", from);
        }
        if let Some(here) = page.url.as_ref().filter(|here| !here.secure || self.url.secure) {
            let whole = here.show();
            let referrer = if own_of(&self.url) == own_of(here) { whole } else { format!("{}/", own_of(here)) };
            add(&mut headers, "Referer", &referrer);
        }
        if is_trusted(&self.url) {
            let site = match &page.url {
                Some(here) if !is_cross && own_of(here) == own_of(&self.url) => "same-origin",
                Some(here) if page.origin != "null" && site_of(here) == site_of(&self.url) => "same-site",
                _ => "cross-site",
            };
            let mode = match job.manner {
                Manner::Socket => "websocket",
                Manner::Blind => "no-cors",
                Manner::Same => "same-origin",
                _ => "cors",
            };
            add(&mut headers, "Sec-Fetch-Site", site);
            add(&mut headers, "Sec-Fetch-Mode", mode);
            add(&mut headers, "Sec-Fetch-Dest", if job.manner == Manner::Sound { "audio" } else { "empty" });
        }
        let cookies = if self.has_cookies(page) && !self.is_asking { Share::Home } else { Share::Never };
        let cross_site = page.origin == "null" || page.url.as_ref().is_none_or(|here| site_of(here) != site_of(&self.url));
        let body = if self.is_asking { &[] } else { job.body.as_deref().unwrap_or(&[]) };
        let method = if self.is_asking { "OPTIONS" } else { &job.method };
        http::Request { method, headers, body, cookies, cross_site }.write(&self.url, session)
    }

    /// Liga (ou aproveita uma ligação) e manda o pedido.
    fn send(&mut self, page: &Page, session: &mut Session<Connection>, is_fresh: bool) -> Result<(), &'static str> {
        let is_quiet = self.is_asking || matches!(&self.job.method[..], "GET" | "HEAD");
        let old = if is_quiet && !is_fresh && self.job.manner != Manner::Socket { session.take(&self.url) } else { None };
        self.is_reused = old.is_some();
        self.has_heard = false;
        self.incoming = Incoming::new(!self.is_asking && self.job.method == "HEAD");
        self.decoder = None;
        self.kept = None;
        let mut connection = match old {
            Some(connection) => connection.with_impatience(1),
            None => match Connection::start(&self.url.host, self.url.port, self.url.secure, 1) {
                Ok(connection) => connection,
                Err(GAVE_UP) => return Err("aborted"),
                Err(error) => return Err(explain(http::Error::Network(error))),
            },
        };
        let request = self.bytes(page, session);
        let sent = connection.write_now(&request);
        self.since = system::time();
        match sent {
            Ok(is_sent) => {
                self.unsent = (!is_sent).then_some(request);
                self.connection = Some(connection);
                Ok(())
            }
            Err(_) if self.is_reused => self.send(page, session, true),
            Err(error) => Err(explain(http::Error::Network(error))),
        }
    }

    /// Lê o que já chegou. Devolve falso quando não há mais nada a fazer com este pedido.
    fn advance(&mut self, page: &Page, session: &mut Session<Connection>, news: &mut Vec<News>) -> bool {
        let id = self.job.id;
        let fail = |news: &mut Vec<News>, reason| news.push(News::End(id, Some(reason)));
        let mut body = Vec::new();
        let mut buffer = alloc::vec![0; 16 << 10];
        let (mut is_over, mut problem) = (false, None);
        if let (Some(request), Some(connection)) = (&self.unsent, &mut self.connection) {
            match connection.write_now(request) {
                Ok(true) => self.unsent = None,
                Ok(false) if system::time().saturating_sub(self.since) <= HEAD_MS => return true,
                Ok(false) => {
                    fail(news, "timed out");
                    return false;
                }
                Err(error) => {
                    fail(news, explain(http::Error::Network(error)));
                    return false;
                }
            }
        }
        while body.len() < SLICE && !self.incoming.is_done {
            let Some(connection) = &mut self.connection else { return false };
            match connection.read_now(&mut buffer) {
                Ok(None) => break,
                Ok(Some(0)) => {
                    is_over = true;
                    break;
                }
                Ok(Some(count)) => {
                    (self.has_heard, self.since) = (true, system::time());
                    if self.incoming.push(&buffer[..count], &mut body).is_err() {
                        problem = Some("the server sent nonsense");
                        break;
                    }
                }
                Err(error) => {
                    is_over = true;
                    problem = Some(explain(http::Error::Network(error)));
                    break;
                }
            }
        }
        if is_over && !self.has_heard && self.is_reused {
            // O servidor já se tinha cansado de esperar.
            return match self.send(page, session, true) {
                Ok(()) => true,
                Err(reason) => {
                    fail(news, reason);
                    false
                }
            };
        }
        if is_over && self.incoming.end() {
            problem = None;
        }
        let waited = system::time().saturating_sub(self.since);
        if !self.incoming.has_head {
            return match problem.or(is_over.then_some("connection closed")).or((waited > HEAD_MS).then_some("timed out")) {
                Some(reason) => {
                    fail(news, reason);
                    false
                }
                None => true,
            };
        }
        // Ainda não se olhou para o cabeçalho.
        if self.kept.is_none() {
            match self.head(page, session, news) {
                Ok(true) => {}
                // Foi para outro lado, ou já não há mais nada a dizer.
                Ok(false) => return self.connection.is_some(),
                Err(reason) => {
                    fail(news, reason);
                    return false;
                }
            }
        }
        self.received += body.len();
        if let Some(decoder) = &mut self.decoder {
            let packed = core::mem::take(&mut body);
            if !packed.is_empty() {
                decoder.push(&packed);
                if decoder.pull(&mut body).is_none() {
                    problem = Some("damaged content");
                }
            }
        }
        if let Some(kept) = self.kept.as_mut().filter(|kept| kept.status == 200) {
            kept.body.extend_from_slice(&body);
        }
        if !body.is_empty() {
            news.push(News::Chunk(id, body));
        }
        if self.received > MAX_ANSWER {
            problem = Some("too big");
        }
        if self.incoming.is_done {
            if let Some(kept) = self.kept.take() {
                session.remember(&self.url, &kept);
            }
            if let Some(connection) = self.connection.take().filter(|_| self.incoming.is_reusable) {
                session.now = system::time();
                session.keep(&self.url, connection);
            }
            news.push(News::End(id, None));
            return false;
        }
        match problem.or(is_over.then_some("connection closed")).or((waited > SILENCE_MS && !self.is_lasting).then_some("timed out")) {
            Some(reason) => {
                fail(news, reason);
                false
            }
            None => true,
        }
    }

    /// Chegou o cabeçalho. Verdadeiro se se vai ler o corpo para a página.
    fn head(&mut self, page: &Page, session: &mut Session<Connection>, news: &mut Vec<News>) -> Result<bool, &'static str> {
        let id = self.job.id;
        let response = self.incoming.response.clone();
        if self.is_asking {
            let wants = |name: &str, wanted: &str, is_starred: bool| {
                response.header(name).is_some_and(|all| all.split(',').any(|one| is_starred && one.trim() == "*" || one.trim().eq_ignore_ascii_case(wanted)))
            };
            let is_starred = self.job.credentials != 2;
            let is_good = (200..300).contains(&response.status) && self.is_allowed(page, &response)
                && (matches!(&self.job.method[..], "GET" | "HEAD" | "POST") || wants("access-control-allow-methods", &self.job.method, is_starred))
                && given(&self.job).filter(|(name, value)| !is_usual(name, value))
                    // A chave do pedido não vai no `*`: tem de a dizer pelo nome.
                    .all(|(name, _)| wants("access-control-allow-headers", name, is_starred && !name.eq_ignore_ascii_case("authorization")));
            if !is_good {
                return Err("blocked by CORS");
            }
            self.is_asking = false;
            if let Some(connection) = self.connection.take().filter(|_| self.incoming.is_done && self.incoming.is_reusable) {
                session.keep(&self.url, connection);
            }
            self.send(page, session, false)?;
            return Ok(false);
        }
        if self.has_cookies(page) {
            for (_, line) in response.headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie")) {
                session.cookies.learn(&self.url, line, true);
            }
        }
        let is_cross = self.is_cross(page);
        let is_checked = is_cross && matches!(self.job.manner, Manner::Open);
        let next = response.header("location").filter(|_| matches!(response.status, 301 | 302 | 303 | 307 | 308));
        if let Some(link) = next {
            if self.job.redirect == 1 || self.job.manner == Manner::Socket {
                return Err("redirect not allowed");
            }
            if self.job.redirect == 2 {
                news.push(News::Head { id, status: 0, headers: Vec::new(), address: self.url.show(), kind: "opaqueredirect" });
                news.push(News::End(id, None));
                self.connection = None;
                return Ok(false);
            }
            if is_checked && !self.is_allowed(page, &response) {
                return Err("blocked by CORS");
            }
            let next = self.url.join(link).ok_or("bad redirect")?;
            self.hops += 1;
            if self.hops > 20 {
                return Err("too many redirects");
            }
            if own_of(&next) != own_of(&self.url) {
                self.is_tainted |= is_cross;
                // Uma chave para um site não se mostra a outro.
                self.job.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
            }
            if http::turns_to_get(response.status, &self.job.method) {
                (self.job.method, self.job.body) = (String::from("GET"), None);
                self.job.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
            }
            if let Some(connection) = self.connection.take().filter(|_| self.incoming.is_done && self.incoming.is_reusable) {
                session.keep(&self.url, connection);
            }
            self.url = next;
            self.check(page)?;
            self.is_asking = self.needs_asking(page);
            self.send(page, session, false)?;
            return Ok(false);
        }
        if is_checked && !self.is_allowed(page, &response) {
            return Err("blocked by CORS");
        }
        // Um leitor de som ouve o que vier; só fica a saber se a página lhe pode mexer.
        let kind = match self.job.manner {
            Manner::Blind if is_cross => "opaque",
            Manner::Sound if is_cross && !self.is_allowed(page, &response) => "shut",
            _ if is_cross => "cors",
            _ => "basic",
        };
        if kind == "opaque" {
            news.push(News::Head { id, status: 0, headers: Vec::new(), address: self.url.show(), kind });
            news.push(News::End(id, None));
            self.connection = None;
            return Ok(false);
        }
        let exposed = response.header("access-control-expose-headers").unwrap_or("").to_ascii_lowercase();
        let is_shown = |name: &str| {
            let name = name.to_ascii_lowercase();
            let is_plain = matches!(&name[..], "content-type" | "content-length" | "content-language" | "cache-control" | "expires" | "last-modified" | "pragma");
            !name.starts_with("set-cookie") && (self.job.manner == Manner::Socket || kind == "basic" || kind == "cors" && (is_plain || exposed.split(',').any(|one| one.trim() == name || one.trim() == "*")))
        };
        let headers = response.headers.iter().filter(|(name, _)| is_shown(name)).cloned().collect();
        self.decoder = response.header("content-encoding").and_then(Decoder::for_encoding);
        self.is_lasting = response.status == 101 || response.header("content-type").is_some_and(|kind| kind.starts_with("text/event-stream"));
        news.push(News::Head { id, status: response.status, headers, address: self.url.show(), kind });
        // Só o que se pede sem nada de próprio é que se guarda para a próxima.
        let is_plain = self.job.method == "GET" && !is_cross && given(&self.job).next().is_none();
        self.kept = Some(Response { status: if is_plain { response.status } else { 0 }, headers: response.headers, body: Vec::new() });
        Ok(true)
    }

    /// O que nem se chega a pedir.
    fn check(&self, page: &Page) -> Result<(), &'static str> {
        if page.url.as_ref().is_some_and(|here| here.secure && !self.url.secure) {
            return Err("insecure address in a secure page");
        }
        if self.job.manner == Manner::Same && self.is_cross(page) {
            return Err("not the same origin");
        }
        Ok(())
    }
}

impl Browser {
    /// Há quanto tempo se pode esperar sem deixar os pedidos parados.
    pub fn transfer_nap(&self) -> u64 {
        self.page.script.as_ref().and_then(|script| script.hub.nap()).unwrap_or(u64::MAX)
    }

    /// Avança os pedidos da página. Falso se não havia nada para lhe contar.
    pub fn pump(&mut self) -> bool {
        let Some(script) = &mut self.page.script else { return false };
        let now = system::time();
        if now < script.hub.next || script.hub.waiting.is_empty() && script.hub.live.is_empty() {
            return false;
        }
        let mut hub = core::mem::take(&mut script.hub);
        hub.next = now + EVERY_MS;
        let url = if let Place::Web(url) = &self.page.place { Some(url.clone()) } else { None };
        let page = Page { origin: if url.is_some() && !self.page.is_opaque { origin(&self.page.place) } else { String::from("null") }, url };
        self.session.cookies.date = system::date();
        self.session.cookies.top = page.url.as_ref().map(site_of).unwrap_or_default();
        self.session.now = now;
        let mut news = Vec::new();
        self.begin(&mut hub, &page, &mut news);
        let session = &mut self.session;
        hub.live.retain_mut(|transfer| transfer.advance(&page, session, &mut news));
        if let Some(script) = &mut self.page.script {
            script.hub = hub;
        }
        let had_news = !news.is_empty();
        if had_news {
            self.tell_news(news);
        }
        had_news
    }

    /// Começa os que estão à espera e já cabem.
    fn begin(&mut self, hub: &mut Hub, page: &Page, news: &mut Vec<News>) {
        let mut at = 0;
        let most = MOST.saturating_sub(self.preload.live());
        while at < hub.waiting.len() && hub.live.len() < most {
            let job = &hub.waiting[at];
            let url = match (place_of(&job.address), &self.page.place) {
                (Some(Place::Web(url)), _) => url,
                // Uma página do disco ouve o que lá está, e só mexe no que estiver ao pé dela.
                (Some(Place::File(path)), Place::File(here)) if job.manner == Manner::Sound => {
                    let is_near = here.rsplit_once('/').is_some_and(|(folder, _)| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/') && !rest.contains("/..")));
                    let id = job.id;
                    match system::read_file(&path) {
                        Ok(body) => {
                            news.push(News::Head { id, status: 200, headers: Vec::new(), address: job.address.clone(), kind: if is_near { "basic" } else { "shut" } });
                            news.push(News::Chunk(id, body));
                            news.push(News::End(id, None));
                        }
                        Err(_) => news.push(News::End(id, Some("not found"))),
                    }
                    hub.waiting.remove(at);
                    continue;
                }
                _ => {
                    news.push(News::End(job.id, Some("unknown address")));
                    hub.waiting.remove(at);
                    continue;
                }
            };
            let same = |other: &Transfer| (other.url.secure, &other.url.host, other.url.port) == (url.secure, &url.host, url.port);
            // Os que ficam abertos não ocupam a vez dos outros.
            if hub.live.iter().filter(|other| !other.is_lasting && same(other)).count() >= PER_SITE {
                at += 1;
                continue;
            }
            let Some(job) = hub.waiting.remove(at) else { return };
            let mut transfer = Transfer {
                job, url, connection: None, unsent: None, is_reused: false, has_heard: false, incoming: Incoming::new(false), decoder: None,
                is_asking: false, hops: 0, is_tainted: false, since: system::time(), received: 0, is_lasting: false, kept: None,
            };
            transfer.is_lasting = transfer.job.manner == Manner::Socket;
            transfer.is_asking = transfer.needs_asking(page);
            let id = transfer.job.id;
            // O que nunca muda e já cá está não se vai buscar outra vez.
            let is_plain = transfer.job.method == "GET" && !transfer.is_cross(page) && given(&transfer.job).next().is_none();
            if let Some(response) = self.session.cached(&transfer.url).filter(|_| is_plain && transfer.check(page).is_ok()) {
                let headers = response.headers.into_iter().filter(|(name, _)| !name.eq_ignore_ascii_case("set-cookie")).collect();
                news.push(News::Head { id, status: response.status, headers, address: transfer.url.show(), kind: "basic" });
                news.push(News::Chunk(id, response.body));
                news.push(News::End(id, None));
                continue;
            }
            match transfer.check(page).and_then(|()| transfer.send(page, &mut self.session, false)) {
                Ok(()) => hub.live.push(transfer),
                Err(reason) => news.push(News::End(id, Some(reason))),
            }
        }
    }

    fn tell_news(&mut self, news: Vec<News>) {
        for one in news {
            self.script(|machine, bridge| match one {
                News::Head { id, status, headers, address, kind } => {
                    let pairs: Vec<Thing> = headers.iter().map(|(name, value)| machine.list(Vec::from([name[..].into(), value[..].into()])).into()).collect();
                    let headers = machine.list(pairs).into();
                    dom::ask(machine, bridge, "answered", &[id.into(), f64::from(status).into(), headers, address[..].into(), kind.into()])
                }
                News::Chunk(id, bytes) => {
                    let bytes = machine.bytes(bytes).into();
                    dom::ask(machine, bridge, "arrived", &[id.into(), bytes])
                }
                News::End(id, reason) => dom::ask(machine, bridge, "ended_answer", &[id.into(), reason.map_or(Thing::Null, |reason| reason.into())]),
            });
        }
    }
}
