//! 9P2000.L, o protocolo com que a QEMU mostra uma pasta do computador: perguntas e
//! respostas curtas, cada uma com o tamanho, o tipo e um número. Cada ficheiro em uso tem
//! um número à nossa escolha.

use alloc::string::String;
use alloc::vec::Vec;

const VERSION: u8 = 100;
const ATTACH: u8 = 104;
const OPEN: u8 = 12;
const CREATE: u8 = 14;
const ATTRIBUTES: u8 = 24;
const LIST: u8 = 40;
const MAKE_DIRECTORY: u8 = 72;
const WALK: u8 = 110;
const READ: u8 = 116;
const WRITE: u8 = 118;
const FORGET: u8 = 120;
const ERROR: u8 = 7;

/// Os números dos ficheiros que se usam: a pasta partilhada, o de agora, e nenhum.
const ROOT: u32 = 0;
const FILE: u32 = 1;
const NOBODY: u32 = u32::MAX;

/// O que cada mensagem gasta sem ser dados: tamanho, tipo, número, e o que mais houver.
const OVERHEAD: usize = 24;
const HEADER: usize = 7;
const DIRECTORY: u8 = 0x80;
const SHORTCUT: u8 = 0x02;
const NEW_FILE: u32 = 0o644;
const NEW_DIRECTORY: u32 = 0o755;
// Como se abre: só para ler, ou para escrever e deitar fora o que lá estava ou não.
const READ_ONLY: u32 = 0;
const WRITE_ONLY: u32 = 1;
const ONLY_IF_NEW: u32 = 0o200;
const EMPTY_FIRST: u32 = 0o1000;

const NOT_FOUND: u32 = 2;
const EXISTS: u32 = 17;
const NOT_DIRECTORY: u32 = 20;
const IS_DIRECTORY: u32 = 21;
const NO_ROOM: u32 = 28;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    NotFound,
    AlreadyExists,
    NotDirectory,
    IsDirectory,
    NoRoom,
    TooBig,
    BadName,
    /// O computador não deixa.
    Refused,
    /// A resposta não faz sentido, ou não veio.
    Broken,
}

pub type Result<T> = core::result::Result<T, Error>;

/// Quem leva uma mensagem e traz a resposta.
pub trait Wire {
    /// A maior mensagem que se pode levar ou trazer.
    fn room(&self) -> usize;
    fn exchange(&mut self, request: &[u8]) -> Option<Vec<u8>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
    /// Segundos desde 1970.
    pub modified: u64,
}

pub struct Client<W> {
    wire: W,
    /// Bytes de dados por mensagem.
    piece: usize,
}

struct Message(Vec<u8>);

impl Message {
    fn new(kind: u8, tag: u16) -> Self {
        let mut bytes = Vec::from([0; 4]);
        bytes.push(kind);
        bytes.extend(tag.to_le_bytes());
        Self(bytes)
    }

    fn small(mut self, value: u16) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    fn number(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    fn big(mut self, value: u64) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    fn text(self, text: &str) -> Self {
        let mut with_len = self.small(text.len() as u16);
        with_len.0.extend(text.as_bytes());
        with_len
    }
}

/// Lê uma resposta aos bocados.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (now, later) = self.0.split_at_checked(count).ok_or(Error::Broken)?;
        self.0 = later;
        Ok(now)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn small(&mut self) -> Result<u16> {
        Ok(self.take(2)?.iter().rev().fold(0, |all, byte| all << 8 | u16::from(*byte)))
    }

    fn number(&mut self) -> Result<u32> {
        Ok(self.take(4)?.iter().rev().fold(0, |all, byte| all << 8 | u32::from(*byte)))
    }

    fn big(&mut self) -> Result<u64> {
        Ok(self.take(8)?.iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte)))
    }
}

/// Os nomes de um caminho. Não se pode subir para fora da pasta partilhada.
fn split(path: &str) -> Result<Vec<&str>> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    if parts.iter().any(|part| *part == ".." || part.len() > 255 || part.contains('\0')) || parts.len() > 16 {
        return Err(Error::BadName);
    }
    Ok(parts)
}

