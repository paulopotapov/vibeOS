//! Certificados: quem diz que esta chave é deste site, e porque se há de acreditar.
//!
//! Só serve o que se percebe até ao fim. Um certificado com uma condição obrigatória
//! que não se conhece é recusado.

use alloc::vec::Vec;

use crate::crypto::hash::Hash;
use crate::crypto::signature::{self, Curve, RsaKey};

/// Lê uma lista de valores ASN.1 (DER), um a um.
#[derive(Clone, Copy)]
struct Der<'a>(&'a [u8]);

const INTEGER: u8 = 0x02;
const BITS: u8 = 0x03;
const BYTES: u8 = 0x04;
const OBJECT: u8 = 0x06;
const SEQUENCE: u8 = 0x30;

impl<'a> Der<'a> {
    /// O tipo, o que tem dentro e tudo junto.
    fn any(&mut self) -> Option<(u8, &'a [u8], &'a [u8])> {
        let data = self.0;
        let (tag, first) = (*data.first()?, usize::from(*data.get(1)?));
        let (start, len) = match first {
            0..=0x7f => (2, first),
            0x81..=0x83 => {
                let start = 2 + first - 0x80;
                (start, data.get(2..start)?.iter().fold(0, |len, byte| len << 8 | usize::from(*byte)))
            }
            _ => return None,
        };
        let whole = data.get(..start + len)?;
        self.0 = &data[start + len..];
        Some((tag, &whole[start..], whole))
    }

    fn get(&mut self, wanted: u8) -> Option<&'a [u8]> {
        self.any().filter(|(tag, ..)| *tag == wanted).map(|(_, inside, _)| inside)
    }

    fn inside(&mut self, wanted: u8) -> Option<Der<'a>> {
        self.get(wanted).map(Der)
    }

    /// Avança só se o próximo for deste tipo.
    fn maybe(&mut self, wanted: u8) -> Option<&'a [u8]> {
        if self.0.first() == Some(&wanted) { self.get(wanted) } else { None }
    }

    fn end(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

/// Um número inteiro que não é negativo.
fn number(data: &[u8]) -> Option<&[u8]> {
    data.first().is_some_and(|first| *first < 0x80).then_some(data)
}

fn serial_number(data: &[u8]) -> Option<&[u8]> {
    let bytes = number(data)?;
    if bytes.len() > 1 && bytes[0] == 0 && bytes[1] < 128 {
        return None;
    }
    Some(bytes)
}

/// Bits que ocupam bytes certos.
fn whole_bits(data: &[u8]) -> Option<&[u8]> {
    data.strip_prefix(&[0])
}

const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1];
const EC: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1];
const EC_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
const EC_P384: &[u8] = &[0x2b, 0x81, 0x04, 0, 0x22];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Rsa(RsaKey),
    Ec(Curve, Vec<u8>),
}

impl Key {
    pub fn parse(info: &[u8]) -> Option<Self> {
        let mut info = Der(info);
        let mut fields = info.inside(SEQUENCE)?;
        let mut kind = fields.inside(SEQUENCE)?;
        let bits = whole_bits(fields.get(BITS)?)?;
        match kind.get(OBJECT)? {
            RSA => {
                let mut key = Der(bits).inside(SEQUENCE)?;
                let modulus = Vec::from(number(key.get(INTEGER)?)?);
                Some(Key::Rsa(RsaKey { modulus, exponent: Vec::from(number(key.get(INTEGER)?)?) }))
            }
            EC => {
                let curve = match kind.get(OBJECT)? {
                    EC_P256 => Curve::P256,
                    EC_P384 => Curve::P384,
                    _ => return None,
                };
                Some(Key::Ec(curve, Vec::from(bits)))
            }
            _ => None,
        }
    }

