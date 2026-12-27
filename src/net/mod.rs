//! A rede, dos pacotes às ligações: ARP, IPv4, ICMP, UDP, DHCP, DNS e TCP. Recebe
//! pacotes e diz quais mandar; não sabe da placa nem do kernel, por isso também
//! corre nos testes do computador (`make test`).

pub mod tcp;
pub mod wire;

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use tcp::{State, Tcp};
use wire::{Arp, Ip, Mac, Packet, Segment, EVERYONE, EVERYWHERE};

/// Quantas coisas de cada tipo pode haver ao mesmo tempo.
pub const MAX_CONNECTIONS: usize = 64;
const MAX_WAITING: usize = 64;
const MAX_KNOWN: usize = 64;
const RETRY: u64 = 1_000;
const MAX_RETRIES: u32 = 4;
/// Quanto tempo se acredita no que se sabe de um vizinho.
const NEIGHBOUR_LIFE: u64 = 120_000;
const DHCP_CLIENT: u16 = 68;
const DHCP_SERVER: u16 = 67;
const DNS: u16 = 53;

/// O que é preciso saber para falar com a rede.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub ip: Ip,
    pub mask: Ip,
    pub gateway: Option<Ip>,
    pub dns: Option<(Ip, u16)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Ainda não há endereço.
    NotReady,
    /// Esse nome não existe.
    NoSuchName,
    NoAnswer,
    /// Quem estava à espera tem mais que fazer.
    GaveUp,
    /// Há ligações a mais.
    TooMany,
    Refused,
    Reset,
    /// O outro lado não sabe a mesma forma de cifrar.
    NotSecure,
    /// Esta máquina não tem de onde tirar números secretos.
    NoSecrets,
    /// Alguém mexeu numa ligação segura, ou ela não faz sentido.
    Damaged,
    /// Ninguém de confiança diz que o site é mesmo ele.
    Untrusted,
    /// Provou quem é, mas é outro site.
    WrongName,
    /// A prova já não está no prazo, ou o relógio está errado.
    Expired,
}

impl From<tcp::Error> for Error {
    fn from(error: tcp::Error) -> Self {
        match error {
            tcp::Error::Refused => Error::Refused,
            tcp::Error::Reset => Error::Reset,
            tcp::Error::TimedOut => Error::NoAnswer,
        }
    }
}

/// Uma pergunta feita à rede e o que se sabe da resposta.
struct Question<T> {
    id: u32,
    tries: u32,
    next: u64,
    answer: Option<Result<T, Error>>,
}

struct Lookup {
    name: String,
    port: u16,
    code: u16,
}

struct Ping {
    to: Ip,
    sent: u64,
}

/// Pedir um endereço a quem os dá na rede.
struct Dhcp {
    code: u32,
    /// O endereço que ofereceram, e quem.
    offer: Option<(Ip, Ip)>,
    tries: u32,
    next: u64,
    /// Quando deixa de valer o que se tem.
    expires: Option<u64>,
    /// Um `net renew` está à espera de uma resposta nova.
    renewing: bool,
}

/// Uma ligação, e até quando se espera que acabe sozinha se já ninguém a usa.
struct Slot {
    tcp: Tcp,
    orphan: Option<u64>,
}

pub struct Net {
    mac: Mac,
    pub address: Option<Address>,
    /// Um servidor de nomes escolhido à mão ganha ao que a rede disser.
    pub chosen_dns: Option<(Ip, u16)>,
    random: u64,
    dhcp: Dhcp,
    neighbours: Vec<(Ip, Mac, u64)>,
    /// Pacotes à espera de saber o endereço Ethernet de alguém: quem, o pacote,
    /// quando se volta a perguntar, quantas vezes já se perguntou.
    waiting: Vec<(Ip, Vec<u8>, u64, u32)>,
    lookups: Vec<(Question<Ip>, Lookup)>,
    names: Vec<(String, Ip, u64)>,
    pings: Vec<(Question<u64>, Ping)>,
    connections: Vec<Option<Slot>>,
    /// Portas onde se atende, e as ligações por atender.
    listeners: Vec<(u16, Vec<usize>)>,
    out: VecDeque<Vec<u8>>,
    next_id: u32,
    pub received: u64,
    pub sent: u64,
}

