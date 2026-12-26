//! Ligações seguras (TLS 1.3, RFC 8446): ninguém pelo caminho lê nem muda o que passa,
//! e quem atende prova que é mesmo o site que se pediu.
//!
//! Só o lado de quem liga. As chaves combinam-se com X25519, e cifra-se com
//! ChaCha20-Poly1305 ou, se o processador ajudar, com AES-128-GCM. Não sabe por onde
//! passam os bytes, tal como `http`.

pub mod x509;

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::crypto::hash::{expand, hmac, sha256, Hash, Sha256};
use crate::crypto::signature::Curve;
use crate::crypto::{aes, chacha, same, x25519};
use crate::http::Stream;
use x509::{Doubt, Key, Root};

const MAX_RECORD: usize = 1 << 14;
/// Os certificados de um site cabem à larga.
const MAX_HANDSHAKE: usize = 1 << 17;

const CHANGE: u8 = 20;
const ALERT: u8 = 21;
const HANDSHAKE: u8 = 22;
const DATA: u8 = 23;

const CLIENT_HELLO: u8 = 1;
const SERVER_HELLO: u8 = 2;
const NEW_TICKET: u8 = 4;
const EXTENSIONS: u8 = 8;
const CERTIFICATE: u8 = 11;
const CERTIFICATE_REQUEST: u8 = 13;
const CERTIFICATE_VERIFY: u8 = 15;
const FINISHED: u8 = 20;
const KEY_UPDATE: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Stream(E),
    Certificate(Doubt),
    /// O servidor não aceita nada do que aqui se sabe fazer.
    NoAgreement,
    /// Alguém mandou o que não devia.
    Broken,
    /// Cortaram a ligação sem se despedirem: pode faltar um bocado.
    Cut,
}

/// As formas de cifrar, pelos números da norma. As duas usam SHA-256.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cipher {
    Aes = 0x1301,
    ChaCha = 0x1303,
}

enum Lock {
    Aes(aes::Key),
    ChaCha([u8; 32]),
}

const TAG: usize = 16;
const _: () = assert!(TAG == chacha::TAG && TAG == aes::TAG);

/// As chaves de um dos sentidos.
struct Direction {
    secret: [u8; 32],
    lock: Lock,
    iv: [u8; 12],
    count: u64,
}

fn label<const N: usize>(secret: &[u8; 32], name: &str, context: &[u8]) -> [u8; N] {
    let mut info = Vec::from([0, N as u8, 6 + name.len() as u8]);
    info.extend(b"tls13 ");
    info.extend(name.as_bytes());
    info.push(context.len() as u8);
    info.extend(context);
    let mut out = [0; N];
    expand(secret, &info, &mut out);
    out
}

impl Direction {
    fn new(cipher: Cipher, secret: [u8; 32]) -> Self {
        let lock = match cipher {
            Cipher::Aes => Lock::Aes(aes::Key::new(&label(&secret, "key", &[]))),
            Cipher::ChaCha => Lock::ChaCha(label(&secret, "key", &[])),
        };
        Self { secret, lock, iv: label(&secret, "iv", &[]), count: 0 }
    }

    /// Cifra no sítio e devolve a marca.
    fn seal(&mut self, head: &[u8], data: &mut [u8]) -> Option<[u8; TAG]> {
        let nonce = self.nonce()?;
        Some(match &self.lock {
            Lock::Aes(key) => key.seal(&nonce, head, data),
            Lock::ChaCha(key) => chacha::seal(key, &nonce, head, data),
        })
    }

    /// Decifra no sítio, se ninguém tiver mexido.
    fn open(&mut self, head: &[u8], data: &mut [u8], tag: &[u8]) -> Option<()> {
        let nonce = self.nonce()?;
        let good = match &self.lock {
            Lock::Aes(key) => key.open(&nonce, head, data, tag),
            Lock::ChaCha(key) => chacha::open(key, &nonce, head, data, tag),
        };
        good.then_some(())
    }

