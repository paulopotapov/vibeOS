//! O formato dos pacotes: como se escrevem e como se leem. O que chega da rede pode
//! ser qualquer coisa, por isso cada leitura confirma o tamanho.

use alloc::vec::Vec;

pub type Mac = [u8; 6];
pub type Ip = [u8; 4];

pub const EVERYONE: Mac = [0xff; 6];
pub const EVERYWHERE: Ip = [255; 4];

pub const IPV4: u16 = 0x0800;
pub const ARP: u16 = 0x0806;
pub const ICMP: u8 = 1;
pub const TCP: u8 = 6;
pub const UDP: u8 = 17;

const ETHERNET_HEADER: usize = 14;
const IP_HEADER: usize = 20;
/// O maior pacote que cabe na rede, sem o cabeçalho Ethernet.
pub const MTU: usize = 1500;
/// Quanto sobra para dados num pacote TCP.
pub const MAX_SEGMENT: usize = MTU - IP_HEADER - TCP_HEADER;
const TCP_HEADER: usize = 20;

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn bytes_at<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at + N)?.try_into().ok()
}

/// A soma de controlo da Internet: 16 bits de cada vez, com o que transborda a
/// voltar ao princípio.
fn sum(start: u32, data: &[u8]) -> u32 {
    let mut total = start;
    for pair in data.chunks(2) {
        total += u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0));
        total = (total & 0xffff) + (total >> 16);
    }
    total
}

pub fn checksum(start: u32, data: &[u8]) -> u16 {
    !(sum(start, data) as u16)
}

/// UDP e TCP somam também de onde vem e para onde vai.
fn pseudo_header(from: Ip, to: Ip, protocol: u8, len: usize) -> u32 {
    sum(sum(u32::from(protocol) + len as u32, &from), &to)
}

/// Um pacote Ethernet: quem mandou, para quem, tipo e o resto.
pub fn ethernet(frame: &[u8]) -> Option<(Mac, Mac, u16, &[u8])> {
    Some((bytes_at(frame, 6)?, bytes_at(frame, 0)?, u16_at(frame, 12)?, &frame[ETHERNET_HEADER..]))
}

pub fn make_ethernet(from: Mac, to: Mac, kind: u16, content: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(ETHERNET_HEADER + content.len());
    frame.extend(to);
    frame.extend(from);
    frame.extend(kind.to_be_bytes());
    frame.extend(content);
    frame
}

/// "Quem tem este IP?" e a resposta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arp {
    pub is_reply: bool,
    pub from: (Mac, Ip),
    pub to: (Mac, Ip),
}

impl Arp {
    pub fn read(data: &[u8]) -> Option<Self> {
        // Ethernet, IPv4, endereços de 6 e de 4 bytes.
        if data.get(..6)? != [0, 1, 8, 0, 6, 4] {
            return None;
        }
        let is_reply = match u16_at(data, 6)? {
            1 => false,
            2 => true,
            _ => return None,
        };
        Some(Self { is_reply, from: (bytes_at(data, 8)?, bytes_at(data, 14)?), to: (bytes_at(data, 18)?, bytes_at(data, 24)?) })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut data = Vec::from([0, 1, 8, 0, 6, 4, 0, if self.is_reply { 2 } else { 1 }]);
        for (mac, ip) in [self.from, self.to] {
            data.extend(mac);
            data.extend(ip);
        }
        data
    }
}

pub struct Packet<'a> {
    pub from: Ip,
    pub to: Ip,
    pub protocol: u8,
    pub content: &'a [u8],
}

impl<'a> Packet<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let first = *data.first()?;
        let header = usize::from(first & 15) * 4;
        let total = usize::from(u16_at(data, 2)?);
        if first >> 4 != 4 || header < IP_HEADER || total < header || checksum(0, data.get(..header)?) != 0 {
            return None;
        }
        // Pacotes aos bocados não se juntam: hoje em dia quase ninguém os manda.
        if u16_at(data, 6)? & 0x3fff != 0 {
            return None;
        }
        Some(Self { from: bytes_at(data, 12)?, to: bytes_at(data, 16)?, protocol: data[9], content: data.get(header..total)? })
    }
}

