//! Os programas que vêm com o sistema, feitos a partir de `programs/`.

pub const PROGRAMS: [(&str, &[u8]); 3] = [
    ("ola", include_bytes!("../build/programs/ola")),
    ("relogio", include_bytes!("../build/programs/relogio")),
    ("asneiras", include_bytes!("../build/programs/asneiras")),
];

pub fn find(name: &str) -> Option<&'static [u8]> {
    PROGRAMS.iter().find(|(other, _)| *other == name).map(|(_, image)| *image)
}