    /// Cada pacote usa um número diferente. `None` se já não houver mais.
    fn nonce(&mut self) -> Option<[u8; 12]> {
        // Fechar antes do limite de utilização AES-GCM (RFC 8446, 5.5).
        if matches!(self.lock, Lock::Aes(_)) && self.count >= 1 << 24 {
            return None;
        }
        let mut nonce = self.iv;
        nonce[4..].iter_mut().zip(self.count.to_be_bytes()).for_each(|(byte, count)| *byte ^= count);
        self.count = self.count.checked_add(1)?;
        Some(nonce)
    }

    fn renew(&mut self) {
        let cipher = if matches!(self.lock, Lock::Aes(_)) { Cipher::Aes } else { Cipher::ChaCha };
        *self = Self::new(cipher, label(&self.secret, "traffic upd", &[]));
    }
}

/// Lê campos de uma mensagem.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(part)
    }

    /// Um número com este tamanho em bytes.
    fn number(&mut self, size: usize) -> Option<usize> {
        Some(self.take(size)?.iter().fold(0, |value, byte| value << 8 | usize::from(*byte)))
    }

    /// Dados com o tamanho à frente.
    fn list(&mut self, size: usize) -> Option<Fields<'a>> {
        let len = self.number(size)?;
        self.take(len).map(Fields)
    }

    fn end(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

fn put_list(out: &mut Vec<u8>, size: usize, content: &[u8]) {
    out.extend(&content.len().to_be_bytes()[8 - size..]);
    out.extend(content);
}

/// O que se guarda entre um passo e outro da combinação inicial.
struct Shaking {
    heard: Sha256,
    step: Step,
}

struct Keys {
    cipher: Cipher,
    handshake: [u8; 32],
    ours: [u8; 32],
    theirs: [u8; 32],
}

/// O que se espera a seguir.
enum Step {
    Hello { secret: [u8; 32], session: [u8; 32] },
    Extensions(Keys),
    Certificate(Keys, Option<Vec<u8>>),
    Verify(Keys, Option<Vec<u8>>, Key),
    Finished(Keys, Option<Vec<u8>>),
    Done,
}

/// Com as instruções próprias, o AES é o mais rápido.
fn own_ciphers() -> &'static [Cipher] {
    if aes::is_available() { &[Cipher::Aes, Cipher::ChaCha] } else { &[Cipher::ChaCha] }
}

pub struct Secure<S> {
    stream: S,
    /// Ainda não há quando se começa: as primeiras mensagens vão às claras.
    reading: Option<Direction>,
    writing: Option<Direction>,
    /// O que chegou e ainda não faz um pacote inteiro.
    raw: Vec<u8>,
    /// Bocados de mensagens da combinação inicial.
    messages: Vec<u8>,
    /// O que já se decifrou, e até onde já foi lido.
    ready: Vec<u8>,
    at: usize,
    finished: bool,
    broken: bool,
    deadline: u64,
    compatibility_left: u8,
    /// Só enquanto se combinam as chaves.
    shaking: Option<Box<Shaking>>,
}

type Outcome<T, S> = Result<T, Error<<S as Stream>::Error>>;