    /// As assinaturas ECDSA vêm como dois números em ASN.1.
    pub fn check_ecdsa(&self, hash: Hash, data: &[u8], signature: &[u8]) -> bool {
        let Key::Ec(curve, point) = self else { return false };
        let numbers = || {
            let mut outer = Der(signature);
            let mut fields = outer.inside(SEQUENCE)?;
            outer.end()?;
            let numbers = (number(fields.get(INTEGER)?)?, number(fields.get(INTEGER)?)?);
            fields.end()?;
            Some(numbers)
        };
        numbers().is_some_and(|(r, s)| signature::check_ecdsa(*curve, point, hash, data, r, s))
    }
}

/// Como uma autoridade assinou um certificado.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Signed {
    Rsa(Hash),
    Ecdsa(Hash),
}

impl Signed {
    fn parse(mut algorithm: Der) -> Option<Self> {
        match algorithm.get(OBJECT)? {
            [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, kind] => Some(Signed::Rsa(match kind {
                11 => Hash::Sha256,
                12 => Hash::Sha384,
                13 => Hash::Sha512,
                _ => return None,
            })),
            [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, kind] => Some(Signed::Ecdsa(match kind {
                2 => Hash::Sha256,
                3 => Hash::Sha384,
                4 => Hash::Sha512,
                _ => return None,
            })),
            _ => None,
        }
    }
}

/// Segundos desde 1970 de uma data como "20261225143000Z".
fn seconds(digits: &[u8]) -> Option<u64> {
    let digits = digits.strip_suffix(b"Z")?;
    if digits.len() != 14 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let part = |start: usize, len: usize| digits[start..start + len].iter().fold(0u64, |all, digit| all * 10 + u64::from(digit - b'0'));
    let (year, month, day) = (part(0, 4), part(4, 2), part(6, 2));
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) || part(8, 2) > 23 || part(10, 2) > 59 || part(12, 2) > 59 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > last {
        return None;
    }
    // O ano começa em março, para o 29 de fevereiro ficar no fim.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1 - 719_468;
    Some(days * 86_400 + part(8, 2) * 3_600 + part(10, 2) * 60 + part(12, 2))
}

fn time(der: &mut Der) -> Option<u64> {
    match der.any()? {
        (0x17, text, _) => {
            // Só com dois algarismos, o ano vai de 1950 a 2049.
            let century: &[u8] = if *text.first()? >= b'5' { b"19" } else { b"20" };
            seconds(&[century, text].concat())
        }
        (0x18, text, _) => seconds(text),
        _ => None,
    }
}

pub struct Certificate<'a> {
    /// A parte que foi assinada.
    body: &'a [u8],
    signed: Signed,
    signature: &'a [u8],
    serial: &'a [u8],
    issuer: &'a [u8],
    can_sign_crl: bool,
    subject: &'a [u8],
    from: u64,
    until: u64,
    pub key: Key,
    /// Pode assinar outros certificados, e com quantos pelo meio.
    is_authority: bool,
    max_between: Option<usize>,
    can_sign: bool,
    can_certify: bool,
    for_servers: bool,
    /// Os nomes dos sites, em ASN.1.
    names: &'a [u8],
}

