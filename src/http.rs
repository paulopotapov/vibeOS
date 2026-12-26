//! Pedir páginas: endereços, pedidos e respostas HTTP. Não sabe por onde passam os
//! bytes, por isso serve ao kernel, aos programas e aos testes do computador.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

const MAX_HEADERS: usize = 64 << 10;
pub const MAX_BODY: usize = 16 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    /// Começa por `/` e traz também o que vier depois de `?`.
    pub path: String,
}

impl Url {
    pub fn same_origin(&self, other: &Self) -> bool {
        self.secure == other.secure && self.host == other.host && self.port == other.port
    }

    /// Sem `http://` à frente também serve.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (secure, rest) = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
            Some((scheme, _)) if !scheme.contains(['/', '?', '#']) => return None,
            _ => (false, text),
        };
        let rest = rest.split('#').next()?;
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (place, path) = rest.split_at(end);
        let (host, port) = match place.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (place, if secure { 443 } else { 80 }),
        };
        let host = plain_name(host)?;
        let mut clean = String::from(if path.starts_with('/') { "" } else { "/" });
        for byte in path.bytes() {
            // O que não pode ir como está vai pelo número: %20 é um espaço.
            if byte.is_ascii_graphic() {
                clean.push(byte.into());
            } else {
                clean.push_str(&alloc::format!("%{byte:02X}"));
            }
        }
        Some(Self { secure, host, port, path: clean })
    }

    /// O endereço de uma ligação que está nesta página.
    pub fn join(&self, link: &str) -> Option<Self> {
        let link = link.trim();
        let scheme = if self.secure { "https" } else { "http" };
        if let Some(rest) = link.strip_prefix("//") {
            return Self::parse(&alloc::format!("{scheme}://{rest}"));
        }
        let start = link.split(['/', '?', '#']).next().unwrap_or("");
        if start.contains(':') {
            return Self::parse(link).filter(|_| link.contains("://"));
        }
        let page = self.path.split('?').next().unwrap_or("/");
        let path = match link.chars().next() {
            None | Some('#') => self.path.clone(),
            Some('/') => link.to_string(),
            Some('?') => alloc::format!("{page}{link}"),
            Some(_) => alloc::format!("{}/{link}", page.rsplit_once('/').map_or("", |(folder, _)| folder)),
        };
        let (path, query) = path.split_once('?').map_or((&path[..], None), |(path, query)| (path, Some(query)));
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/').skip(1) {
            match part {
                "." => {}
                ".." => drop(parts.pop()),
                part => parts.push(part),
            }
        }
        // `a/.` e `a/..` acabam numa pasta.
        let tail = if path.ends_with("/.") || path.ends_with("/..") { "/" } else { "" };
        let query = query.map_or(String::new(), |query| alloc::format!("?{query}"));
        Self::parse(&alloc::format!("{scheme}://{}:{}/{}{tail}{query}", self.host, self.port, parts.join("/")))
    }

    pub fn show(&self) -> String {
        let (scheme, usual) = if self.secure { ("https", 443) } else { ("http", 80) };
        let port = if self.port == usual { String::new() } else { alloc::format!(":{}", self.port) };
        alloc::format!("{scheme}://{}{port}{}", self.host, self.path)
    }
}

/// Por onde se fala com o servidor.
pub trait Stream {
    type Error;
    /// Relógio monotónico em milissegundos. Os testes sem relógio usam zero.
    fn now_ms() -> u64 { 0 }
    /// Zero é o fim.
    fn read(&mut self, data: &mut [u8]) -> Result<usize, Self::Error>;
    fn write(&mut self, data: &[u8]) -> Result<(), Self::Error>;