impl<W: Wire> Client<W> {
    /// Combina a versão e entra na pasta partilhada.
    pub fn open(wire: W) -> Result<Self> {
        let wanted = wire.room();
        let mut client = Self { wire, piece: 0 };
        // Este primeiro pedido é o único sem número.
        let answer = client.ask(Message::new(VERSION, u16::MAX).number(wanted as u32).text("9P2000.L"))?;
        let mut reader = Reader(&answer);
        let room = (reader.number()? as usize).min(wanted);
        let len = reader.small()?;
        if reader.take(len.into())? != b"9P2000.L" || room < 512 {
            return Err(Error::Broken);
        }
        client.piece = room - OVERHEAD;
        client.ask(Message::new(ATTACH, 0).number(ROOT).number(NOBODY).text("vibeOS").text("").number(0))?;
        Ok(client)
    }

    /// Manda um pedido e devolve o que vem na resposta, já sem o cabeçalho.
    fn ask(&mut self, message: Message) -> Result<Vec<u8>> {
        let mut bytes = message.0;
        let len = bytes.len() as u32;
        bytes[..4].copy_from_slice(&len.to_le_bytes());
        let mut answer = self.wire.exchange(&bytes).ok_or(Error::Broken)?;
        let mut reader = Reader(&answer);
        let (size, kind, tag) = (reader.number()? as usize, reader.byte()?, reader.small()?);
        if size < HEADER || size > answer.len() || tag.to_le_bytes() != bytes[5..7] {
            return Err(Error::Broken);
        }
        if kind == ERROR {
            return Err(match reader.number()? {
                NOT_FOUND => Error::NotFound,
                EXISTS => Error::AlreadyExists,
                NOT_DIRECTORY => Error::NotDirectory,
                IS_DIRECTORY => Error::IsDirectory,
                NO_ROOM => Error::NoRoom,
                _ => Error::Refused,
            });
        }
        if kind != bytes[4] + 1 {
            return Err(Error::Broken);
        }
        answer.truncate(size);
        answer.drain(..HEADER);
        Ok(answer)
    }

    /// Faz algo com o ficheiro ou a pasta que está neste caminho.
    fn at<T>(&mut self, parts: &[&str], action: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let start = Message::new(WALK, 0).number(ROOT).number(FILE).small(parts.len() as u16);
        let answer = self.ask(parts.iter().fold(start, |message, part| message.text(part)))?;
        // Se só se conseguiu andar uma parte do caminho, o número novo não vale.
        if usize::from(Reader(&answer).small()?) != parts.len() {
            return Err(Error::NotFound);
        }
        let result = action(self);
        let forgotten = self.ask(Message::new(FORGET, 0).number(FILE));
        result.and_then(|value| forgotten.map(|_| value))
    }

    /// O tipo, o tamanho e a data do ficheiro que se está a usar.
    fn attributes(&mut self) -> Result<Item> {
        const ALL: u64 = 0x7ff;
        let answer = self.ask(Message::new(ATTRIBUTES, 0).number(FILE).big(ALL))?;
        let mut reader = Reader(&answer);
        reader.big()?;
        let kind = reader.byte()?;
        // Um atalho pode apontar para fora da pasta: não se segue.
        if kind & SHORTCUT != 0 {
            return Err(Error::Refused);
        }
        // O resto da identidade, o modo, o dono, o grupo, as ligações e o dispositivo.
        reader.take(12 + 4 + 4 + 4 + 8 + 8)?;
        let size = reader.big()?;
        // Os blocos e a data em que se leu.
        reader.take(16 + 16)?;
        Ok(Item { name: String::new(), is_directory: kind & DIRECTORY != 0, size, modified: reader.big()? })
    }

    pub fn stat(&mut self, path: &str) -> Result<Item> {
        let parts = split(path)?;
        let item = self.at(&parts, Self::attributes)?;
        Ok(Item { name: parts.last().map_or(String::new(), |name| String::from(*name)), ..item })
    }

