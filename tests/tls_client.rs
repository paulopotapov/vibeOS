//! O https do vibeOS a correr no computador, para `secure.py` o pôr à prova.
//!
//!     tls-client <ip:porta> <nome> <raízes: ficheiro .der, ou "mozilla"> <pedido> <segundos>
//!
//! `segundos` é quanto se adianta o relógio.
#![allow(dead_code)]

extern crate alloc;

#[path = "../src/crypto/mod.rs"]
mod crypto;
#[path = "../src/http.rs"]
mod http;
#[path = "../src/tls/mod.rs"]
mod tls;

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, SystemTime};

use http::Stream;
use tls::x509::{read_roots, Root};

struct Cable(TcpStream);

impl Stream for Cable {
    type Error = ErrorKind;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, ErrorKind> {
        self.0.read(data).map_err(|error| error.kind())
    }

    fn write(&mut self, data: &[u8]) -> Result<(), ErrorKind> {
        self.0.write_all(data).map_err(|error| error.kind())
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, address, host, trust, path, later] = &arguments[..] else { panic!("faltam argumentos") };
    let file;
    let roots = if trust == "mozilla" {
        read_roots(include_bytes!("../src/tls/roots.bin"))
    } else {
        file = std::fs::read(trust).unwrap();
        vec![Root::from_certificate(&file).expect("não é uma autoridade")]
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs().wrapping_add_signed(later.parse().unwrap());
    let mut random = [0; 96];
    std::fs::File::open("/dev/urandom").unwrap().read_exact(&mut random).unwrap();

    let cable = TcpStream::connect(address).unwrap();
    cable.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let crls: Vec<_> = std::env::var_os("VIBE_TEST_CRL").into_iter().map(|file| std::fs::read(file).unwrap()).collect();
    let mut line = match tls::Secure::open(Cable(cable), host, &roots, &crls, now, &random) {
        Ok(line) => line,
        Err(error) => return println!("{error:?}"),
    };
    let sent = line.write(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes());
    match sent.map_err(http::Error::Network).and_then(|()| http::read_response(&mut line)) {
        Ok(response) => println!("{} {} {:x?}", response.status, response.body.len(), &crypto::hash::sha256(&response.body)[..4]),
        Err(error) => println!("{error:?}"),
    }
    line.say_goodbye();
}