impl Net {
    pub fn new(mac: Mac, random: u64, now: u64) -> Self {
        let mut net = Self {
            mac,
            address: None,
            chosen_dns: None,
            random: random | 1,
            dhcp: Dhcp { code: 0, offer: None, tries: 0, next: now, expires: None, renewing: false },
            neighbours: Vec::new(),
            waiting: Vec::new(),
            lookups: Vec::new(),
            names: Vec::new(),
            pings: Vec::new(),
            connections: (0..MAX_CONNECTIONS).map(|_| None).collect(),
            listeners: Vec::new(),
            out: VecDeque::new(),
            next_id: 1,
            received: 0,
            sent: 0,
        };
        net.dhcp.code = net.random() as u32;
        net
    }

    fn random(&mut self) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// Mais acaso, para os números que alguém de fora não deve adivinhar.
    pub fn stir(&mut self, value: u64) {
        self.random = (self.random ^ value) | 1;
    }

    pub fn mac(&self) -> Mac {
        self.mac
    }

    /// O próximo pacote a pôr na rede.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        let frame = self.out.pop_front()?;
        self.sent += frame.len() as u64;
        Some(frame)
    }

    // ---- O que chega ----

    pub fn receive(&mut self, frame: &[u8], now: u64) {
        self.received += frame.len() as u64;
        // O que vier estragado ou não for para nós deita-se fora sem mais nada.
        let _ = self.read_frame(frame, now);
        self.pump(now);
    }

    fn read_frame(&mut self, frame: &[u8], now: u64) -> Option<()> {
        let (_, to, kind, content) = wire::ethernet(frame)?;
        if to != self.mac && to != EVERYONE {
            return None;
        }
        match kind {
            wire::ARP => self.read_arp(Arp::read(content)?, now),
            wire::IPV4 => {
                let packet = Packet::read(content)?;
                let ours = self.address.is_some_and(|address| packet.to == address.ip);
                match packet.protocol {
                    // Enquanto não se tem endereço, só interessa quem o dá.
                    wire::UDP => self.read_udp(&packet, ours, now)?,
                    wire::ICMP if ours => self.read_icmp(&packet, now)?,
                    wire::TCP if ours => self.read_tcp(packet.from, &Segment::read(&packet)?, now),
                    _ => {}
                }
            }
            _ => {}
        }
        Some(())
    }

    fn read_arp(&mut self, arp: Arp, now: u64) {
        let Some(address) = self.address else { return };
        if arp.to.1 != address.ip || arp.from.0 == EVERYONE {
            return;
        }
        // Só se acredita em quem fala connosco: a responder ou a perguntar por nós.
        let (mac, ip) = arp.from;
        let asked = self.waiting.iter().any(|(other, ..)| *other == ip);
        if asked || !arp.is_reply || self.neighbours.iter().any(|(other, ..)| *other == ip) {
            self.neighbours.retain(|(other, ..)| *other != ip);
            if self.neighbours.len() >= MAX_KNOWN {
                self.neighbours.remove(0);
            }
            self.neighbours.push((ip, mac, now + NEIGHBOUR_LIFE));
        }
        if !arp.is_reply {
            let reply = Arp { is_reply: true, from: (self.mac, address.ip), to: arp.from };
            self.out.push_back(wire::make_ethernet(self.mac, mac, wire::ARP, &reply.write()));
        }
        for (_, packet, ..) in self.waiting.extract_if(.., |(other, ..)| *other == ip) {
            self.out.push_back(wire::make_ethernet(self.mac, mac, wire::IPV4, &packet));
        }
    }

    fn read_icmp(&mut self, packet: &Packet, now: u64) -> Option<()> {
        let data = packet.content;
        if wire::checksum(0, data) != 0 || data.len() < 8 {
            return None;
        }
        match data[0] {
            8 => {
                let mut reply = Vec::from(data);
                reply[0] = 0;
                let mine = self.address?.ip;
                self.send_icmp(mine, packet.from, reply, now);
            }
            0 => {
                let id = wire::u32_at(data, 4)?;
                let found = self.pings.iter_mut().find(|(question, ping)| question.id == id && ping.to == packet.from)?;
                found.0.answer.get_or_insert(Ok(now - found.1.sent));
            }
            _ => {}
        }
        Some(())
    }

    fn send_icmp(&mut self, from: Ip, to: Ip, mut data: Vec<u8>, now: u64) {
        data[2..4].fill(0);
        let check = wire::checksum(0, &data);
        data[2..4].copy_from_slice(&check.to_be_bytes());
        self.send_packet(to, wire::make_packet(from, to, wire::ICMP, &data), now);
    }

    fn read_udp(&mut self, packet: &Packet, ours: bool, now: u64) -> Option<()> {
        let (from, to, data) = wire::read_udp(packet)?;
        if (from, to) == (DHCP_SERVER, DHCP_CLIENT) {
            return self.read_dhcp(data, now);
        }
        let dns = self.dns()?;
        if ours && (packet.from, from) == dns {
            let index = self.lookups.iter().position(|(question, lookup)| lookup.port == to && question.answer.is_none())?;
            let (question, lookup) = &mut self.lookups[index];
            let (answer, life) = read_dns(data, lookup)?;
            question.answer = Some(answer);
            if let Ok(ip) = answer {
                if self.names.len() >= MAX_KNOWN {
                    self.names.remove(0);
                }
                self.names.push((lookup.name.clone(), ip, now + u64::from(life.min(3_600)) * 1_000));
            }
        }
        Some(())
    }

    // ---- O que sai ----

    /// Manda um pacote a quem o faz chegar lá: o próprio, se for da nossa rede, ou a
    /// porta de saída.
    fn send_packet(&mut self, to: Ip, packet: Vec<u8>, now: u64) {
        let near = |address: &Address| (0..4).all(|index| (to[index] ^ address.ip[index]) & address.mask[index] == 0);
        let Some(address) = self.address else { return };
        let Some(hop) = (if near(&address) { Some(to) } else { address.gateway }) else { return };
        if let Some((_, mac, _)) = self.neighbours.iter().find(|(ip, _, until)| *ip == hop && now < *until) {
            self.out.push_back(wire::make_ethernet(self.mac, *mac, wire::IPV4, &packet));
            return;
        }
        // Só a primeira vez é que se pergunta já; as outras esperam pela mesma resposta.
        let asked = self.waiting.iter().find(|(ip, ..)| *ip == hop).map(|(_, _, next, tries)| (*next, *tries));
        if self.waiting.len() < MAX_WAITING {
            let (next, tries) = asked.unwrap_or((now + RETRY, 1));
            self.waiting.push((hop, packet, next, tries));
        }
        if asked.is_none() {
            self.ask_who_has(hop);
        }
    }

    fn ask_who_has(&mut self, ip: Ip) {
        let Some(address) = self.address else { return };
        let question = Arp { is_reply: false, from: (self.mac, address.ip), to: ([0; 6], ip) };
        self.out.push_back(wire::make_ethernet(self.mac, EVERYONE, wire::ARP, &question.write()));
    }

    /// Trata do que estiver na hora. Devolve quando é preciso voltar a chamar.
    pub fn tick(&mut self, now: u64) -> u64 {
        self.tick_dhcp(now);
        self.neighbours.retain(|(.., until)| now < *until);
        self.names.retain(|(.., until)| now < *until);

        // Quem não responde a dizer onde está fica sem os pacotes dele.
        self.waiting.retain(|(_, _, next, tries)| now < *next || *tries < MAX_RETRIES);
        let mut asked: Vec<Ip> = Vec::new();
        for (ip, _, next, tries) in &mut self.waiting {
            if now >= *next {
                *next = now + RETRY;
                *tries += 1;
                if !asked.contains(ip) {
                    asked.push(*ip);
                }
            }
        }
        asked.into_iter().for_each(|ip| self.ask_who_has(ip));

        for index in 0..self.lookups.len() {
            if self.lookups[index].0.is_due(now) {
                self.send_lookup(index, now);
            }
        }
        for (question, _) in &mut self.pings {
            // Um ping não se repete: quem o manda é que decide.
            if question.answer.is_none() && now >= question.next {
                question.answer = Some(Err(Error::NoAnswer));
            }
        }
        self.pump(now);
        self.next_time(now)
    }

    fn next_time(&self, now: u64) -> u64 {
        let connections = self.connections.iter().flatten().flat_map(|slot| [slot.tcp.wake_at(), slot.orphan]).flatten();
        let waiting = self.waiting.iter().map(|(_, _, next, _)| *next);
        let lookups = self.lookups.iter().filter(|(question, _)| question.answer.is_none()).map(|(question, _)| question.next);
        let pings = self.pings.iter().filter(|(question, _)| question.answer.is_none()).map(|(question, _)| question.next);
        let next = connections.chain(waiting).chain(lookups).chain(pings).chain([self.dhcp.next, now + 60_000]).min();
        next.unwrap_or(now).max(now + 1)
    }

    /// Dá às ligações a oportunidade de mandar o que têm, e enterra as que acabaram.
    fn pump(&mut self, now: u64) {
        let Some(address) = self.address else { return };
        let mut segments = Vec::new();
        for index in 0..self.connections.len() {
            let Some(slot) = &mut self.connections[index] else { continue };
            slot.tcp.send(now, &mut segments);
            let to = slot.tcp.remote.0;
            if let Some(until) = slot.orphan {
                // Se ficou algo por ler ou demora demais, o outro lado tem de saber
                // que já não está cá ninguém.
                if slot.tcp.has_data() || now >= until {
                    segments.extend(slot.tcp.abort());
                }
                if slot.tcp.state == State::Closed {
                    self.connections[index] = None;
                }
            }
            for segment in segments.drain(..) {
                self.send_packet(to, segment.write(address.ip, to), now);
            }
        }
    }

    // ---- Endereço (DHCP) ----

    fn tick_dhcp(&mut self, now: u64) {
        if self.dhcp.expires.is_some_and(|expires| now >= expires) {
            self.lose_address();
        }
        if now < self.dhcp.next {
            return;
        }
        if self.dhcp.tries >= MAX_RETRIES && self.address.is_none() {
            // Quem ofereceu já não responde: começa-se do princípio.
            self.dhcp.offer = None;
        }
        let kind = if self.dhcp.offer.is_some() { REQUEST } else { DISCOVER };
        self.dhcp.next = now + (RETRY << self.dhcp.tries.min(5));
        self.dhcp.tries += 1;
        self.send_dhcp(kind);
    }

    fn lose_address(&mut self) {
        self.address = None;
        self.dhcp = Dhcp { code: self.random() as u32, offer: None, tries: 0, next: 0, expires: None, renewing: false };
        for slot in self.connections.iter_mut().flatten() {
            let _ = slot.tcp.abort();
            slot.tcp.error.get_or_insert(tcp::Error::Reset);
        }
    }

    /// Pede um endereço novo a quem o dá na rede, mesmo que já se tenha um.
    pub fn renew(&mut self, now: u64) {
        let expires = self.dhcp.expires;
        self.dhcp = Dhcp { code: self.random() as u32, offer: None, tries: 0, next: now, expires, renewing: true };
        self.tick_dhcp(now);
    }

    /// Ainda se está à espera da resposta a um `renew`?
    pub fn renewing(&self) -> bool {
        self.dhcp.renewing
    }

    fn send_dhcp(&mut self, kind: u8) {
        let mut data = Vec::with_capacity(300);
        data.extend([1, 1, 6, 0]);
        data.extend(self.dhcp.code.to_be_bytes());
        // A resposta pode vir para toda a gente: ainda não temos endereço.
        data.extend([0, 0, 0x80, 0]);
        data.extend([0; 16]);
        data.extend(self.mac);
        data.extend([0; 10 + 64 + 128]);
        data.extend(DHCP_MAGIC);
        data.extend([53, 1, kind]);
        if let Some((ip, server)) = self.dhcp.offer {
            data.extend([50, 4]);
            data.extend(ip);
            data.extend([54, 4]);
            data.extend(server);
        }
        // Quer-se saber a máscara, a porta de saída e o servidor de nomes.
        data.extend([55, 3, 1, 3, 6, 12, 6]);
        data.extend(b"vibeOS");
        data.push(255);
        data.resize(data.len().max(300), 0);
        let packet = wire::make_udp(([0; 4], DHCP_CLIENT), (EVERYWHERE, DHCP_SERVER), &data);
        self.out.push_back(wire::make_ethernet(self.mac, EVERYONE, wire::IPV4, &packet));
    }

    fn read_dhcp(&mut self, data: &[u8], now: u64) -> Option<()> {
        let for_us = data.first()? == &2 && wire::u32_at(data, 4)? == self.dhcp.code && data.get(28..34)? == self.mac;
        if !for_us || data.get(236..240)? != DHCP_MAGIC {
            return None;
        }
        let ip: Ip = data.get(16..20)?.try_into().ok()?;
        let option = |wanted: u8| {
            let mut rest = &data[240..];
            while let [kind, after @ ..] = rest {
                if *kind == 0 {
                    rest = after;
                    continue;
                }
                let len = usize::from(*after.first()?);
                let value = after.get(1..1 + len)?;
                if *kind == wanted {
                    return Some(value);
                }
                rest = &after[1 + len..];
            }
            None
        };
        let ip_option = |wanted| option(wanted).and_then(|value| Ip::try_from(value.get(..4)?).ok());
        match (option(53)?.first()?, self.dhcp.offer) {
            (&OFFER, None) => {
                self.dhcp.offer = Some((ip, ip_option(54)?));
                self.dhcp.tries = 0;
                self.dhcp.next = now;
                self.tick_dhcp(now);
            }
            (&ACCEPTED, Some((offered, server))) if offered == ip && ip_option(54) == Some(server) => {
                let seconds = option(51).and_then(|value| wire::u32_at(value, 0)).unwrap_or(3_600).max(60);
                let life = u64::from(seconds) * 1_000;
                let address = Address {
                    ip,
                    mask: ip_option(1).unwrap_or([255, 255, 255, 0]),
                    gateway: ip_option(3),
                    dns: ip_option(6).map(|ip| (ip, DNS)),
                };
                self.address = Some(address);
                // A meio do prazo pede-se para continuar com o mesmo.
                self.dhcp.next = now + life / 2;
                self.dhcp.expires = Some(now + life);
                self.dhcp.tries = 0;
                self.dhcp.renewing = false;
            }
            (&REFUSED, Some(_)) => {
                self.lose_address();
                self.dhcp.next = now + RETRY;
            }
            _ => {}
        }
        Some(())
    }

    // ---- Nomes (DNS) ----

    fn dns(&self) -> Option<(Ip, u16)> {
        self.chosen_dns.or(self.address?.dns)
    }

    fn new_question<T>(&mut self, next: u64) -> Question<T> {
        // O número também vai nos pings, e não deve calhar em nenhum que já houve.
        self.next_id = self.next_id.wrapping_add(1);
        Question { id: self.next_id, tries: 0, next, answer: None }
    }

    /// Procura o endereço de um nome. A resposta vem de `resolved`.
    pub fn resolve(&mut self, name: &str, now: u64) -> u32 {
        let mut question = self.new_question(now);
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        let known = self.names.iter().find(|(other, ..)| *other == name).map(|(_, ip, _)| *ip);
        question.answer = if let Some(ip) = parse_ip(&name).or(known) {
            Some(Ok(ip))
        } else if self.dns().is_none() || self.address.is_none() {
            Some(Err(Error::NotReady))
        } else if !is_good_name(&name) {
            Some(Err(Error::NoSuchName))
        } else {
            None
        };
        let id = question.id;
        let lookup = Lookup { name, port: self.free_port(), code: self.random() as u16 };
        self.lookups.push((question, lookup));
        self.tick(now);
        id
    }

    fn send_lookup(&mut self, index: usize, now: u64) {
        let (Some(dns), Some(address)) = (self.dns(), self.address) else { return };
        let lookup = &self.lookups[index].1;
        let mut data = Vec::new();
        data.extend(lookup.code.to_be_bytes());
        // Uma pergunta, e que o servidor trate de a seguir até ao fim.
        data.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        for part in lookup.name.split('.') {
            data.push(part.len() as u8);
            data.extend(part.bytes());
        }
        data.extend([0, 0, 1, 0, 1]);
        let packet = wire::make_udp((address.ip, lookup.port), dns, &data);
        self.send_packet(dns.0, packet, now);
    }

    /// A resposta de `resolve`, uma só vez. `None` se ainda não chegou.
    pub fn resolved(&mut self, id: u32) -> Option<Result<Ip, Error>> {
        take_answer(&mut self.lookups, id)
    }

    // ---- Ping ----

    pub fn ping(&mut self, to: Ip, timeout: u64, now: u64) -> Result<u32, Error> {
        let mine = self.address.ok_or(Error::NotReady)?.ip;
        let question = self.new_question(now + timeout);
        let id = question.id;
        self.pings.push((question, Ping { to, sent: now }));
        let mut data = Vec::from([8, 0, 0, 0]);
        data.extend(id.to_be_bytes());
        data.extend(b"vibeOS");
        self.send_icmp(mine, to, data, now);
        Ok(id)
    }

    /// Quantos milissegundos demorou a resposta.
    pub fn pinged(&mut self, id: u32) -> Option<Result<u64, Error>> {
        take_answer(&mut self.pings, id)
    }

    /// Ninguém vai buscar a resposta a esta pergunta.
    pub fn forget(&mut self, id: u32) {
        self.lookups.retain(|(question, _)| question.id != id);
        self.pings.retain(|(question, _)| question.id != id);
    }

    // ---- Ligações (TCP) ----

    fn free_port(&mut self) -> u16 {
        loop {
            let port = 49_152 + (self.random() % 16_384) as u16;
            let used = self.connections.iter().flatten().any(|slot| slot.tcp.local == port)
                || self.lookups.iter().any(|(_, lookup)| lookup.port == port);
            if !used {
                return port;
            }
        }
    }

    fn keep(&mut self, connection: Tcp) -> Option<usize> {
        // Se não houver lugar, uma que só está à espera de atrasados dá o dela.
        let lingers = |slot: &Slot| slot.orphan.is_some() && slot.tcp.state == State::Lingering;
        let index = self.connections.iter().position(Option::is_none);
        let index = index.or_else(|| self.connections.iter().flatten().position(lingers))?;
        self.connections[index] = Some(Slot { tcp: connection, orphan: None });
        Some(index)
    }

    /// Começa a ligar. O número serve para tudo o resto, até `drop_connection`.
    pub fn connect(&mut self, to: Ip, port: u16, now: u64) -> Result<usize, Error> {
        if self.address.is_none() {
            return Err(Error::NotReady);
        }
        let (local, first) = (self.free_port(), self.random() as u32);
        let index = self.keep(Tcp::call(local, (to, port), first)).ok_or(Error::TooMany)?;
        self.pump(now);
        Ok(index)
    }

    pub fn connection(&mut self, index: usize) -> Option<&mut Tcp> {
        self.connections.get_mut(index)?.as_mut().map(|slot| &mut slot.tcp)
    }

    /// Manda o que se tiver escrito numa ligação.
    pub fn flush(&mut self, now: u64) {
        self.pump(now);
    }

    /// Já ninguém usa esta ligação. O que falta mandar ainda vai, e depois acaba.
    pub fn drop_connection(&mut self, index: usize, now: u64) {
        const PATIENCE: u64 = 30_000;
        if self.address.is_none() {
            self.connections[index] = None;
        } else if let Some(slot) = &mut self.connections[index] {
            slot.tcp.close();
            slot.orphan = Some(now + PATIENCE);
            self.pump(now);
        }
    }

    pub fn listen(&mut self, port: u16) -> bool {
        let free = !self.listeners.iter().any(|(other, _)| *other == port);
        if free {
            self.listeners.push((port, Vec::new()));
        }
        free
    }

    pub fn stop_listening(&mut self, port: u16, now: u64) {
        if let Some(index) = self.listeners.iter().position(|(other, _)| *other == port) {
            for connection in self.listeners.remove(index).1 {
                self.drop_connection(connection, now);
            }
        }
    }

    /// Uma ligação nova a esta porta, já pronta a usar.
    pub fn accept(&mut self, port: u16) -> Option<usize> {
        let (_, waiting) = self.listeners.iter_mut().find(|(other, _)| *other == port)?;
        let connections = &mut self.connections;
        waiting.retain(|index| {
            let alive = connections[*index].as_ref().is_some_and(|slot| slot.tcp.state != State::Closed);
            if !alive {
                connections[*index] = None;
            }
            alive
        });
        let ready = waiting.iter().position(|index| connections[*index].as_ref().is_some_and(|slot| slot.tcp.is_connected()))?;
        Some(waiting.remove(ready))
    }

    fn read_tcp(&mut self, from: Ip, segment: &Segment, now: u64) {
        let remote = (from, segment.from);
        let found = self.connections.iter_mut().flatten().map(|slot| &mut slot.tcp).find(|connection| {
            connection.remote == remote && connection.local == segment.to && connection.state != State::Closed
        });
        if let Some(connection) = found {
            return connection.receive(segment, now);
        }
        const MAX_BACKLOG: usize = 8;
        let is_call = segment.has(wire::SYN) && segment.flags & (wire::ACK | wire::RST | wire::FIN) == 0;
        let listener = self.listeners.iter().position(|(port, waiting)| *port == segment.to && waiting.len() < MAX_BACKLOG);
        if let (true, Some(listener)) = (is_call, listener) {
            let first = self.random() as u32;
            if let Some(index) = self.keep(Tcp::answer(from, segment, first)) {
                self.listeners[listener].1.push(index);
                return;
            }
        }
        if let (Some(refusal), Some(address)) = (tcp::refuse(segment), self.address) {
            self.send_packet(from, refusal.write(address.ip, from), now);
        }
    }
}