    /// O que há numa pasta, por ordem alfabética. Os nomes escondidos ficam de fora.
    pub fn list(&mut self, path: &str) -> Result<Vec<Item>> {
        const MOST: usize = 2_000;
        let parts = split(path)?;
        let piece = self.piece;
        let mut names = self.at(&parts, |client| {
            client.ask(Message::new(OPEN, 0).number(FILE).number(READ_ONLY))?;
            let (mut names, mut offset) = (Vec::new(), 0);
            loop {
                let answer = client.ask(Message::new(LIST, 0).number(FILE).big(offset).number(piece as u32))?;
                let mut reader = Reader(&answer);
                let count = reader.number()? as usize;
                let mut reader = Reader(reader.take(count)?);
                if reader.0.is_empty() || names.len() >= MOST {
                    return Ok(names);
                }
                while !reader.0.is_empty() {
                    reader.take(13)?;
                    offset = reader.big()?;
                    reader.byte()?;
                    let len = reader.small()?;
                    let name = core::str::from_utf8(reader.take(len.into())?);
                    if let Some(name) = name.ok().filter(|name| !name.starts_with('.') && !name.contains('/')) {
                        names.push(String::from(name));
                    }
                }
            }
        })?;
        names.sort_by_key(|name| name.to_lowercase());
        let mut items = Vec::new();
        for name in names {
            let mut inside = parts.clone();
            inside.push(&name);
            // Um atalho, ou algo que se apagou entretanto, não impede de ver o resto.
            if let Ok(item) = self.at(&inside, Self::attributes) {
                items.push(Item { name, ..item });
            }
        }
        Ok(items)
    }

    pub fn read(&mut self, path: &str, limit: usize) -> Result<Vec<u8>> {
        let piece = self.piece;
        self.at(&split(path)?, |client| {
            let item = client.attributes()?;
            if item.is_directory {
                return Err(Error::IsDirectory);
            }
            if item.size > limit as u64 {
                return Err(Error::TooBig);
            }
            client.ask(Message::new(OPEN, 0).number(FILE).number(READ_ONLY))?;
            let mut data = Vec::new();
            data.try_reserve(item.size as usize).map_err(|_| Error::TooBig)?;
            loop {
                let answer = client.ask(Message::new(READ, 0).number(FILE).big(data.len() as u64).number(piece as u32))?;
                let mut reader = Reader(&answer);
                let count = reader.number()? as usize;
                if count == 0 {
                    return Ok(data);
                }
                // Pode ter crescido entretanto.
                if data.len() + count > limit {
                    return Err(Error::TooBig);
                }
                data.extend_from_slice(reader.take(count)?);
            }
        })
    }

    /// Escreve um ficheiro. Se já lá houver um, só o troca se `replace`.
    pub fn write(&mut self, path: &str, data: &[u8], replace: bool) -> Result<()> {
        let parts = split(path)?;
        let (name, parents) = parts.split_last().ok_or(Error::BadName)?;
        let pour = |client: &mut Self| {
            for (index, part) in data.chunks(client.piece).enumerate() {
                let mut message = Message::new(WRITE, 0).number(FILE).big((index * client.piece) as u64).number(part.len() as u32);
                message.0.extend(part);
                if Reader(&client.ask(message)?).number()? as usize != part.len() {
                    return Err(Error::NoRoom);
                }
            }
            Ok(())
        };
        let made = self.at(parents, |client| {
            client.ask(Message::new(CREATE, 0).number(FILE).text(name).number(WRITE_ONLY | ONLY_IF_NEW).number(NEW_FILE).number(0))?;
            pour(client)
        });
        match made {
            Err(Error::AlreadyExists) if replace => self.at(&parts, |client| {
                client.ask(Message::new(OPEN, 0).number(FILE).number(WRITE_ONLY | EMPTY_FIRST))?;
                pour(client)
            }),
            result => result,
        }
    }

