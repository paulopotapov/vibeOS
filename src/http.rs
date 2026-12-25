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
        if host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte)) {
            return None;
        }
        let mut clean = String::from(if path.starts_with('/') { "" } else { "/" });
        for byte in path.bytes() {
            // O que não pode ir como está vai pelo número: %20 é um espaço.
            if byte.is_ascii_graphic() {
                clean.push(byte.into());
            } else {
                clean.push_str(&alloc::format!("%{byte:02X}"));
            }
        }
        Some(Self { secure, host: host.to_ascii_lowercase(), port, path: clean })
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
    /// Zero é o fim.
    fn read(&mut self, data: &mut [u8]) -> Result<usize, Self::Error>;
    fn write(&mut self, data: &[u8]) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    BadUrl,
    /// O servidor respondeu algo que não se percebe.
    BadAnswer,
    TooBig,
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
    /// De que site é, e se também vale para o que está por baixo dele.
    host: String,
    below: bool,
    path: String,
    secure: bool,
    name: String,
    value: String,
}

const MAX_COOKIES: usize = 300;

impl Cookies {
    /// Guarda uma linha `Set-Cookie`.
    fn learn(&mut self, url: &Url, line: &str) {
        let mut parts = line.split(';').map(str::trim);
        let Some((name, value)) = parts.next().and_then(|part| part.split_once('=')) else { return };
        let folder = url.path.split('?').next().and_then(|path| path.rsplit_once('/')).map_or("", |(folder, _)| folder);
        let mut cookie = Cookie {
            host: url.host.clone(),
            below: false,
            path: if folder.is_empty() { String::from("/") } else { folder.to_string() },
            secure: false,
            name: name.trim().to_string(),
            value: value.trim().to_string(),
        };
        let mut gone = false;
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            match &key.trim().to_ascii_lowercase()[..] {
                "domain" => {
                    let domain = value.trim().trim_start_matches('.').to_ascii_lowercase();
                    // Um site só fala por si e pelos vizinhos da mesma casa.
                    if !is_below(&url.host, &domain) || !domain.contains('.') {
                        return;
                    }
                    (cookie.host, cookie.below) = (domain, true);
                }
                "path" if value.starts_with('/') => cookie.path = value.to_string(),
                "secure" => cookie.secure = true,
                "max-age" => gone = value.trim().parse::<i64>().is_ok_and(|age| age <= 0),
                _ => {}
            }
        }
        if cookie.secure && !url.secure || cookie.name.len() + cookie.value.len() > 4096 {
            return;
        }
        self.0.retain(|old| (&old.name, &old.host, &old.path) != (&cookie.name, &cookie.host, &cookie.path));
        if !gone {
            if self.0.len() == MAX_COOKIES {
                self.0.remove(0);
            }
            self.0.push(cookie);
        }
    }

    /// O que se manda a este site.
    fn header(&self, url: &Url) -> String {
        let path = url.path.split('?').next().unwrap_or("/");
        let good = |cookie: &&Cookie| {
            let inside = path.strip_prefix(&cookie.path[..]).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || cookie.path.ends_with('/'));
            let here = if cookie.below { is_below(&url.host, &cookie.host) } else { url.host == cookie.host };
            here && inside && (url.secure || !cookie.secure)
        };
        let all: Vec<String> = self.0.iter().filter(good).map(|cookie| alloc::format!("{}={}", cookie.name, cookie.value)).collect();
        if all.is_empty() { String::new() } else { alloc::format!("Cookie: {}\r\n", all.join("; ")) }
    }
}

fn is_below(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Pede uma página e segue para onde ela mandar. Devolve também onde foi parar.
pub fn get<S: Stream>(url: &str, open: impl FnMut(&Url) -> Result<S, S::Error>) -> Result<(Url, Response), Error<S::Error>> {
    send(Url::parse(url).ok_or(Error::BadUrl)?, None, &mut Cookies::default(), open)
}

/// Igual, mas também pode mandar um formulário e lembra-se do que os sites pedem.
pub fn send<S: Stream>(
    mut url: Url, mut form: Option<&str>, cookies: &mut Cookies, mut open: impl FnMut(&Url) -> Result<S, S::Error>,
) -> Result<(Url, Response), Error<S::Error>> {
    for _ in 0..10 {
        let mut stream = open(&url).map_err(Error::Network)?;
        let usual = url.port == if url.secure { 443 } else { 80 };
        let port = if usual { String::new() } else { alloc::format!(":{}", url.port) };
        let (method, body) = match form {
            None => ("GET", String::new()),
            Some(form) => {
                ("POST", alloc::format!("Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form}", form.len()))
            }
        };
        let end = if form.is_some() { "" } else { "\r\n" };
        let request = alloc::format!(
            "{method} {} HTTP/1.1\r\nHost: {}{port}\r\nUser-Agent: Mozilla/5.0 (vibeOS)\r\n\
             Accept: text/html, text/plain, image/png, image/jpeg, image/gif, */*;q=0.1\r\nAccept-Language: pt-PT, pt, en\r\n{}Connection: close\r\n{end}{body}",
            url.path,
            url.host,
            cookies.header(&url),
        );
        stream.write(request.as_bytes()).map_err(Error::Network)?;
        let response = read_response(&mut stream)?;
        for (_, line) in response.headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie")) {
            cookies.learn(&url, line);
        }
        match (response.status, response.header("location")) {
            (301 | 302 | 303 | 307 | 308, Some(link)) => {
                url = url.join(link).ok_or(Error::BadUrl)?;
                // Só o 307 e o 308 querem o formulário outra vez.
                if response.status <= 303 {
                    form = None;
                }
            }
            _ => return Ok((url, response)),
        }
    }
    Err(Error::Lost)
}

/// Lê aos bocados e guarda o que ainda não se usou.
struct Reader<'a, S> {
    stream: &'a mut S,
    data: Vec<u8>,
    at: usize,
}

impl<S: Stream> Reader<'_, S> {
    /// Falso se já não vier mais nada.
    fn more(&mut self) -> Result<bool, Error<S::Error>> {
        if self.at > 64 << 10 {
            self.data.drain(..self.at);
            self.at = 0;
        }
        let mut buffer = [0; 4096];
        let count = self.stream.read(&mut buffer).map_err(Error::Network)?;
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

pub fn read_response<S: Stream>(stream: &mut S) -> Result<Response, Error<S::Error>> {
    let mut reader = Reader { stream, data: Vec::new(), at: 0 };
    let mut response = Response::default();
    loop {
        let first = reader.line()?;
        let mut words = first.split_whitespace();
        let good = words.next().is_some_and(|version| version.starts_with("HTTP/1."));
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
    }
    if matches!(response.status, 204 | 304) {
        return Ok(response);
    }
    let mut body = Vec::new();
    if response.header("transfer-encoding").is_some_and(|kind| kind.to_ascii_lowercase().contains("chunked")) {
        loop {
            let line = reader.line()?;
            let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| Error::BadAnswer)?;
            if size == 0 {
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
        reader.copy(len, &mut body)?;
    }
    response.body = body;
    Ok(response)
}
