//! Os programas que vêm com o sistema, feitos a partir de `programs/`.

pub const PROGRAMS: [(&str, &[u8]); 9] = [
    ("ola", include_bytes!("../build/programs/ola")),
    ("relogio", include_bytes!("../build/programs/relogio")),
    ("navegador", include_bytes!("../build/programs/navegador")),
    ("leitor", include_bytes!("../build/programs/leitor")),
    ("play", include_bytes!("../build/programs/play")),
    ("vibe", include_bytes!("../build/programs/vibe")),
    ("asm", include_bytes!("../build/programs/asm")),
    ("python", include_bytes!("../build/programs/python")),
    ("asneiras", include_bytes!("../build/programs/asneiras")),
];

pub fn find(name: &str) -> Option<&'static [u8]> {
    PROGRAMS.iter().find(|(other, _)| *other == name).map(|(_, image)| *image)
}
