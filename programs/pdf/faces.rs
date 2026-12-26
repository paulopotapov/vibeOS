//! Do navegador só fazem falta as partes que leem e desenham letras.

#[path = "../navegador/faces/cff.rs"]
pub mod cff;
#[path = "../navegador/faces/maps.rs"]
#[allow(dead_code)]
pub mod maps;
#[path = "../navegador/faces/outline.rs"]
pub mod outline;
#[path = "../navegador/faces/own.rs"]
#[allow(dead_code)]
pub mod own;
#[path = "../navegador/faces/pairs.rs"]
#[allow(dead_code)]
mod pairs;
#[path = "../navegador/faces/woff.rs"]
pub mod woff;

/// As letras de um PDF nunca vêm assim, e a lista de palavras que isto usa é grande.
mod brotli {
    pub fn unpack(_: &[u8], _: usize) -> Option<alloc::vec::Vec<u8>> {
        None
    }
}