    /// Este erro quer dizer que o outro lado já tinha desligado?
    fn is_cut(_: &Self::Error) -> bool {
        false
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    BadUrl,
    /// O servidor respondeu algo que não se percebe.
    BadAnswer,
    TooBig,
    Timeout,
    UnsafeRedirect,
    /// Manda de um sítio para outro sem parar.
    Lost,
    Network(E),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(other, _)| other.eq_ignore_ascii_case(name)).map(|(_, value)| &value[..])
    }

    /// O texto da página, seja UTF-8 ou o latim que se usava antes.
    pub fn text(&self) -> String {
        match core::str::from_utf8(&self.body) {
            Ok(text) => text.to_string(),
            Err(_) if self.header("content-type").is_some_and(|kind| kind.to_ascii_lowercase().contains("utf-8")) => {
                String::from_utf8_lossy(&self.body).into_owned()
            }
            Err(_) => self.body.iter().map(|byte| char::from(*byte)).collect(),
        }
    }
}

/// O que os sites pediram para lhes lembrarmos. Só dura enquanto isto existir.
#[derive(Default)]
pub struct Cookies(Vec<Cookie>);

struct Cookie {
    /// Só se envia ao anfitrião que o definiu.
    host: String,
    strict: bool,
    path: String,
    secure: bool,
    /// O site não quer que os programas da página o vejam.
    hidden: bool,
    name: String,
    value: String,
}

const MAX_COOKIES: usize = 300;

impl Cookies {
    /// Guarda uma linha `Set-Cookie`. Um programa da página também as pode escrever, mas
    /// não mexe nos que o site lhe esconde.
    pub fn learn(&mut self, url: &Url, line: &str, from_server: bool) {
        let mut parts = line.split(';').map(str::trim);
        let Some((name, value)) = parts.next().and_then(|part| part.split_once('=')) else { return };
        let folder = url.path.split('?').next().and_then(|path| path.rsplit_once('/')).map_or("", |(folder, _)| folder);
        let mut cookie = Cookie {
            host: url.host.clone(),
            strict: false,
            path: if folder.is_empty() { String::from("/") } else { folder.to_string() },
            secure: false,
            hidden: false,
            name: name.trim().to_string(),
            value: value.trim().to_string(),
        };
        let mut gone = false;
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            match &key.trim().to_ascii_lowercase()[..] {
                "domain" => {
                    let domain = value.trim().trim_start_matches('.').to_ascii_lowercase();
                    // Sem lista de sufixos públicos, nunca alargar o domínio.
                    if domain != url.host {
                        return;
                    }
                }
                "samesite" => cookie.strict = value.trim().eq_ignore_ascii_case("strict"),
                "path" if value.starts_with('/') => cookie.path = value.to_string(),
                "secure" => cookie.secure = true,
                "httponly" => cookie.hidden = true,
                "max-age" => gone = value.trim().parse::<i64>().is_ok_and(|age| age <= 0),
                _ => {}
            }
        }
        if name.bytes().chain(value.bytes()).any(|byte| byte.is_ascii_control())
            || !url.secure && self.0.iter().any(|old| old.secure && old.host == cookie.host && old.name == cookie.name)
        {
            return;
        }
        if cookie.secure && !url.secure || cookie.name.len() + cookie.value.len() > 4096 {
            return;
        }
        let same = |old: &Cookie| (&old.name, &old.host, &old.path) == (&cookie.name, &cookie.host, &cookie.path);
        if !from_server && (cookie.hidden || self.0.iter().any(|old| old.hidden && same(old))) {
            return;
        }
        self.0.retain(|old| !same(old));
        if !gone {
            if self.0.len() == MAX_COOKIES {
                self.0.remove(0);
            }
            self.0.push(cookie);
        }
    }

    /// O que se manda a este site.
    fn header(&self, url: &Url, navigation: bool) -> String {
        let all = self.pairs(url, true, navigation);
        if all.is_empty() { String::new() } else { alloc::format!("Cookie: {all}\r\n") }
    }

    /// O que os programas de uma página deste site podem ver.
    #[allow(dead_code)] // Só o navegador os corre.
    pub fn shown(&self, url: &Url) -> String {
        self.pairs(url, false, false)
    }

    fn pairs(&self, url: &Url, with_hidden: bool, navigation: bool) -> String {
        let path = url.path.split('?').next().unwrap_or("/");
        let good = |cookie: &&Cookie| {
            let inside = path.strip_prefix(&cookie.path[..]).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || cookie.path.ends_with('/'));
            let here = url.host == cookie.host && !(navigation && cookie.strict);
            here && inside && (url.secure || !cookie.secure) && (with_hidden || !cookie.hidden)
        };
        let all: Vec<String> = self.0.iter().filter(good).map(|cookie| alloc::format!("{}={}", cookie.name, cookie.value)).collect();
        all.join("; ")
    }
}