impl<'a> Certificate<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        let mut outer = Der(data);
        let mut parts = outer.inside(SEQUENCE)?;
        outer.end()?;
        let (tag, inside, body) = parts.any()?;
        let algorithm = parts.get(SEQUENCE)?;
        let signature = whole_bits(parts.get(BITS)?)?;
        parts.end()?;
        if tag != SEQUENCE {
            return None;
        }
        let mut fields = Der(inside);
        // Só a versão 3 diz o que se pode fazer com o certificado.
        if fields.get(0xa0)? != [INTEGER, 1, 2] {
            return None;
        }
        let serial = serial_number(fields.get(INTEGER)?)?;
        if fields.get(SEQUENCE)? != algorithm {
            return None;
        }
        let issuer = fields.get(SEQUENCE)?;
        let mut dates = fields.inside(SEQUENCE)?;
        let (from, until) = (time(&mut dates)?, time(&mut dates)?);
        dates.end()?;
        let subject = fields.get(SEQUENCE)?;
        let (_, _, key) = fields.any()?;
        let mut certificate = Self {
            body,
            signed: Signed::parse(Der(algorithm))?,
            signature,
            issuer,
            serial,
            can_sign_crl: true,
            subject,
            from,
            until,
            key: Key::parse(key)?,
            is_authority: false,
            max_between: None,
            can_sign: true,
            can_certify: true,
            for_servers: true,
            names: &[],
        };
        fields.maybe(0x81);
        fields.maybe(0x82);
        if let Some(extensions) = fields.maybe(0xa3) {
            let mut wrapper = Der(extensions);
            let mut list = wrapper.inside(SEQUENCE)?;
            wrapper.end()?;
            let mut seen = alloc::collections::BTreeSet::new();
            while list.end().is_none() {
                let mut extension = list.inside(SEQUENCE)?;
                let oid = extension.get(OBJECT)?;
                if !seen.insert(oid) {
                    return None;
                }
                certificate.extension(oid, extension)?;
            }
        }
        fields.end()?;
        Some(certificate)
    }

    fn extension(&mut self, name: &[u8], mut extension: Der<'a>) -> Option<()> {
        let critical = extension.maybe(0x01).is_some_and(|value| value != [0]);
        let mut value = Der(extension.get(BYTES)?);
        extension.end()?;
        match name {
            // O que é: uma autoridade, ou só um site.
            [0x55, 0x1d, 0x13] => {
                let mut fields = value.inside(SEQUENCE)?;
                self.is_authority = fields.maybe(0x01).is_some_and(|value| value != [0]);
                self.max_between = match fields.maybe(INTEGER) {
                    Some(&[count]) if count < 0x80 => Some(count.into()),
                    Some(_) => return None,
                    None => None,
                };
                fields.end()?;
            }
            // Para que serve a chave.
            [0x55, 0x1d, 0x0f] => {
                let uses = *value.get(BITS)?.get(1)?;
                self.can_sign = uses & 0x80 != 0;
                self.can_certify = uses & 0x04 != 0;
                self.can_sign_crl = uses & 0x02 != 0;
            }
            [0x55, 0x1d, 0x25] => {
                let mut uses = value.inside(SEQUENCE)?;
                self.for_servers = false;
                while uses.end().is_none() {
                    // Atender em https, ou qualquer coisa.
                    let server: [&[u8]; 2] = [&[0x2b, 6, 1, 5, 5, 7, 3, 1], &[0x55, 0x1d, 0x25, 0]];
                    self.for_servers |= server.contains(&uses.get(OBJECT)?);
                }
            }
            [0x55, 0x1d, 0x11] => self.names = value.get(SEQUENCE)?,
            // Limites aos nomes: não os sabemos cumprir, por isso não serve.
            [0x55, 0x1d, 0x1e] => return None,
            // Regras da autoridade, que não mudam nada aqui.
            [0x55, 0x1d, 0x20] => return Some(()),
            _ if critical => return None,
            _ => return Some(()),
        }
        value.end()
    }

    fn signed_by(&self, key: &Key, crls: &[Vec<u8>], now: u64, crl_sign: bool) -> bool {
        if !self.signature_ok(key) {
            return false;
        }
        crls.iter().all(|raw| self.allowed_by_crl(raw, key, now, crl_sign) == Some(true))
    }

    // Listas locais DER diretas e completas. Sem lista para este emissor,
    // o estado é desconhecido. Uma lista instalada nunca é ignorada por erro.
    fn allowed_by_crl(&self, raw: &[u8], key: &Key, now: u64, crl_sign: bool) -> Option<bool> {
        let mut outer = Der(raw);
        let mut parts = outer.inside(SEQUENCE)?;
        outer.end()?;
        let (SEQUENCE, body, signed) = parts.any()? else { return None };
        let algorithm = parts.get(SEQUENCE)?;
        let signature = whole_bits(parts.get(BITS)?)?;
        parts.end()?;
        let mut fields = Der(body);
        if fields.maybe(INTEGER).is_some_and(|version| version != [1]) || fields.get(SEQUENCE)? != algorithm {
            return None;
        }
        if fields.get(SEQUENCE)? != self.issuer {
            return Some(true);
        }
        if !crl_sign || time(&mut fields)? > now || time(&mut fields)? <= now {
            return None;
        }
        let valid = match (Signed::parse(Der(algorithm))?, key) {
            (Signed::Rsa(hash), Key::Rsa(rsa)) => rsa.check_pkcs1(hash, signed, signature),
            (Signed::Ecdsa(hash), Key::Ec(..)) => key.check_ecdsa(hash, signed, signature),
            _ => false,
        };
        if !valid {
            return None;
        }
        if let Some(entries) = fields.maybe(SEQUENCE) {
            let mut list = Der(entries);
            while list.end().is_none() {
                let mut entry = list.inside(SEQUENCE)?;
                let serial = serial_number(entry.get(INTEGER)?)?;
                time(&mut entry)?;
                if serial == self.serial {
                    return Some(false);
                }
                if let Some(extra) = entry.maybe(SEQUENCE) {
                    crl_extensions(Der(extra))?;
                }
                entry.end()?;
            }
        }
        if let Some(extra) = fields.maybe(0xa0) {
            let mut wrapper = Der(extra);
            crl_extensions(wrapper.inside(SEQUENCE)?)?;
            wrapper.end()?;
        }
        fields.end()?;
        Some(true)
    }

    fn signature_ok(&self, key: &Key) -> bool {
        match (self.signed, key) {
            (Signed::Rsa(hash), Key::Rsa(key)) => key.check_pkcs1(hash, self.body, self.signature),
            (Signed::Ecdsa(hash), Key::Ec(..)) => key.check_ecdsa(hash, self.body, self.signature),
            _ => false,
        }
    }

    fn is_current(&self, now: u64) -> bool {
        (self.from..=self.until).contains(&now)
    }

    /// Se este certificado fala deste site. Só contam os nomes da lista própria.
    fn is_for(&self, host: &str) -> bool {
        let ip = ip(host);
        let mut names = Der(self.names);
        while let Some((tag, name, _)) = names.any() {
            let good = match (tag, ip) {
                (0x82, None) => matches(name, host),
                (0x87, Some(ip)) => name == ip,
                _ => false,
            };
            if good {
                return true;
            }
        }
        false
    }
}

