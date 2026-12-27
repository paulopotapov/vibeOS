//! A rede do kernel: uma tarefa trata da placa, e as outras pedem-lhe coisas e
//! esperam pela resposta.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::arch::IrqGuard;
use crate::http::{self, Response, Stream, Url};
use crate::net::wire::Ip;
use crate::net::{self, Address, Error, Net};
use crate::nic::Nic;
use crate::scheduler::{self, Id};
use crate::sync::Mutex;
use crate::tls::x509::{self, Doubt, Root};
use crate::tls::{self, Secure};
use crate::{clock, desktop, files, random, settings, virtio};

const CONNECT_MS: u64 = 15_000;
/// Quanto se espera por um servidor que não diz nada.
const SILENCE_MS: u64 = 30_000;
const DNS_CACHE_CAP: usize = 64;
const DNS_CACHE_TTL_MS: u64 = 60_000;

struct Network {
    net: Net,
    nic: Nic,
    /// De que tarefa é cada ligação. Se ela acabar, a ligação também acaba.
    owners: [Option<Id>; net::MAX_CONNECTIONS],
    /// E cada porta onde se atende.
    servers: Vec<(u16, Id)>,
}

static NETWORK: Mutex<Option<Network>> = Mutex::new(None);
/// Nomes já resolvidos: nome em minúsculas, endereço e instante em que expira.
static DNS_CACHE: Mutex<Vec<(String, Ip, u64)>> = Mutex::new(Vec::new());
/// Muda sempre que acontece algo na rede.
static CHANGES: AtomicU32 = AtomicU32::new(0);