/// Uma ligação que ficou aberta à espera de mais pedidos para o mesmo sítio.
struct Idle<C> {
    secure: bool,
    host: String,
    port: u16,
    since: u64,
    connection: C,
}

/// O que se guarda de umas páginas para as outras.
pub struct Session<C> {
    pub cookies: Cookies,
    /// Que horas são, em milissegundos. É quem usa isto que o diz.
    pub now: u64,
    /// Quantas ligações podem ficar abertas.
    most: usize,
    idle: Vec<Idle<C>>,
}

/// Quanto tempo se confia numa ligação parada. Os servidores costumam desligar ao fim de
/// pouco mais.
const IDLE_MS: u64 = 15_000;

impl<C> Session<C> {
    pub fn new(most: usize) -> Self {
        Self { cookies: Cookies::default(), now: 0, most, idle: Vec::new() }
    }

    fn take(&mut self, url: &Url) -> Option<C> {
        self.idle.retain(|idle| self.now.saturating_sub(idle.since) < IDLE_MS);
        let fits = |idle: &Idle<C>| (idle.secure, &idle.host[..], idle.port) == (url.secure, &url.host[..], url.port);
        self.idle.iter().position(fits).map(|index| self.idle.remove(index).connection)
    }

    fn keep(&mut self, url: &Url, connection: C) {
        if self.idle.len() == self.most {
            self.idle.remove(0);
        }
        self.idle.push(Idle { secure: url.secure, host: url.host.clone(), port: url.port, since: self.now, connection });
    }
}

/// Pede uma página e segue para onde ela mandar. Devolve também onde foi parar.
pub fn get<S: Stream>(url: &str, mut open: impl FnMut(&Url) -> Result<S, S::Error>) -> Result<(Url, Response), Error<S::Error>> {
    send(Url::parse(url).ok_or(Error::BadUrl)?, None, &mut Session::<S>::new(0), |url, _| open(url))
}