// Sem listas delta, indiretas ou limitadas a um ponto de distribuição.
fn crl_extensions(mut extensions: Der) -> Option<()> {
    while extensions.end().is_none() {
        let mut item = extensions.inside(SEQUENCE)?;
        if matches!(item.get(OBJECT)?, [0x55, 0x1d, 27 | 28 | 29]) || item.maybe(1).is_some_and(|flag| flag != [0]) {
            return None;
        }
        item.get(BYTES)?;
        item.end()?;
    }
    Some(())
}

fn ip(host: &str) -> Option<[u8; 4]> {
    let mut parts = host.split('.');
    let mut ip = [0; 4];
    for byte in &mut ip {
        *byte = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(ip)
}

/// `*.casa.pt` serve para `a.casa.pt`, mas não para `casa.pt` nem para `a.b.casa.pt`.
fn matches(pattern: &[u8], host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).as_bytes();
    match pattern.strip_prefix(b"*.") {
        Some(rest) => {
            let Some(dot) = host.iter().position(|byte| *byte == b'.') else { return false };
            dot > 0 && rest.contains(&b'.') && host[dot + 1..].eq_ignore_ascii_case(rest)
        }
        None => !pattern.is_empty() && host.eq_ignore_ascii_case(pattern),
    }
}

/// Uma autoridade em quem se confia: o nome e a chave, tal como vêm nos certificados.
#[derive(Clone, Copy)]
pub struct Root<'a> {
    pub subject: &'a [u8],
    pub key: &'a [u8],
}