pub fn make_packet(from: Ip, to: Ip, protocol: u8, content: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(IP_HEADER + content.len());
    data.extend([0x45, 0]);
    data.extend(((IP_HEADER + content.len()) as u16).to_be_bytes());
    // Nunca se parte pelo caminho, 64 passagens no máximo.
    data.extend([0, 0, 0x40, 0, 64, protocol, 0, 0]);
    data.extend(from);
    data.extend(to);
    let check = checksum(0, &data);
    data[10..12].copy_from_slice(&check.to_be_bytes());
    data.extend(content);
    data
}

/// Porta de origem, porta de destino e dados.
pub fn read_udp<'a>(packet: &Packet<'a>) -> Option<(u16, u16, &'a [u8])> {
    let data = packet.content;
    let data = data.get(..usize::from(u16_at(data, 4)?))?;
    // Zero quer dizer que quem mandou não fez a soma.
    let good = u16_at(data, 6)? == 0 || checksum(pseudo_header(packet.from, packet.to, UDP, data.len()), data) == 0;
    good.then_some((u16_at(data, 0)?, u16_at(data, 2)?, data.get(8..)?))
}

pub fn make_udp(from: (Ip, u16), to: (Ip, u16), content: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(8 + content.len());
    data.extend(from.1.to_be_bytes());
    data.extend(to.1.to_be_bytes());
    data.extend(((8 + content.len()) as u16).to_be_bytes());
    data.extend([0, 0]);
    data.extend(content);
    let check = match checksum(pseudo_header(from.0, to.0, UDP, data.len()), &data) {
        0 => 0xffff,
        check => check,
    };
    data[6..8].copy_from_slice(&check.to_be_bytes());
    make_packet(from.0, to.0, UDP, &data)
}

pub const FIN: u8 = 1;
pub const SYN: u8 = 2;
pub const RST: u8 = 4;
pub const PSH: u8 = 8;
pub const ACK: u8 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segment {
    pub from: u16,
    pub to: u16,
    pub sequence: u32,
    pub acknowledge: u32,
    pub flags: u8,
    pub window: u16,
    /// O maior segmento que o outro lado aceita, se o disser.
    pub max_segment: Option<u16>,
    pub data: Vec<u8>,
}

impl Segment {
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    pub fn read(packet: &Packet) -> Option<Self> {
        let data = packet.content;
        let header = usize::from(*data.get(12)? >> 4) * 4;
        if header < TCP_HEADER || checksum(pseudo_header(packet.from, packet.to, TCP, data.len()), data) != 0 {
            return None;
        }
        let mut max_segment = None;
        let mut options = data.get(TCP_HEADER..header)?;
        while let [kind, rest @ ..] = options {
            options = match (kind, rest) {
                (0, _) => break,
                (1, rest) => rest,
                (_, [len, ..]) if *len >= 2 && usize::from(*len) <= options.len() => {
                    if (*kind, *len) == (2, 4) {
                        max_segment = u16_at(options, 2);
                    }
                    &options[usize::from(*len)..]
                }
                _ => break,
            };
        }
        Some(Self {
            from: u16_at(data, 0)?,
            to: u16_at(data, 2)?,
            sequence: u32_at(data, 4)?,
            acknowledge: u32_at(data, 8)?,
            flags: data[13],
            window: u16_at(data, 14)?,
            max_segment,
            data: Vec::from(&data[header..]),
        })
    }

    pub fn write(&self, from: Ip, to: Ip) -> Vec<u8> {
        let mut data = Vec::with_capacity(TCP_HEADER + 4 + self.data.len());
        data.extend(self.from.to_be_bytes());
        data.extend(self.to.to_be_bytes());
        data.extend(self.sequence.to_be_bytes());
        data.extend(self.acknowledge.to_be_bytes());
        data.extend([if self.max_segment.is_some() { 6 << 4 } else { 5 << 4 }, self.flags]);
        data.extend(self.window.to_be_bytes());
        data.extend([0; 4]);
        if let Some(size) = self.max_segment {
            data.extend([2, 4]);
            data.extend(size.to_be_bytes());
        }
        data.extend(&self.data);
        let check = checksum(pseudo_header(from, to, TCP, data.len()), &data);
        data[16..18].copy_from_slice(&check.to_be_bytes());
        make_packet(from, to, TCP, &data)
    }
}