/// Igual, mas também pode mandar um formulário, lembra-se do que os sites pedem e
/// aproveita as ligações. `open` faz uma nova ou embrulha a que lhe derem.
pub fn send<S: Stream + Into<C>, C>(
    url: Url, form: Option<&str>, session: &mut Session<C>, open: impl FnMut(&Url, Option<C>) -> Result<S, S::Error>,
) -> Result<(Url, Response), Error<S::Error>> {
    let mut request = Request::default();
    if let Some(form) = form {
        request.method = "POST";
        request.headers = Vec::from([("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())]);
        request.body = form.as_bytes();
    }
    request.send(url, session, open)
}

/// Um pedido com tudo o que se lhe pode pôr.
pub struct Request<'a> {
    pub method: &'a str,
    pub headers: Vec<(String, String)>,
    pub body: &'a [u8],
    pub cookies: Share,
}

/// Com quem se partilham os cookies.
#[derive(Clone, Copy, PartialEq)]
pub enum Share {
    /// Com quem responder, mesmo que o pedido acabe noutro site.
    Always,
    /// Navegação GET vinda de outra origem. Exclui SameSite=Strict.
    Navigation,
    /// Só com o site a que se pede.
    #[allow(dead_code)] // Só os programas das páginas pedem assim.
    Home,
    Never,
}

impl Default for Request<'_> {
    fn default() -> Self {
        Self { method: "GET", headers: Vec::new(), body: &[], cookies: Share::Always }
    }
}

impl Request<'_> {
    fn write<C>(&self, url: &Url, session: &Session<C>) -> Vec<u8> {
        let usual = url.port == if url.secure { 443 } else { 80 };
        let port = if usual { String::new() } else { alloc::format!(":{}", url.port) };
        let mut head = alloc::format!("{} {} HTTP/1.1\r\nHost: {}{port}\r\nUser-Agent: Mozilla/5.0 (vibeOS)\r\n", self.method, url.path, url.host);
        let after = if session.most > 0 { "keep-alive" } else { "close" };
        let usual = [
            ("Accept", "text/html, text/plain, image/png, image/jpeg, image/gif, image/webp, */*;q=0.1"),
            ("Accept-Language", "pt-PT, pt, en"),
            ("Connection", after),
        ];
        let own = self.headers.iter().map(|(name, value)| (&name[..], &value[..]));
        let missing = |(name, _): &(&str, &str)| !self.headers.iter().any(|(other, _)| other.eq_ignore_ascii_case(name));
        for (name, value) in usual.into_iter().filter(missing).chain(own) {
            head.push_str(&alloc::format!("{name}: {value}\r\n"));
        }
        if self.cookies != Share::Never {
            head.push_str(&session.cookies.header(url, self.cookies == Share::Navigation));
        }
        if !self.body.is_empty() || !matches!(self.method, "GET" | "HEAD" | "OPTIONS") {
            head.push_str(&alloc::format!("Content-Length: {}\r\n", self.body.len()));
        }
        head.push_str("\r\n");
        [head.as_bytes(), self.body].concat()
    }

    pub fn send<S: Stream + Into<C>, C>(
        mut self, mut url: Url, session: &mut Session<C>, mut open: impl FnMut(&Url, Option<C>) -> Result<S, S::Error>,
    ) -> Result<(Url, Response), Error<S::Error>> {
        for _ in 0..10 {
            let request = self.write(&url, session);
            // O que muda alguma coisa no servidor não se pode mandar duas vezes: vai sempre
            // por uma ligação nova.
            let mut old = if matches!(self.method, "GET" | "HEAD" | "OPTIONS") { session.take(&url) } else { None };
            let response = loop {
                let is_old = old.is_some();
                let mut stream = open(&url, old.take()).map_err(Error::Network)?;
                match ask(&mut stream, &request, self.method == "HEAD") {
                    Ok((response, true)) if session.most > 0 => {
                        session.keep(&url, stream.into());
                        break response;
                    }
                    Ok((response, _)) => break response,
                    // O servidor já se tinha cansado de esperar, ou sobrou lixo do pedido
                    // anterior.
                    Err((_, true)) if is_old => {}
                    Err((error, _)) => return Err(error),
                }
            };
            for (_, line) in response.headers.iter().filter(|(name, _)| self.cookies != Share::Never && name.eq_ignore_ascii_case("set-cookie")) {
                session.cookies.learn(&url, line, true);
            }
            match (response.status, response.header("location")) {
                (301 | 302 | 303 | 307 | 308, Some(link)) => {
                    let next = url.join(link).ok_or(Error::BadUrl)?;
                    if url.secure && !next.secure {
                        return Err(Error::UnsafeRedirect);
                    }
                    if !url.same_origin(&next) {
                        if matches!(response.status, 307 | 308) && (!self.body.is_empty() || !matches!(self.method, "GET" | "HEAD")) {
                            return Err(Error::UnsafeRedirect);
                        }
                        if self.cookies == Share::Always {
                            self.cookies = Share::Navigation;
                        }
                        // Uma chave para um site não se mostra a outro.
                        self.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
                        if self.cookies == Share::Home {
                            self.cookies = Share::Never;
                        }
                    }
                    url = next;
                    // Só o 307 e o 308 querem tudo outra vez.
                    if response.status <= 303 && self.method != "HEAD" {
                        (self.method, self.body) = ("GET", &[]);
                        self.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
                    }
                }
                _ => return Ok((url, response)),
            }
        }
        Err(Error::Lost)
    }
}

/// Lê aos bocados e guarda o que ainda não se usou.
struct Reader<'a, S> {
    stream: &'a mut S,
    deadline: u64,
    data: Vec<u8>,
    at: usize,
}