impl<'a> Root<'a> {
    /// Tira o que interessa de um certificado de autoridade.
    pub fn from_certificate(data: &'a [u8]) -> Option<Self> {
        if !Certificate::parse(data)?.is_authority {
            return None;
        }
        let mut fields = Der(data).inside(SEQUENCE)?.inside(SEQUENCE)?;
        for _ in 0..5 {
            fields.any()?;
        }
        let subject = fields.get(SEQUENCE)?;
        Some(Self { subject, key: fields.any()?.2 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Não vem de ninguém em quem se confie.
    Untrusted,
    WrongName,
    /// Já passou do prazo, ou ainda não começou. Ou o relógio está errado.
    Expired,
}

/// Confirma que o primeiro certificado é deste site e que vem de uma autoridade de
/// confiança, com os outros pelo meio se for preciso. Devolve a chave do site.
pub fn check(chain: &[&[u8]], host: &str, now: u64, roots: &[Root], crls: &[Vec<u8>]) -> Result<Key, Doubt> {
    let first = chain.first().and_then(|data| Certificate::parse(data)).ok_or(Doubt::Untrusted)?;
    let others: Vec<Certificate> = chain[1..].iter().filter_map(|data| Certificate::parse(data)).collect();
    if !first.is_for(host) {
        return Err(Doubt::WrongName);
    }
    if !first.can_sign || !first.for_servers {
        return Err(Doubt::Untrusted);
    }
    // Um servidor com más intenções podia mandar muitos caminhos sem saída.
    let mut work = 32;
    let mut expired = !first.is_current(now);
    if !climb(&first, &others, now, roots, crls, 0, &mut work, &mut expired) {
        return Err(if expired { Doubt::Expired } else { Doubt::Untrusted });
    }
    if expired && !first.is_current(now) {
        return Err(Doubt::Expired);
    }
    Ok(first.key)
}

/// Procura quem assinou, e quem assinou esse, até chegar a uma autoridade conhecida.
fn climb(
    certificate: &Certificate, others: &[Certificate], now: u64, roots: &[Root], crls: &[Vec<u8>], between: usize, work: &mut u32, expired: &mut bool,
) -> bool {
    let mut try_key = |key: &Key| {
        *work = work.saturating_sub(1);
        *work > 0 && certificate.signed_by(key, crls, now, true)
    };
    let known = roots.iter().filter(|root| root.subject == certificate.issuer);
    if known.filter_map(|root| Key::parse(root.key)).any(|key| try_key(&key)) {
        return true;
    }
    if between >= 6 {
        return false;
    }
    for next in others.iter().filter(|next| next.subject == certificate.issuer) {
        let allowed = next.is_authority && next.can_certify && next.for_servers && next.max_between.is_none_or(|max| between <= max);
        if !allowed {
            continue;
        }
        if !next.is_current(now) {
            *expired = true;
            continue;
        }
        *work = work.saturating_sub(1);
        if *work > 0 && certificate.signed_by(&next.key, crls, now, next.can_sign_crl)
            && climb(next, others, now, roots, crls, between + 1, work, expired)
        {
            return true;
        }
    }
    false
}

/// Um certificado em texto (PEM) passa a bytes; o resto fica como está.
pub fn from_text(data: Vec<u8>) -> Vec<u8> {
    let text = core::str::from_utf8(&data).ok().and_then(|text| text.split("-----BEGIN CERTIFICATE-----").nth(1)?.split("-----").next());
    let Some(text) = text else { return data };
    let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for letter in text.bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// Lê `roots.bin`: para cada autoridade, o nome e a chave, cada um com o tamanho à
/// frente em dois bytes.
pub fn read_roots(mut data: &[u8]) -> Vec<Root<'_>> {
    fn part<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
        let len = usize::from(u16::from_be_bytes([*data.first()?, *data.get(1)?]));
        let part = data.get(2..2 + len)?;
        *data = &data[2 + len..];
        Some(part)
    }
    let mut roots = Vec::new();
    while let (Some(subject), Some(key)) = (part(&mut data), part(&mut data)) {
        roots.push(Root { subject, key });
    }
    roots
}

#[test]
fn gregorian_dates() {
    assert!(seconds(b"20000229000000Z").is_some());
    for invalid in [b"21000229000000Z", b"20260230000000Z", b"20260431000000Z"] {
        assert!(seconds(invalid).is_none());
    }
}
