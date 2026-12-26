//! A pasta partilhada com o computador onde a VM corre, e as cópias de um lado para o
//! outro. Os programas não lhe chegam: só o terminal e os Ficheiros.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::arch::IrqGuard;
use crate::fs::{self, Kind as FileKind};
use crate::sync::Mutex;
use crate::virtio::{self, Device, Kind, Part, Queue};
use crate::{files, memory, scheduler};

mod ninep;
use ninep::{Client, Wire};
pub use ninep::{Error, Item};

/// Páginas para os pedidos e outras tantas para as respostas.
const PAGES: usize = 32;
const PAGE: usize = 4096;
const PATIENCE_MS: u64 = 20_000;
/// O maior ficheiro que se copia, e quantas pastas pode haver dentro de pastas.
const MAX_FILE: usize = 32 << 20;
const MAX_DEPTH: usize = 12;

struct Card {
    device: Device,
    queue: Queue,
    /// Onde se escrevem os pedidos. As respostas ficam a seguir. São sempre estas páginas:
    /// a placa pode mexer-lhes mesmo depois de deixarmos de esperar.
    buffer: usize,
    /// Um pedido ficou sem resposta: já não se sabe de qual é a próxima.
    lost: bool,
}

impl Wire for Card {
    fn room(&self) -> usize {
        PAGES * PAGE
    }

    fn exchange(&mut self, request: &[u8]) -> Option<Vec<u8>> {
        if self.lost || request.len() > self.room() {
            return None;
        }
        let answer = self.buffer + self.room();
        unsafe { core::ptr::copy_nonoverlapping(request.as_ptr(), self.buffer as *mut u8, request.len()) };
        self.queue.submit(&[Part::Send { address: self.buffer, len: request.len() }, Part::Receive { address: answer, len: self.room() }])?;
        self.queue.notify();
        let deadline = scheduler::deadline(PATIENCE_MS);
        let len = loop {
            let _guard = IrqGuard::new();
            if let Some((_, len)) = self.queue.finished() {
                break len.min(self.room());
            }
            if !self.device.wait(Some(deadline)) {
                self.lost = true;
                return None;
            }
        };
        Some(unsafe { core::slice::from_raw_parts(answer as *const u8, len) }.to_vec())
    }
}

static SHARE: Mutex<Option<Client<Card>>> = Mutex::new(None);

/// Falso se a VM não tiver nenhuma pasta partilhada.
pub fn init() -> bool {
    let client = connect();
    let found = client.is_some();
    *SHARE.lock() = client;
    found
}

fn connect() -> Option<Client<Card>> {
    let device = *virtio::find(Kind::Share).first()?;
    device.negotiate(0)?;
    let queue = Queue::new(device, 0, 8)?;
    let buffer = memory::zeroed_pages(2 * PAGES)?.as_ptr() as usize;
    device.start();
    Client::open(Card { device, queue, buffer, lost: false }).ok()
}

pub fn is_open() -> bool {
    SHARE.lock().is_some()
}

fn with<T>(action: impl FnOnce(&mut Client<Card>) -> ninep::Result<T>) -> Result<T, &'static str> {
    let mut share = SHARE.lock();
    let client = share.as_mut().ok_or("nao ha nenhuma pasta partilhada")?;
    action(client).map_err(explain)
}

fn explain(error: Error) -> &'static str {
    match error {
        Error::NotFound => "nao existe",
        Error::AlreadyExists => "ja existe",
        Error::NotDirectory => "nao e uma pasta",
        Error::IsDirectory => "e uma pasta",
        Error::NoRoom => "nao cabe no computador",
        Error::TooBig => "e grande demais",
        Error::BadName => "nome invalido",
        Error::Refused => "o computador nao deixa",
        Error::Broken => "o computador deixou de responder",
    }
}

pub fn list(path: &str) -> Result<Vec<Item>, &'static str> {
    with(|share| share.list(path))
}

/// Copia um ficheiro ou uma pasta inteira da partilha para `to`. Devolve quantos ficheiros
/// foram. Se já cá houver algo com esse nome, guarda-se antes uma versão.
pub fn bring(from: &str, to: &str) -> Result<usize, &'static str> {
    files::with(|fs| match fs.stat(to) {
        Ok(_) => fs.ensure_version(&format!("antes de trazer {}", last_name(from))),
        Err(_) => Ok(()),
    })
    .map_err(files::explain)?;
    bring_part(from, to, 0)
}

fn bring_part(from: &str, to: &str, depth: usize) -> Result<usize, &'static str> {
    if depth > MAX_DEPTH {
        return Err("ha pastas dentro de pastas a mais");
    }
    if !with(|share| share.stat(from))?.is_directory {
        let data = with(|share| share.read(from, MAX_FILE))?;
        files::with(|fs| fs.write(to, &data)).map_err(files::explain)?;
        return Ok(1);
    }
    make_directory(to)?;
    let items = list(from)?;
    items.iter().try_fold(0, |count, item| Ok(count + bring_part(&format!("{from}/{}", item.name), &format!("{to}/{}", item.name), depth + 1)?))
}

/// Uma pasta que já exista serve.
fn make_directory(path: &str) -> Result<(), &'static str> {
    files::with(|fs| match fs.stat(path) {
        Ok(node) if node.kind == FileKind::Directory => Ok(()),
        Ok(_) => Err(fs::Error::NotDirectory),
        Err(fs::Error::NotFound) => fs.make_directory(path),
        Err(error) => Err(error),
    })
    .map_err(files::explain)
}

/// O contrário: do vibeOS para a partilha. O que lá houver com o mesmo nome só se troca se
/// `replace`, porque do lado de lá não há versões para onde voltar.
pub fn send(from: &str, to: &str, replace: bool) -> Result<usize, &'static str> {
    send_part(from, to, replace, 0)
}

fn send_part(from: &str, to: &str, replace: bool, depth: usize) -> Result<usize, &'static str> {
    if depth > MAX_DEPTH {
        return Err("ha pastas dentro de pastas a mais");
    }
    let node = files::with(|fs| fs.stat(from)).map_err(files::explain)?;
    if node.kind == FileKind::File {
        if node.size > MAX_FILE as u64 {
            return Err(explain(Error::TooBig));
        }
        let data = files::with(|fs| fs.read(from)).map_err(files::explain)?;
        with(|share| share.write(to, &data, replace))?;
        return Ok(1);
    }
    with(|share| match share.make_directory(to) {
        Err(Error::AlreadyExists) if replace && share.stat(to)?.is_directory => Ok(()),
        result => result,
    })?;
    let entries = files::with(|fs| fs.list(from)).map_err(files::explain)?;
    entries.iter().try_fold(0, |count, entry| Ok(count + send_part(&format!("{from}/{}", entry.name), &format!("{to}/{}", entry.name), replace, depth + 1)?))
}

/// O último nome de um caminho.
pub fn last_name(path: &str) -> String {
    fs::split(path).last().map_or_else(String::new, |name| String::from(*name))
}