    pub fn make_directory(&mut self, path: &str) -> Result<()> {
        let parts = split(path)?;
        let (name, parents) = parts.split_last().ok_or(Error::BadName)?;
        self.at(parents, |client| client.ask(Message::new(MAKE_DIRECTORY, 0).number(FILE).text(name).number(NEW_DIRECTORY).number(0)).map(drop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Um computador que responde o que o teste mandar, sempre com o número certo.
    struct Script {
        answers: VecDeque<(u8, Vec<u8>)>,
        asked: Vec<u8>,
    }

    impl Wire for Script {
        fn room(&self) -> usize {
            4096
        }

        fn exchange(&mut self, request: &[u8]) -> Option<Vec<u8>> {
            assert_eq!(request.len(), Reader(request).number().unwrap() as usize);
            self.asked.push(request[4]);
            let (kind, body) = self.answers.pop_front()?;
            let mut answer = Vec::from(((HEADER + body.len()) as u32).to_le_bytes());
            answer.push(kind);
            answer.extend(&request[5..7]);
            answer.extend(body);
            Some(answer)
        }
    }

    fn version(room: u32) -> (u8, Vec<u8>) {
        (VERSION + 1, [&room.to_le_bytes()[..], &[8, 0], b"9P2000.L"].concat())
    }

    fn client(answers: &[(u8, Vec<u8>)]) -> Client<Script> {
        let start = [version(4096), (ATTACH + 1, vec![0; 13])];
        Client::open(Script { answers: start.iter().chain(answers).cloned().collect(), asked: Vec::new() }).ok().unwrap()
    }

    fn attributes(kind: u8, size: u64) -> (u8, Vec<u8>) {
        let mut body = vec![0; 153];
        body[8] = kind;
        body[49..57].copy_from_slice(&size.to_le_bytes());
        (ATTRIBUTES + 1, body)
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        assert_eq!(split("/a//./b/").unwrap(), ["a", "b"]);
        for path in ["..", "a/../../b", "a\0b"] {
            assert_eq!(split(path), Err(Error::BadName));
        }
        assert_eq!(split(&"a/".repeat(17)), Err(Error::BadName));
    }

    #[test]
    fn reads_a_file_in_pieces_and_lets_it_go() {
        let part = |text: &[u8]| (READ + 1, [&(text.len() as u32).to_le_bytes()[..], text].concat());
        let answers = [(WALK + 1, vec![1, 0]), attributes(0, 7), (OPEN + 1, vec![0; 17]), part(b"viv"), part(b"a la"), part(b""), (FORGET + 1, vec![])];
        let mut client = client(&answers);
        assert_eq!(client.read("ola", 100).unwrap(), b"viva la");
        assert_eq!(client.wire.asked[2..], [WALK, ATTRIBUTES, OPEN, READ, READ, READ, FORGET]);
    }

    #[test]
    fn refuses_what_is_too_big_or_leads_outside() {
        for (what, expected) in [(attributes(0, 101), Error::TooBig), (attributes(DIRECTORY, 0), Error::IsDirectory), (attributes(SHORTCUT, 3), Error::Refused)] {
            let mut client = client(&[(WALK + 1, vec![1, 0]), what, (FORGET + 1, vec![])]);
            assert_eq!(client.read("a", 100), Err(expected));
            assert_eq!(client.wire.asked.last(), Some(&FORGET));
        }
    }

    #[test]
    fn half_a_walk_finds_nothing() {
        assert_eq!(client(&[(WALK + 1, vec![1, 0])]).stat("a/b"), Err(Error::NotFound));
        assert_eq!(client(&[(ERROR, vec![2, 0, 0, 0])]).stat("a"), Err(Error::NotFound));
    }

    #[test]
    fn answers_cut_short_are_errors() {
        let whole = attributes(0, 7).1;
        for len in 0..whole.len().min(97) {
            let mut client = client(&[(WALK + 1, vec![1, 0]), (ATTRIBUTES + 1, whole[..len].to_vec()), (FORGET + 1, vec![])]);
            assert!(client.stat("a").is_err() == (len < 97), "{len}");
        }
        // Diz que traz mais do que traz.
        let mut client = client(&[(WALK + 1, vec![0, 0]), (OPEN + 1, vec![0; 17]), (LIST + 1, vec![200, 0, 0, 0, 1, 2]), (FORGET + 1, vec![])]);
        assert_eq!(client.list(""), Err(Error::Broken));
    }
}
