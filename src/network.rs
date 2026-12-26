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

struct Network {
    net: Net,
    nic: Nic,
    /// De que tarefa é cada ligação. Se ela acabar, a ligação também acaba.
    owners: [Option<Id>; net::MAX_CONNECTIONS],
    /// E cada porta onde se atende.
    servers: Vec<(u16, Id)>,
}

static NETWORK: Mutex<Option<Network>> = Mutex::new(None);
/// Muda sempre que acontece algo na rede.
static CHANGES: AtomicU32 = AtomicU32::new(0);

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

/// Logo a seguir a ligar ainda não há endereço: espera-se um bocadinho por ele.
fn wait_address() -> Result<(), Error> {
    wait(5_000, |network, _| network.net.address.map(|_| Ok(()))).map_err(|_| Error::NotReady)
}

pub fn resolve(name: &str) -> Result<Ip, Error> {
    if let Some(ip) = net::parse_ip(name) {
        return Ok(ip);
    }
    wait_address()?;
    let id = with(|network, now| Ok(network.net.resolve(name, now)))?;
    let answer = wait(CONNECT_MS, |network, _| network.net.resolved(id));
    let _ = with(|network, _| {
        network.net.forget(id);
        Ok(())
    });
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
        with(|network, _| {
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
}

/// Quem quiser confiar em mais alguém põe aqui o certificado.
const CERTIFICATES: &str = "/certificados";

impl Line {
    pub fn open(host: &str, port: u16, secure: bool) -> Result<Self, Error> {
        if !secure {
            return Connection::open(host, port).map(Self::Open);
        }
        let mut secrets = [0; 96];
        if !random::fill(&mut secrets) {
            return Err(Error::NoSecrets);
        }
        let connection = Connection::open(host, port)?;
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
        let extra: Vec<Vec<u8>> = extra.into_iter().map(x509::from_text).collect();
        let mut roots = x509::read_roots(include_bytes!("tls/roots.bin"));
        roots.extend(extra.iter().filter_map(|data| Root::from_certificate(data)));
        let line = Secure::open(connection, host, &roots, &crls, clock::date(), &secrets).map_err(secure_error)?;
        Ok(Self::Secure(Box::new(line)))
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
        }
    }
}

impl Stream for Line {
    fn now_ms() -> u64 { clock::milliseconds() }

    type Error = Error;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, Error> {
        match self {
            Line::Open(connection) => connection.read(data),
            Line::Secure(line) => line.read(data).map_err(secure_error),
        }
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        match self {
            Line::Open(connection) => connection.write(data),
            Line::Secure(line) => line.write(data).map_err(secure_error),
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

/// Vai buscar uma página. Se correr mal, diz porquê.
pub fn fetch(url: &str) -> Result<(Url, Response), String> {
    http::get(url, |url| Line::open(&url.host, url.port, url.secure)).map_err(|error| {
        String::from(match error {
            http::Error::BadUrl => "esse endereco nao esta bem escrito",
            http::Error::BadAnswer => "o servidor respondeu algo que nao se percebe",
            http::Error::Timeout => "O servidor demorou demasiado.",
            http::Error::UnsafeRedirect => "O redirecionamento foi bloqueado por segurança.",
            http::Error::TooBig => "a pagina e grande demais",
            http::Error::Lost => "a pagina anda as voltas de um sitio para outro",
            http::Error::Network(error) => explain(error),
        })
    })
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