impl<S: Stream> Secure<S>
where
    S::Error: PartialEq,
{
    /// Combina as chaves e confirma quem está do outro lado. `random` tem de ser
    /// impossível de adivinhar, e `now` são os segundos desde 1970.
    pub fn open(stream: S, host: &str, roots: &[Root], crls: &[Vec<u8>], now: u64, random: &[u8; 96]) -> Outcome<Self, S> {
        let mut line = Self::start(stream, host, random)?;
        while !line.advance(host, roots, crls, now)? {}
        Ok(line)
    }

    /// Manda o primeiro pacote. O resto faz-se com `advance`, à medida que chega.
    pub fn start(stream: S, host: &str, random: &[u8; 96]) -> Outcome<Self, S> {
        let mut line = Self {
            stream,
            reading: None,
            writing: None,
            raw: Vec::new(),
            messages: Vec::new(),
            ready: Vec::new(),
            at: 0,
            finished: false,
            broken: false,
            deadline: S::now_ms().saturating_add(30_000),
            compatibility_left: 8,
            shaking: None,
        };
        let mut secret = [0; 32];
        secret.copy_from_slice(&random[64..]);
        let ciphers = own_ciphers();
        let hello = client_hello(ciphers, host, &random[..32], &random[32..64], &x25519::public(&secret));
        let mut heard = Sha256::new();
        heard.add(&hello);
        line.send(HANDSHAKE, &hello)?;
        let mut session = [0; 32];
        session.copy_from_slice(&random[32..64]);
        line.shaking = Some(Box::new(Shaking { heard, step: Step::Hello { secret, session } }));
        Ok(line)
    }

    /// Dá mais um passo da combinação. Verdadeiro quando está feita. Se o erro for só o de
    /// ainda não haver nada para ler, volta-se a chamar mais tarde.
    pub fn advance(&mut self, host: &str, roots: &[Root], crls: &[Vec<u8>], now: u64) -> Outcome<bool, S> {
        let Some(mut shaking) = self.shaking.take() else {
            return if self.broken { Err(Error::Broken) } else { Ok(true) };
        };
        match self.step(&mut shaking, host, roots, crls, now) {
            Ok(true) => Ok(true),
            Ok(false) => {
                self.shaking = Some(shaking);
                Ok(false)
            }
            Err(error) => {
                if Self::is_pending(&error) {
                    self.shaking = Some(shaking);
                } else {
                    self.broken = true;
                }
                Err(error)
            }
        }
    }

    /// Cada passo gasta uma mensagem, e só muda de estado quando a tem inteira.
    fn step(&mut self, shaking: &mut Shaking, host: &str, roots: &[Root], crls: &[Vec<u8>], now: u64) -> Outcome<bool, S> {
        let Shaking { heard, step } = shaking;
        let before = heard.clone();
        let message = self.message(heard)?;
        match core::mem::replace(step, Step::Done) {
            Step::Hello { secret, session } => {
                let ciphers = own_ciphers();
                let (cipher, public) = server_hello(&message, &session, ciphers)?;
                let shared = x25519::multiply_point(&secret, &public);
                if same(&shared, &[0; 32]) || !self.messages.is_empty() {
                    return Err(Error::Broken);
                }
                let empty = sha256(&[]);
                let early = hmac(&[0; 32], &[&[0; 32]]);
                let handshake = hmac(&label::<32>(&early, "derived", &empty), &[&shared]);
                let so_far = heard.clone().finish();
                let ours: [u8; 32] = label(&handshake, "c hs traffic", &so_far);
                let theirs: [u8; 32] = label(&handshake, "s hs traffic", &so_far);
                self.reading = Some(Direction::new(cipher, theirs));
                self.writing = Some(Direction::new(cipher, ours));
                *step = Step::Extensions(Keys { cipher, handshake, ours, theirs });
            }
            Step::Extensions(keys) => {
                encrypted_extensions(&message).ok_or(Error::Broken)?;
                *step = Step::Certificate(keys, None);
            }
            // Há sites que perguntam quem somos. Responde-se que não temos certificado.
            Step::Certificate(keys, None) if message[0] == CERTIFICATE_REQUEST => {
                let asked = Fields(&message[4..]).list(1).ok_or(Error::Broken)?.0.to_vec();
                *step = Step::Certificate(keys, Some(asked));
            }
            Step::Certificate(keys, asked) => {
                let key = check_certificates(&message, host, now, roots, crls)?;
                *step = Step::Verify(keys, asked, key);
            }
            Step::Verify(keys, asked, key) => {
                let signed = before.finish();
                if !check_signature(&message, &key, &signed).ok_or(Error::Broken)? {
                    return Err(Error::Certificate(Doubt::Untrusted));
                }
                *step = Step::Finished(keys, asked);
            }
            Step::Finished(Keys { cipher, handshake, ours, theirs }, asked) => {
                let wanted = hmac(&label::<32>(&theirs, "finished", &[]), &[&before.finish()]);
                if message[0] != FINISHED || !same(&message[4..], &wanted) || !self.messages.is_empty() {
                    return Err(Error::Broken);
                }

                self.compatibility_left = 0;
                let master = hmac(&label::<32>(&handshake, "derived", &sha256(&[])), &[&[0; 32]]);
                let whole = heard.clone().finish();
                // Há equipamento pelo caminho que estranha se isto não for às claras.
                let encrypted = self.writing.take();
                self.send(CHANGE, &[1])?;
                self.writing = encrypted;
                if let Some(context) = asked {
                    let mut content = Vec::new();
                    put_list(&mut content, 1, &context);
                    put_list(&mut content, 3, &[]);
                    let mut message = Vec::from([CERTIFICATE]);
                    put_list(&mut message, 3, &content);
                    heard.add(&message);
                    self.send(HANDSHAKE, &message)?;
                }
                let mark = hmac(&label::<32>(&ours, "finished", &[]), &[&heard.clone().finish()]);
                let mut message = Vec::from([FINISHED]);
                put_list(&mut message, 3, &mark);
                self.send(HANDSHAKE, &message)?;
                self.reading = Some(Direction::new(cipher, label(&master, "s ap traffic", &whole)));
                self.writing = Some(Direction::new(cipher, label(&master, "c ap traffic", &whole)));
                return Ok(true);
            }
            Step::Done => return Err(Error::Broken),
        }
        Ok(false)
    }

    /// Manda um pacote, cifrado se já houver chaves.
    fn send(&mut self, kind: u8, data: &[u8]) -> Outcome<(), S> {
        let mut record = Vec::with_capacity(data.len() + 5 + 1 + TAG);
        match &mut self.writing {
            None => {
                record.extend([kind, 3, 3]);
                put_list(&mut record, 2, data);
            }
            Some(keys) => {
                let len = (data.len() + 1 + TAG) as u16;
                let head = [DATA, 3, 3, (len >> 8) as u8, len as u8];
                record.extend(head);
                record.extend(data);
                // O tipo verdadeiro vai lá dentro, no fim.
                record.push(kind);
                let tag = keys.seal(&head, &mut record[5..]).ok_or(Error::Broken)?;
                record.extend(tag);
            }
        }
        self.stream.write(&record).map_err(Error::Stream)
    }

    /// Tenta avisar o outro lado de porque se desiste.
    fn complain(&mut self, reason: u8) {
        let _ = self.send(ALERT, &[2, reason]);
    }

    /// Lê até ter este número de bytes por tratar.
    fn fill(&mut self, wanted: usize) -> Outcome<(), S> {
        let mut buffer = [0; 4096];
        while self.raw.len() < wanted {
            if S::now_ms() >= self.deadline {
                return Err(Error::Cut);
            }
            let count = self.stream.read(&mut buffer).map_err(Error::Stream)?;
            if S::now_ms() >= self.deadline {
                return Err(Error::Cut);
            }
            if count == 0 {
                return Err(Error::Cut);
            }
            self.raw.extend_from_slice(&buffer[..count]);
        }
        Ok(())
    }

    /// O próximo pacote, já decifrado.
    fn record(&mut self) -> Outcome<(u8, Vec<u8>), S> {
        loop {
            self.fill(5)?;
            let head = [self.raw[0], self.raw[1], self.raw[2], self.raw[3], self.raw[4]];
            let len = usize::from(u16::from_be_bytes([head[3], head[4]]));
            if head[1] != 3 || len > MAX_RECORD + 256 {
                return Err(Error::Broken);
            }
            self.fill(5 + len)?;
            let mut data = self.raw[5..5 + len].to_vec();
            self.raw.drain(..5 + len);
            // Um aviso antigo que já não quer dizer nada.
            if head[0] == CHANGE && data == [1] {
                self.compatibility_left = self.compatibility_left.checked_sub(1).ok_or(Error::Broken)?;
                continue;
            }
            let Some(keys) = &mut self.reading else {
                return if head[0] == DATA || len > MAX_RECORD { Err(Error::Broken) } else { Ok((head[0], data)) };
            };
            if head[0] != DATA || len < TAG {
                return Err(Error::Broken);
            }
            let tag = data.split_off(len - TAG);
            keys.open(&head, &mut data, &tag).ok_or(Error::Broken)?;
            // Pode vir cheio de zeros no fim, para esconder o tamanho.
            let end = data.iter().rposition(|byte| *byte != 0).ok_or(Error::Broken)?;
            let kind = data[end];
            data.truncate(end);
            if data.len() > MAX_RECORD {
                return Err(Error::Broken);
            }
            return Ok((kind, data));
        }
    }

    /// Tira uma mensagem inteira de `messages`, se já lá estiver.
    fn whole_message(&mut self) -> Outcome<Option<Vec<u8>>, S> {
        let Some(size) = self.messages.get(1..4) else { return Ok(None) };
        let len = 4 + size.iter().fold(0, |len, byte| len << 8 | usize::from(*byte));
        if len > MAX_HANDSHAKE {
            return Err(Error::Broken);
        }
        if self.messages.len() < len {
            return Ok(None);
        }
        let rest = self.messages.split_off(len);
        Ok(Some(core::mem::replace(&mut self.messages, rest)))
    }

    /// A próxima mensagem da combinação inicial. Passa a contar em `heard`.
    fn message(&mut self, heard: &mut Sha256) -> Outcome<Vec<u8>, S> {
        loop {
            if let Some(message) = self.whole_message()? {
                heard.add(&message);
                return Ok(message);
            }
            match self.record()? {
                (HANDSHAKE, data) if !data.is_empty() => self.messages.extend(data),
                // Não há combinação possível: versão, cifra ou nome que não conhece.
                (ALERT, data) if data.len() == 2 => {
                    return Err(match data[1] {
                        40 | 47 | 70 | 71 | 80 | 86 | 109 | 112 | 120 => Error::NoAgreement,
                        _ => Error::Broken,
                    });
                }
                _ => return Err(Error::Broken),
            }
        }
    }

    /// Trata do próximo pacote, depois de a ligação estar feita.
    fn next(&mut self) -> Outcome<(), S> {
        match self.record()? {
            (DATA, data) if self.messages.is_empty() => {
                self.ready = data;
                self.at = 0;
            }
            (ALERT, data) if data.len() == 2 => {
                // Zero é uma despedida.
                if data[1] != 0 {
                    return Err(Error::Cut);
                }
                self.finished = true;
            }
            (HANDSHAKE, data) if !data.is_empty() => {
                self.messages.extend(data);
                while let Some(message) = self.whole_message()? {
                    match (message[0], &message[4..]) {
                        // Serviria para ligar outra vez mais depressa.
                        (NEW_TICKET, _) => {}
                        (KEY_UPDATE, [asked @ 0..=1]) if self.messages.is_empty() => {
                            if let Some(keys) = &mut self.reading {
                                keys.renew();
                            }
                            if *asked == 1 {
                                self.send(HANDSHAKE, &[KEY_UPDATE, 0, 0, 1, 0])?;
                                if let Some(keys) = &mut self.writing {
                                    keys.renew();
                                }
                            }
                        }
                        _ => return Err(Error::Broken),
                    }
                }
            }
            _ => return Err(Error::Broken),
        }
        Ok(())
    }

    /// O que está por baixo.
    #[allow(dead_code)] // Só o kernel mexe nele.
    pub fn stream(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Diz que não vai mais nada deste lado.
    pub fn say_goodbye(&mut self) {
        if !self.broken {
            let _ = self.send(ALERT, &[1, 0]);
        }
    }
}

impl<S: Stream> Stream for Secure<S>
where
    S::Error: PartialEq,
{
    type Error = Error<S::Error>;

    fn now_ms() -> u64 { S::now_ms() }

    fn is_pending(error: &Self::Error) -> bool {
        matches!(error, Error::Stream(error) if S::is_pending(error))
    }

    fn read(&mut self, data: &mut [u8]) -> Result<usize, Self::Error> {
        self.deadline = S::now_ms().saturating_add(30_000);
        let mut remaining = 128u16;
        while self.at == self.ready.len() && !self.finished && !data.is_empty() {
            if remaining == 0 {
                self.broken = true;
                return Err(Error::Broken);
            }
            remaining -= 1;
            if self.broken {
                return Err(Error::Broken);
            }
            if let Err(error) = self.next() {
                // Só ainda não chegou: o que já veio fica guardado.
                if Self::is_pending(&error) {
                    return Err(error);
                }
                self.broken = true;
                if error == Error::Broken {
                    self.complain(20);
                }
                return Err(error);
            }
        }
        let count = data.len().min(self.ready.len() - self.at);
        data[..count].copy_from_slice(&self.ready[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Self::Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        data.chunks(MAX_RECORD).try_for_each(|part| self.send(DATA, part))
    }
}

/// A primeira mensagem: o que aqui se sabe fazer e metade da chave.
fn client_hello(ciphers: &[Cipher], host: &str, random: &[u8], session: &[u8], public: &[u8; 32]) -> Vec<u8> {
    let mut extensions = Vec::new();
    let mut add = |kind: u16, content: &[u8]| {
        extensions.extend(kind.to_be_bytes());
        put_list(&mut extensions, 2, content);
    };
    // Que site se quer, porque a mesma máquina pode ter vários. Nunca um número.
    if !host.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') {
        let mut name = Vec::from([0]);
        put_list(&mut name, 2, host.strip_suffix('.').unwrap_or(host).as_bytes());
        let mut names = Vec::new();
        put_list(&mut names, 2, &name);
        add(0, &names);
    }
    add(10, &[0, 2, 0, 0x1d]); // X25519
    // ECDSA com P-256 e P-384, RSA PSS, e RSA PKCS#1 só para os certificados.
    add(13, &[0, 16, 4, 3, 5, 3, 8, 4, 8, 5, 8, 6, 4, 1, 5, 1, 6, 1]);
    add(16, b"\0\x09\x08http/1.1");
    add(43, &[2, 3, 4]); // TLS 1.3
    let mut share = Vec::from([0, 0x1d]);
    put_list(&mut share, 2, public);
    let mut shares = Vec::new();
    put_list(&mut shares, 2, &share);
    add(51, &shares);

    let mut content = Vec::from([3, 3]);
    content.extend(random);
    put_list(&mut content, 1, session);
    let ciphers: Vec<u8> = ciphers.iter().flat_map(|cipher| (*cipher as u16).to_be_bytes()).collect();
    put_list(&mut content, 2, &ciphers);
    put_list(&mut content, 1, &[0]);
    put_list(&mut content, 2, &extensions);
    let mut message = Vec::from([CLIENT_HELLO]);
    put_list(&mut message, 3, &content);
    message
}

/// Confirma que o servidor escolheu o que se propôs. Devolve a cifra e a metade
/// dele da chave.
fn server_hello<E>(message: &[u8], session: &[u8], ciphers: &[Cipher]) -> Result<(Cipher, [u8; 32]), Error<E>> {
    /// O SHA-256 de "HelloRetryRequest": quer outra curva, que não há.
    const RETRY: [u8; 32] = [
        0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb,
        0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c,
    ];
    let parse = || {
        if message[0] != SERVER_HELLO {
            return None;
        }
        let mut fields = Fields(&message[4..]);
        let version = fields.number(2)?;
        let random = fields.take(32)?;
        let echo = fields.list(1)?.0;
        let cipher = fields.number(2)?;
        let compression = fields.number(1)?;
        // Nas versões antigas as extensões podem faltar.
        let mut extensions = if fields.0.is_empty() { Fields(&[]) } else { fields.list(2)? };
        fields.end()?;
        let (mut modern, mut public) = (false, None);
        while extensions.end().is_none() {
            let kind = extensions.number(2)?;
            let mut content = extensions.list(2)?;
            match kind {
                43 => modern = content.0 == [3, 4],
                51 if random != RETRY => {
                    if content.number(2)? != 0x1d {
                        return None;
                    }
                    public = Some(<[u8; 32]>::try_from(content.list(2)?.0).ok()?);
                }
                _ => {}
            }
        }
        if !modern || random == RETRY {
            return Some(None);
        }
        (version == 0x0303 && echo == session && compression == 0).then_some(())?;
        let cipher = *ciphers.iter().find(|known| **known as usize == cipher)?;
        Some(Some((cipher, public?)))
    };
    parse().ok_or(Error::Broken)?.ok_or(Error::NoAgreement)
}

fn encrypted_extensions(message: &[u8]) -> Option<()> {
    let mut fields = Fields(&message[4..]);
    let mut extensions = fields.list(2)?;
    fields.end()?;
    while extensions.end().is_none() {
        extensions.number(2)?;
        extensions.list(2)?;
    }
    (message[0] == EXTENSIONS).then_some(())
}

fn check_certificates<E>(message: &[u8], host: &str, now: u64, roots: &[Root], crls: &[Vec<u8>]) -> Result<Key, Error<E>> {
    let parse = || {
        let mut fields = Fields(&message[4..]);
        fields.list(1)?.end()?;
        let mut list = fields.list(3)?;
        fields.end()?;
        let mut chain = Vec::new();
        while list.end().is_none() {
            if chain.len() >= 16 {
                return None;
            }
            let entry = list.list(3)?.0;
            if entry.is_empty() {
                return None;
            }
            chain.push(entry);
            list.list(2)?;
        }
        (message[0] == CERTIFICATE && !chain.is_empty()).then_some(chain)
    };
    x509::check(&parse().ok_or(Error::Broken)?, host, now, roots, crls).map_err(Error::Certificate)
}

/// O servidor prova que tem a chave do certificado, assinando o que já se disse.
fn check_signature(message: &[u8], key: &Key, heard: &[u8; 32]) -> Option<bool> {
    let mut fields = Fields(&message[4..]);
    let kind = fields.number(2)?;
    let signature = fields.list(2)?.0;
    fields.end()?;
    if message[0] != CERTIFICATE_VERIFY {
        return None;
    }
    let mut data = Vec::from([b' '; 64]);
    data.extend(b"TLS 1.3, server CertificateVerify\0");
    data.extend(heard);
    Some(match (kind, key) {
        (0x0403, Key::Ec(Curve::P256, _)) => key.check_ecdsa(Hash::Sha256, &data, signature),
        (0x0503, Key::Ec(Curve::P384, _)) => key.check_ecdsa(Hash::Sha384, &data, signature),
        (0x0804, Key::Rsa(key)) => key.check_pss(Hash::Sha256, &data, signature),
        (0x0805, Key::Rsa(key)) => key.check_pss(Hash::Sha384, &data, signature),
        (0x0806, Key::Rsa(key)) => key.check_pss(Hash::Sha512, &data, signature),
        _ => false,
    })
}

#[cfg(test)]
mod limits {
    use super::*;

    #[test]
    fn aes_limit_requires_fresh_keys() {
        let mut keys = Direction::new(Cipher::Aes, [0; 32]);
        keys.count = (1 << 24) - 1;
        assert!(keys.nonce().is_some());
        assert!(keys.nonce().is_none());
        keys.renew();
        assert_eq!(keys.count, 0);
        assert!(keys.nonce().is_some());
    }

    #[test]
    fn compatibility_records_cannot_stall_handshake() {
        struct Compatibility;
        impl Stream for Compatibility {
            type Error = ();
            fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
                data[..6].copy_from_slice(&[CHANGE, 3, 3, 0, 1, 1]);
                Ok(6)
            }
            fn write(&mut self, _: &[u8]) -> Result<(), ()> { Ok(()) }
        }
        let result = Secure::open(Compatibility, "site.test", &[], &[], 0, &[1; 96]);
        assert!(matches!(result, Err(Error::Broken)));
    }
}