impl<T> Question<T> {
    /// Está na altura de (voltar a) perguntar? Desiste ao fim de algumas vezes.
    fn is_due(&mut self, now: u64) -> bool {
        if self.answer.is_some() || now < self.next {
            return false;
        }
        if self.tries >= MAX_RETRIES {
            self.answer = Some(Err(Error::NoAnswer));
            return false;
        }
        self.next = now + (RETRY << self.tries);
        self.tries += 1;
        true
    }
}

fn take_answer<T: Copy, D>(questions: &mut Vec<(Question<T>, D)>, id: u32) -> Option<Result<T, Error>> {
    let index = questions.iter().position(|(question, _)| question.id == id)?;
    let answer = questions[index].0.answer?;
    questions.swap_remove(index);
    Some(answer)
}

const DHCP_MAGIC: [u8; 4] = [99, 130, 83, 99];
const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACCEPTED: u8 = 5;
const REFUSED: u8 = 6;

/// "10.0.2.15" passa a quatro números.
pub fn parse_ip(text: &str) -> Option<Ip> {
    let mut parts = text.split('.');
    let mut ip = [0; 4];
    for part in &mut ip {
        let text = parts.next()?;
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *part = text.parse().ok()?;
    }
    parts.next().is_none().then_some(ip)
}