impl<S: Stream> Reader<'_, S> {
    /// Falso se já não vier mais nada.
    fn more(&mut self) -> Result<bool, Error<S::Error>> {
        if S::now_ms() >= self.deadline {
            return Err(Error::Timeout);
        }
        if self.at > 64 << 10 {
            self.data.drain(..self.at);
            self.at = 0;
        }
        let mut buffer = [0; 4096];
        let count = self.stream.read(&mut buffer).map_err(Error::Network)?;
        if S::now_ms() >= self.deadline {
            return Err(Error::Timeout);
        }
        self.data.extend_from_slice(&buffer[..count]);
        Ok(count > 0)
    }

    fn line(&mut self) -> Result<String, Error<S::Error>> {
        let mut searched = 0;
        loop {
            let rest = &self.data[self.at..];
            if let Some(end) = rest[searched..].iter().position(|byte| *byte == b'\n').map(|end| end + searched) {
                let line = String::from_utf8_lossy(&rest[..end]).trim_end_matches('\r').to_string();
                self.at += end + 1;
                return Ok(line);
            }
            searched = rest.len();
            if searched > MAX_HEADERS || !self.more()? {
                return Err(Error::BadAnswer);
            }
        }
    }

    /// Passa `count` bytes para `body`, ou todos os que vierem.
    fn copy(&mut self, count: Option<usize>, body: &mut Vec<u8>) -> Result<(), Error<S::Error>> {
        let mut left = count.unwrap_or(usize::MAX);
        if count.is_some_and(|count| count > MAX_BODY - body.len()) {
            return Err(Error::TooBig);
        }
        while left > 0 {
            let ready = &self.data[self.at..];
            let part = ready.len().min(left);
            if part > MAX_BODY - body.len() || body.try_reserve(part).is_err() {
                return Err(Error::TooBig);
            }
            body.extend_from_slice(&ready[..part]);
            self.at += part;
            left -= part;
            if left > 0 && !self.more()? {
                return if count.is_some() { Err(Error::BadAnswer) } else { Ok(()) };
            }
        }
        Ok(())
    }
}

/// Faz um pedido. Diz também se a ligação serve para outro ou, se correu mal, se vale a
/// pena tentar por uma nova.
fn ask<S: Stream>(stream: &mut S, request: &[u8], is_head: bool) -> Result<(Response, bool), (Error<S::Error>, bool)> {
    let sent = stream.write(request).map_err(Error::Network);
    sent.and_then(|()| read_from(&mut Reader { stream, deadline: S::now_ms().saturating_add(120_000), data: Vec::new(), at: 0 }, is_head)).map_err(|error| {
        let was_cut = match &error {
            Error::Network(error) => S::is_cut(error),
            error => matches!(error, Error::BadAnswer),
        };
        (error, was_cut)
    })
}

#[allow(dead_code)] // Só os testes leem uma resposta sem a pedir.
pub fn read_response<S: Stream>(stream: &mut S) -> Result<Response, Error<S::Error>> {
    read_from(&mut Reader { stream, deadline: S::now_ms().saturating_add(120_000), data: Vec::new(), at: 0 }, false).map(|(response, _)| response)
}