fn normalize_host(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

fn cache_get(name: &str, now: u64) -> Option<Ip> {
    let key = normalize_host(name);
    let mut cache = DNS_CACHE.lock();
    cache.retain(|(_, _, expires)| now < *expires);
    cache.iter().find(|(entry, _, _)| *entry == key).map(|(_, ip, _)| *ip)
}

fn cache_put(name: &str, ip: Ip, now: u64) {
    let key = normalize_host(name);
    let expires = now.saturating_add(DNS_CACHE_TTL_MS);
    let mut cache = DNS_CACHE.lock();
    cache.retain(|(entry, _, until)| now < *until && *entry != key);
    if cache.len() >= DNS_CACHE_CAP {
        cache.remove(0);
    }
    cache.push((key, ip, expires));
}

/// Quantos nomes válidos estão em cache.
pub fn dns_cache_len() -> usize {
    let now = clock::milliseconds();
    let mut cache = DNS_CACHE.lock();
    cache.retain(|(_, _, expires)| now < *expires);
    cache.len()
}

/// Esquece todos os nomes em cache.
pub fn clear_dns_cache() {
    DNS_CACHE.lock().clear();
}

/// Chegou algo à placa, ou alguém mandou algo e os prazos podem ter mudado.
static NEWS: AtomicBool = AtomicBool::new(false);

fn tell() {
    let _guard = IrqGuard::new();
    NEWS.store(true, Ordering::Relaxed);
    scheduler::wake(&raw const NEWS as usize);
}

/// Falso se a máquina não tiver placa de rede.
pub fn init() -> bool {
    let Some(nic) = Nic::open(|base| {
        virtio::acknowledge(base);
        tell();
    }) else { return false };
    let mut net = Net::new(nic.mac, clock::random(), clock::milliseconds());
    net.chosen_dns = settings::get("dns").as_deref().and_then(parse_server);
    *NETWORK.lock() = Some(Network { net, nic, owners: [None; net::MAX_CONNECTIONS], servers: Vec::new() });
    scheduler::spawn("rede", serve, 0).is_some()
}

/// "10.0.0.1" ou "10.0.0.1:5353".
fn parse_server(text: &str) -> Option<(Ip, u16)> {
    let (ip, port) = text.split_once(':').unwrap_or((text, "53"));
    Some((net::parse_ip(ip)?, port.parse().ok()?))
}

/// Escolhe quem traduz os nomes. "auto" volta ao que a rede disser.
pub fn set_dns(text: &str) -> bool {
    let chosen = parse_server(text);
    if chosen.is_none() && text != "auto" {
        return false;
    }
    let _ = with(|network, _| {
        network.net.chosen_dns = chosen;
        Ok(())
    });
    clear_dns_cache();
    true
}

impl Network {
    /// Põe na placa tudo o que a rede tem para mandar. Diz se havia algo.
    fn flush(&mut self) -> bool {
        let mut any = false;
        while let Some(frame) = self.net.take() {
            self.nic.send(&frame);
            any = true;
        }
        any
    }

    /// Lê pacotes que já estejam na placa e deixa o cliente DHCP avançar.
    fn poll_dhcp(&mut self, now: u64) {
        let Network { net, nic, .. } = self;
        nic.read(|frame| net.receive(frame, now));
        net.tick(now);
    }

    fn bury_the_dead(&mut self, now: u64) {
        for index in 0..self.owners.len() {
            if self.owners[index].is_some_and(|owner| !scheduler::is_alive(owner)) {
                self.owners[index] = None;
                self.net.drop_connection(index, now);
            }
        }
        for (port, _) in self.servers.extract_if(.., |(_, owner)| !scheduler::is_alive(*owner)) {
            self.net.stop_listening(port, now);
        }
    }
}

extern "C" fn serve(_: usize) {
    loop {
        // Antes de ir ver, para não apagar um aviso que chegue a meio.
        NEWS.swap(false, Ordering::SeqCst);
        let next = {
            let mut network = NETWORK.lock();
            let Some(network) = &mut *network else { return };
            // Cada pacote que chega é um bocadinho de acaso.
            network.net.stir(clock::random());
            let now = clock::milliseconds();
            let Network { net, nic, .. } = network;
            nic.read(|frame| net.receive(frame, now));
            network.bury_the_dead(now);
            let next = network.net.tick(now);
            network.flush();
            // Também é preciso reparar em quem acabou sem se despedir.
            next.min(now + 1_000)
        };
        {
            let _guard = IrqGuard::new();
            CHANGES.fetch_add(1, Ordering::Relaxed);
            scheduler::wake(&raw const CHANGES as usize);
        }
        let _guard = IrqGuard::new();
        let now = clock::milliseconds();
        if next > now && !NEWS.load(Ordering::Relaxed) {
            scheduler::wait_on(&raw const NEWS as usize, Some(scheduler::deadline(next - now)));
        }
    }
}

/// Pede algo à rede e manda logo o que isso der. A tarefa da rede fica a saber, para
/// acertar os prazos dela.
fn with<T>(action: impl FnOnce(&mut Network, u64) -> Result<T, Error>) -> Result<T, Error> {
    let mut network = NETWORK.lock();
    let network = network.as_mut().ok_or(Error::NotReady)?;
    let result = action(network, clock::milliseconds());
    if network.flush() {
        tell();
    }
    result
}

/// Tenta até haver resposta. Desiste passado o tempo ou se quiserem acabar com a
/// tarefa.
fn wait<T>(timeout: u64, mut ready: impl FnMut(&mut Network, u64) -> Option<Result<T, Error>>) -> Result<T, Error> {
    let deadline = scheduler::deadline(timeout);
    let impatience = scheduler::impatience();
    loop {
        let seen = CHANGES.load(Ordering::Acquire);
        if let Some(result) = with(|network, now| Ok(ready(network, now)))? {
            return result;
        }
        if scheduler::is_doomed() || clock::counter() >= deadline {
            return Err(Error::NoAnswer);
        }
        // A janela não avisa quem espera pela rede: vai-se vendo.
        let mut next = deadline;
        if let Some((window, anything)) = impatience {
            if desktop::is_wanted(window, anything) {
                return Err(Error::GaveUp);
            }
            next = deadline.min(scheduler::deadline(30));
        }
        let _guard = IrqGuard::new();
        if CHANGES.load(Ordering::Relaxed) == seen {
            scheduler::wait_on(&raw const CHANGES as usize, Some(next));
        }
    }
}

pub struct Status {
    pub mac: [u8; 6],
    pub address: Option<Address>,
    pub dns: Option<(Ip, u16)>,
    pub received: u64,
    pub sent: u64,
    pub connections: usize,
}

/// `None` se não houver placa.
pub fn status() -> Option<Status> {
    with(|network, _| {
        let net = &network.net;
        Ok(Status {
            mac: net.mac(),
            address: net.address,
            dns: net.chosen_dns.or(net.address.and_then(|address| address.dns)),
            received: net.received,
            sent: net.sent,
            connections: network.owners.iter().flatten().count(),
        })
    })
    .ok()
}

/// Logo a seguir a ligar ou sem endereço, tenta DHCP antes de esperar.
fn wait_address() -> Result<(), Error> {
    let ready = with(|network, now| {
        if network.net.address.is_some() {
            return Ok(true);
        }
        network.poll_dhcp(now);
        Ok(network.net.address.is_some())
    })?;
    if ready {
        return Ok(());
    }
    wait(5_000, |network, _| network.net.address.map(|_| Ok(()))).map_err(|_| Error::NotReady)
}

/// Volta a pedir o endereço ao DHCP e espera pela resposta nova.
pub fn renew() -> Result<Address, Error> {
    with(|network, now| {
        network.net.renew(now);
        Ok(())
    })?;
    wait(CONNECT_MS, |network, _| match network.net.address {
        Some(address) if !network.net.renewing() => Some(Ok(address)),
        _ => None,
    })
}

pub fn resolve(name: &str) -> Result<Ip, Error> {
    if let Some(ip) = net::parse_ip(name) {
        return Ok(ip);
    }
    if let Some(ip) = cache_get(name, clock::milliseconds()) {
        return Ok(ip);
    }
    wait_address()?;
    let id = with(|network, now| Ok(network.net.resolve(name, now)))?;
    let answer = wait(CONNECT_MS, |network, _| network.net.resolved(id));
    let _ = with(|network, _| {
        network.net.forget(id);
        Ok(())
    });
    if let Ok(ip) = answer {
        cache_put(name, ip, clock::milliseconds());
    }
    answer
}

/// Milissegundos de ida e volta.
pub fn ping(to: Ip) -> Result<u64, Error> {
    wait_address()?;
    let id = with(|network, now| network.net.ping(to, 2_000, now))?;
    let answer = wait(5_000, |network, _| network.net.pinged(id));
    let _ = with(|network, _| {
        network.net.forget(id);
        Ok(())
    });
    answer
}

/// Uma ligação a outro computador. Fecha-se sozinha quando a deitam fora ou quando a
/// tarefa que a abriu acaba.
pub struct Connection {
    index: usize,
    /// Quanto se espera para ler. Zero é não esperar.
    patience: u64,
}

impl Connection {
    fn adopt(network: &mut Network, index: usize) -> Self {
        network.owners[index] = Some(scheduler::current_id());
        Self { index, patience: SILENCE_MS }
    }

    pub fn open(name: &str, port: u16) -> Result<Self, Error> {
        let ip = resolve(name)?;
        wait_address()?;
        let connection = with(|network, now| {
            let index = network.net.connect(ip, port, now)?;
            Ok(Self::adopt(network, index))
        })?;
        let index = connection.index;
        wait(CONNECT_MS, |network, _| {
            let tcp = network.net.connection(index)?;
            match tcp.error {
                Some(error) => Some(Err(error.into())),
                None => tcp.is_connected().then_some(Ok(())),
            }
        })?;
        Ok(connection)
    }

    /// Lê o que já tiver chegado; espera se ainda não houver nada. Zero é o fim.
    pub fn read(&mut self, data: &mut [u8]) -> Result<usize, Error> {
        wait(self.patience, |network, now| {
            let Some(tcp) = network.net.connection(self.index) else { return Some(Err(Error::Reset)) };
            let count = tcp.read(data);
            if count > 0 || tcp.is_finished() || data.is_empty() {
                // Se se tinha mandado parar o outro lado, já pode continuar.
                network.net.flush(now);
                return Some(Ok(count));
            }
            tcp.error.map(|error| Err(error.into()))
        })
    }

    /// Com `true`, um `read` sem nada para ler diz logo que não há resposta.
    pub fn set_hurried(&mut self, hurried: bool) {
        self.patience = if hurried { 0 } else { SILENCE_MS };
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        let mut rest = data;
        while !rest.is_empty() {
            let count = wait(SILENCE_MS, |network, now| {
                let Some(tcp) = network.net.connection(self.index) else { return Some(Err(Error::Reset)) };
                if let Some(error) = tcp.error {
                    return Some(Err(error.into()));
                }
                let count = tcp.write(rest);
                network.net.flush(now);
                (count > 0).then_some(Ok(count))
            })?;
            rest = &rest[count..];
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = with(|network, now| {
            network.owners[self.index] = None;
            network.net.drop_connection(self.index, now);
            Ok(())
        });
    }
}

/// Atende quem ligar para uma porta.
pub struct Server(u16);

impl Server {
    pub fn open(port: u16) -> Result<Self, Error> {
        with(|network, now| {
            network.bury_the_dead(now);
            if !network.net.listen(port) {
                return Err(Error::TooMany);
            }
            network.servers.push((port, scheduler::current_id()));
            Ok(Self(port))
        })
    }

    /// Espera no máximo este tempo por alguém.
    pub fn accept(&mut self, timeout: u64) -> Option<Connection> {
        wait(timeout, |network, _| {
            let index = network.net.accept(self.0)?;
            Some(Ok(Connection::adopt(network, index)))
        })
        .ok()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = with(|network, now| {
            network.servers.retain(|(port, _)| *port != self.0);
            network.net.stop_listening(self.0, now);
            Ok(())
        });
    }
}

impl Stream for Connection {
    fn now_ms() -> u64 { clock::milliseconds() }

    type Error = Error;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, Error> {
        Connection::read(self, data)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        Connection::write(self, data)
    }

    fn is_pending(error: &Error) -> bool {
        *error == Error::NoAnswer
    }
}

/// Uma ligação a um servidor, às claras ou cifrada.
pub enum Line {
    Open(Connection),
    Secure(Box<Secure<Connection>>),
    /// Ainda se está a ligar: cada pedido que lhe fazem dá mais um passo, sem esperar.
    Dialing(Box<Dialing>),
}

pub struct Dialing {
    host: String,
    port: u16,
    secrets: Option<[u8; 96]>,
    /// Até quando se espera pelo nome e pela ligação.
    deadline: u64,
    hurried: bool,
    stage: Stage,
}

enum Stage {
    Naming(Option<u32>),
    Connecting(Connection),
    Shaking(Box<Secure<Connection>>, Trust),
    Over(Error),
}

/// Os certificados que a pessoa juntou, e as listas dos que já não valem.
struct Trust {
    extra: Vec<Vec<u8>>,
    crls: Vec<Vec<u8>>,
}

impl Trust {
    fn read() -> Result<Self, Error> {
        let (extra, crls) = files::with(|fs| {
            let mut extra = Vec::new();
            let mut crls = Vec::new();
            let entries = match fs.list(CERTIFICATES) {
                Ok(entries) => entries,
                Err(crate::fs::Error::NotFound) => return Ok((extra, crls)),
                Err(error) => return Err(error),
            };
            let mut budget = 4 << 20;
            for entry in entries {
                let path = alloc::format!("{CERTIFICATES}/{}", entry.name);
                if entry.name.to_ascii_lowercase().ends_with(".crl") {
                    if crls.len() >= 32 || entry.node.size > budget {
                        return Err(crate::fs::Error::TooBig);
                    }
                    budget -= entry.node.size;
                    crls.push(fs.read(&path)?);
                } else if let Ok(data) = fs.read(&path) {
                    extra.push(data);
                }
            }
            Ok((extra, crls))
        }).map_err(|_| Error::Untrusted)?;
        Ok(Self { extra: extra.into_iter().map(x509::from_text).collect(), crls })
    }

    fn roots(&self) -> Vec<Root<'_>> {
        let mut roots = x509::read_roots(include_bytes!("tls/roots.bin"));
        roots.extend(self.extra.iter().filter_map(|data| Root::from_certificate(data)));
        roots
    }
}

fn secrets() -> Result<[u8; 96], Error> {
    let mut secrets = [0; 96];
    if !random::fill(&mut secrets) {
        return Err(Error::NoSecrets);
    }
    Ok(secrets)
}

/// Quem quiser confiar em mais alguém põe aqui o certificado.
const CERTIFICATES: &str = "/certificados";

impl Line {
    pub fn open(host: &str, port: u16, secure: bool) -> Result<Self, Error> {
        if !secure {
            return Connection::open(host, port).map(Self::Open);
        }
        let secrets = secrets()?;
        let connection = Connection::open(host, port)?;
        let trust = Trust::read()?;
        let line = Secure::open(connection, host, &trust.roots(), &trust.crls, clock::date(), &secrets).map_err(secure_error)?;
        Ok(Self::Secure(Box::new(line)))
    }

    /// Começa a ligar e volta logo. Enquanto não estiver feita, ler e escrever dizem `NoAnswer`.
    pub fn start(host: &str, port: u16, secure: bool) -> Result<Self, Error> {
        let secrets = if secure { Some(secrets()?) } else { None };
        let deadline = scheduler::deadline(CONNECT_MS);
        Ok(Self::Dialing(Box::new(Dialing { host: String::from(host), port, secrets, deadline, hurried: false, stage: Stage::Naming(None) })))
    }

    /// Dá mais um passo na ligação. `NoAnswer` enquanto faltar alguma coisa.
    fn advance(&mut self) -> Result<(), Error> {
        let Line::Dialing(dialing) = self else { return Ok(()) };
        match dialing.advance() {
            Ok(Some(mut line)) => {
                line.set_hurried(dialing.hurried);
                *self = line;
                Ok(())
            }
            Ok(None) => Err(Error::NoAnswer),
            Err(error) => {
                dialing.stage = Stage::Over(error);
                Err(error)
            }
        }
    }
}

impl Dialing {
    /// A ligação, quando estiver feita. Cada passo deixa o estado pronto para o seguinte.
    fn advance(&mut self) -> Result<Option<Line>, Error> {
        if !matches!(self.stage, Stage::Shaking(..)) && clock::counter() >= self.deadline {
            return Err(Error::NoAnswer);
        }
        loop {
            match &mut self.stage {
                Stage::Over(error) => return Err(*error),
                Stage::Naming(asked) => {
                    let asked = *asked;
                    let mut queried = false;
                    let found = match net::parse_ip(&self.host) {
                        Some(ip) => Some(Ok(ip)),
                        None => match asked.is_none().then(|| cache_get(&self.host, clock::milliseconds())).flatten() {
                            Some(ip) => Some(Ok(ip)),
                            None => {
                                queried = true;
                                with(|network, now| {
                                    if network.net.address.is_none() {
                                        network.poll_dhcp(now);
                                        if network.net.address.is_none() {
                                            return Ok((None, asked));
                                        }
                                    }
                                    let id = asked.unwrap_or_else(|| network.net.resolve(&self.host, now));
                                    let found = network.net.resolved(id);
                                    if found.is_some() {
                                        network.net.forget(id);
                                    }
                                    Ok((found, found.is_none().then_some(id)))
                                }).map(|(found, asked)| {
                                    self.stage = Stage::Naming(asked);
                                    found
                                })?
                            }
                        },
                    };
                    let Some(ip) = found else { return Ok(None) };
                    let ip = ip?;
                    if queried {
                        cache_put(&self.host, ip, clock::milliseconds());
                    }
                    let connection = with(|network, now| {
                        if network.net.address.is_none() {
                            network.poll_dhcp(now);
                            if network.net.address.is_none() {
                                return Ok(None);
                            }
                        }
                        let index = network.net.connect(ip, self.port, now)?;
                        Ok(Some(Connection::adopt(network, index)))
                    })?;
                    let Some(connection) = connection else { return Ok(None) };
                    self.stage = Stage::Connecting(connection);
                }
                Stage::Connecting(connection) => {
                    let index = connection.index;
                    let connected = with(|network, _| {
                        let tcp = network.net.connection(index).ok_or(Error::Reset)?;
                        match tcp.error {
                            Some(error) => Err(error.into()),
                            None => Ok(tcp.is_connected()),
                        }
                    })?;
                    if !connected {
                        return Ok(None);
                    }
                    let Stage::Connecting(mut connection) = core::mem::replace(&mut self.stage, Stage::Over(Error::Reset)) else { return Err(Error::Reset) };
                    let Some(secrets) = self.secrets else { return Ok(Some(Line::Open(connection))) };
                    connection.set_hurried(true);
                    let line = Secure::start(connection, &self.host, &secrets).map_err(secure_error)?;
                    self.stage = Stage::Shaking(Box::new(line), Trust::read()?);
                }
                Stage::Shaking(line, trust) => {
                    match line.advance(&self.host, &trust.roots(), &trust.crls, clock::date()).map_err(secure_error) {
                        Ok(false) => continue,
                        Ok(true) => {}
                        Err(Error::NoAnswer) => return Ok(None),
                        Err(error) => return Err(error),
                    }
                    let Stage::Shaking(line, _) = core::mem::replace(&mut self.stage, Stage::Over(Error::Reset)) else { return Err(Error::Reset) };
                    return Ok(Some(Line::Secure(line)));
                }
            }
        }
    }
}

impl Drop for Dialing {
    fn drop(&mut self) {
        if let Stage::Naming(Some(id)) = self.stage {
            let _ = with(|network, _| {
                network.net.forget(id);
                Ok(())
            });
        }
    }
}

fn secure_error(error: tls::Error<Error>) -> Error {
    match error {
        tls::Error::Stream(error) => error,
        tls::Error::NoAgreement => Error::NotSecure,
        tls::Error::Broken => Error::Damaged,
        tls::Error::Cut => Error::Reset,
        tls::Error::Certificate(Doubt::Untrusted) => Error::Untrusted,
        tls::Error::Certificate(Doubt::WrongName) => Error::WrongName,
        tls::Error::Certificate(Doubt::Expired) => Error::Expired,
    }
}

impl Line {
    pub fn set_hurried(&mut self, hurried: bool) {
        match self {
            Line::Open(connection) => connection.set_hurried(hurried),
            Line::Secure(line) => line.stream().set_hurried(hurried),
            Line::Dialing(dialing) => dialing.hurried = hurried,
        }
    }
}

impl Stream for Line {
    fn now_ms() -> u64 { clock::milliseconds() }

    type Error = Error;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, Error> {
        self.advance()?;
        match self {
            Line::Open(connection) => connection.read(data),
            Line::Secure(line) => line.read(data).map_err(secure_error),
            Line::Dialing(_) => Err(Error::NoAnswer),
        }
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        self.advance()?;
        match self {
            Line::Open(connection) => connection.write(data),
            Line::Secure(line) => line.write(data).map_err(secure_error),
            Line::Dialing(_) => Err(Error::NoAnswer),
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Line::Secure(line) = self {
            line.say_goodbye();
        }
    }
}

fn http_error(error: http::Error<Error>) -> String {
    String::from(match error {
        http::Error::BadUrl => "esse endereco nao esta bem escrito",
        http::Error::BadAnswer => "o servidor respondeu algo que nao se percebe",
        http::Error::Timeout => "O servidor demorou demasiado.",
        http::Error::UnsafeRedirect => "O redirecionamento foi bloqueado por segurança.",
        http::Error::TooBig => "a pagina e grande demais",
        http::Error::Lost => "a pagina anda as voltas de um sitio para outro",
        http::Error::Network(error) => explain(error),
    })
}

/// Vai buscar uma página. Se correr mal, diz porquê.
pub fn fetch(url: &str) -> Result<(Url, Response), String> {
    http::get(url, |url| Line::open(&url.host, url.port, url.secure)).map_err(http_error)
}

/// Faz um pedido HTTP já montado (método, cabeçalhos e corpo), sem guardar sessão.
pub fn fetch_request(request: http::Request<'_>, url: &str) -> Result<(Url, Response), String> {
    let url = Url::parse(url).ok_or_else(|| String::from("esse endereco nao esta bem escrito"))?;
    let mut session = http::Session::<Line>::new(0);
    request.send(url, &mut session, |url, _| Line::open(&url.host, url.port, url.secure)).map_err(http_error)
}

pub fn explain(error: Error) -> &'static str {
    match error {
        Error::NotReady => "ainda nao ha rede",
        Error::NoSuchName => "esse nome nao existe",
        Error::NoAnswer => "nao respondeu",
        Error::GaveUp => "desistiu-se de esperar",
        Error::TooMany => "ha ligacoes a mais, ou a porta ja esta a uso",
        Error::Refused => "ninguem atende nessa porta",
        Error::NotSecure => "esse site nao sabe a mesma forma de cifrar que o vibeOS",
        Error::NoSecrets => "esta maquina nao tem de onde tirar numeros secretos, e sem isso nao ha https",
        Error::Damaged => "algo estragou a ligacao segura",
        Error::Untrusted => "ninguem de confianca garante que o site e mesmo esse",
        Error::WrongName => "quem respondeu foi outro site",
        Error::Expired => "o certificado do site esta fora do prazo, ou o relogio esta errado",
        Error::Reset => "o outro lado cortou a ligacao",
    }
}

pub fn show_ip(ip: Ip) -> String {
    alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}