fn is_good_name(name: &str) -> bool {
    let good = |letter: u8| letter.is_ascii_alphanumeric() || letter == b'-' || letter == b'_';
    name.len() <= 253 && name.split('.').all(|part| (1..=63).contains(&part.len()) && part.bytes().all(good))
}

/// Salta um nome numa resposta DNS. Só interessa onde acaba.
fn skip_name(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match *data.get(at)? {
            0 => return Some(at + 1),
            // O resto do nome está noutro sítio.
            byte if byte >= 0xc0 => return Some(at + 2),
            byte if byte < 64 => at += 1 + usize::from(byte),
            _ => return None,
        }
    }
}

/// A resposta e quantos segundos vale. `None` se não for a resposta a esta pergunta.
fn read_dns(data: &[u8], lookup: &Lookup) -> Option<(Result<Ip, Error>, u32)> {
    let flags = wire::u16_at(data, 2)?;
    if wire::u16_at(data, 0)? != lookup.code || flags & 0x8000 == 0 || wire::u16_at(data, 4)? != 1 {
        return None;
    }
    // A pergunta vem repetida: se não for a nossa, alguém está a inventar.
    let mut at = 12;
    for part in lookup.name.split('.') {
        let len = usize::from(*data.get(at)?);
        if len != part.len() || !data.get(at + 1..at + 1 + len)?.eq_ignore_ascii_case(part.as_bytes()) {
            return None;
        }
        at += 1 + len;
    }
    at = skip_name(data, at)? + 4;
    match flags & 15 {
        0 => {}
        3 => return Some((Err(Error::NoSuchName), 0)),
        _ => return Some((Err(Error::NoAnswer), 0)),
    }
    for _ in 0..wire::u16_at(data, 6)? {
        at = skip_name(data, at)?;
        let (kind, class) = (wire::u16_at(data, at)?, wire::u16_at(data, at + 2)?);
        let (life, len) = (wire::u32_at(data, at + 4)?, usize::from(wire::u16_at(data, at + 8)?));
        let value = data.get(at + 10..at + 10 + len)?;
        if let (1, 1, Ok(ip)) = (kind, class, Ip::try_from(value)) {
            return Some((Ok(ip), life));
        }
        at += 10 + len;
    }
    // O nome existe, mas não tem endereço destes.
    Some((Err(Error::NoSuchName), 0))
}