/// Lê uma resposta. Verdadeiro se a ligação ficar pronta para outra. As de um `HEAD` dizem
/// o tamanho do que não mandam.
fn read_from<S: Stream>(reader: &mut Reader<'_, S>, is_head: bool) -> Result<(Response, bool), Error<S::Error>> {
    let mut informational = 0;
    let mut is_new;
    let mut response = Response::default();
    loop {
        let first = reader.line()?;
        let mut words = first.split_whitespace();
        let version = words.next().unwrap_or("");
        let good = version.starts_with("HTTP/1.");
        is_new = version == "HTTP/1.1";
        response.status = words.next().and_then(|status| status.parse().ok()).filter(|_| good).ok_or(Error::BadAnswer)?;
        response.headers.clear();
        let mut size = 0;
        loop {
            let line = reader.line()?;
            if line.is_empty() {
                break;
            }
            size += line.len();
            if size > MAX_HEADERS {
                return Err(Error::BadAnswer);
            }
            if let Some((name, value)) = line.split_once(':') {
                response.headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
        // Os 1xx são só avisos: a resposta a sério vem a seguir.
        if response.status >= 200 {
            break;
        }
        informational += 1;
        if response.status < 100 || informational > 16 {
            return Err(Error::BadAnswer);
        }
    }
    let stays = is_new && !response.header("connection").is_some_and(|value| value.to_ascii_lowercase().contains("close"));
    if is_head || matches!(response.status, 204 | 304) {
        let stays = stays && reader.at == reader.data.len();
        return Ok((response, stays));
    }
    let has_end;
    let mut body = Vec::new();
    if response.header("transfer-encoding").is_some_and(|kind| kind.to_ascii_lowercase().contains("chunked")) {
        loop {
            let line = reader.line()?;
            let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| Error::BadAnswer)?;
            if size == 0 {
                // Ainda podem vir umas linhas, até uma vazia. Há quem desligue sem elas.
                let mut remaining = MAX_HEADERS;
                has_end = loop {
                    match reader.line() {
                        Ok(line) if line.is_empty() => break true,
                        Ok(line) => remaining = remaining.checked_sub(line.len() + 1).ok_or(Error::TooBig)?,
                        Err(Error::BadAnswer) => break false,
                        Err(error) => return Err(error),
                    }
                };
                break;
            }
            reader.copy(Some(size), &mut body)?;
            if !reader.line()?.is_empty() {
                return Err(Error::BadAnswer);
            }
        }
    } else {
        let len = match response.header("content-length") {
            Some(len) => Some(len.parse().map_err(|_| Error::BadAnswer)?),
            None => None,
        };
        has_end = len.is_some();
        reader.copy(len, &mut body)?;
    }
    response.body = body;
    Ok((response, stays && has_end && reader.at == reader.data.len()))
}

/// O nome de um site como a rede o conhece: só com letras simples. `olá.pt` passa a
/// `xn--ol-nia.pt`. Nada, se não for um nome.
pub fn plain_name(name: &str) -> Option<String> {
    let mut out = String::new();
    for (at, part) in name.split('.').enumerate() {
        if at > 0 {
            out.push('.');
        }
        let part = part.to_lowercase();
        if part.is_ascii() {
            out.push_str(&part);
        } else if part.chars().all(|letter| letter.is_alphanumeric() || letter == '-') {
            out.push_str("xn--");
            punycode(&part, &mut out)?;
        } else {
            return None;
        }
    }
    let is_good = !out.is_empty() && out.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte));
    is_good.then_some(out)
}

/// As letras simples primeiro, e depois quais são as outras e onde entram (RFC 3492).
fn punycode(name: &str, out: &mut String) -> Option<()> {
    let letters: Vec<u32> = name.chars().map(u32::from).collect();
    let plain = name.chars().filter(char::is_ascii).inspect(|letter| out.push(*letter)).count() as u32;
    if plain > 0 {
        out.push('-');
    }
    let (mut code, mut delta, mut bias, mut done) = (128u32, 0u32, 72u32, plain);
    while (done as usize) < letters.len() {
        let next = letters.iter().copied().filter(|letter| *letter >= code).min()?;
        delta = delta.checked_add((next - code).checked_mul(done + 1)?)?;
        code = next;
        for letter in &letters {
            if *letter < code {
                delta = delta.checked_add(1)?;
            }
            if *letter != code {
                continue;
            }
            let (mut rest, mut place) = (delta, 36);
            loop {
                let limit = if place <= bias { 1 } else { (place - bias).min(26) };
                let digit = if rest < limit { rest } else { limit + (rest - limit) % (36 - limit) };
                out.push(char::from(if digit < 26 { b'a' + digit as u8 } else { b'0' + (digit - 26) as u8 }));
                if rest < limit {
                    break;
                }
                rest = (rest - limit) / (36 - limit);
                place += 36;
            }
            // Quanto se deve esperar da próxima, pelo que esta foi.
            delta = if done == plain { delta / 700 } else { delta / 2 };
            delta += delta / (done + 1);
            let mut turns = 0;
            while delta > 455 {
                delta /= 35;
                turns += 36;
            }
            bias = turns + 36 * delta / (delta + 38);
            delta = 0;
            done += 1;
        }
        delta += 1;
        code += 1;
    }
    Some(())
}
