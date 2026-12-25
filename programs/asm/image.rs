//! Faz de um programa montado um ficheiro ELF, igual aos que o vibeOS sabe correr.

use alloc::vec::Vec;

use super::assembler::Assembled;

const HEADER: usize = 64;
const PART: usize = 56;
/// Um programa pode acabar com um simples `ret`: quem o chama são estas instruções, que ficam
/// a seguir ao código dele e pedem ao kernel para acabar.
///     mov x16, #0; bl entrada; mov x0, #0; mov x8, #0; svc #0
/// Quem salta para aqui precisa de um registo para isso, e é esse que se limpa primeiro.
const CLEAN: u32 = 0xd280_0010;
const ENDING: [u32; 3] = [0xd280_0000, 0xd280_0008, 0xd400_0001];
/// Uma instrução que não existe, para não se chegar às de cima por engano.
const WALL: u32 = 0;

const READ: u32 = 4;
const WRITE: u32 = 2;
const EXECUTE: u32 = 1;

pub fn build(program: &Assembled) -> Vec<u8> {
    let mut text = program.text.clone();
    text.resize(text.len().next_multiple_of(4), 0);
    text.extend_from_slice(&WALL.to_le_bytes());
    let entry = program.base + text.len() as u64;
    let distance = program.entry.wrapping_sub(entry + 4) as i64 / 4;
    let call = 0x9400_0000 | distance as u32 & 0x3ff_ffff;
    for word in [CLEAN, call].iter().chain(&ENDING) {
        text.extend_from_slice(&word.to_le_bytes());
    }

    let start = HEADER + 2 * PART;
    let mut file = Vec::with_capacity(start + text.len() + program.data.len());
    // 64 bits, little-endian, executável, para ARM64.
    file.extend_from_slice(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0");
    file.extend([2u16, 183].iter().flat_map(|half| half.to_le_bytes()));
    file.extend(1u32.to_le_bytes());
    file.extend([entry, HEADER as u64, 0].iter().flat_map(|long| long.to_le_bytes()));
    file.extend(0u32.to_le_bytes());
    file.extend([HEADER as u16, PART as u16, 2, 0, 0, 0].iter().flat_map(|half| half.to_le_bytes()));
    let data_size = program.data.len() as u64 + program.empty;
    let parts = [
        (READ | EXECUTE, start, program.base, text.len() as u64, text.len() as u64),
        (READ | WRITE, start + text.len(), program.data_address(), program.data.len() as u64, data_size),
    ];
    for (flags, offset, address, in_file, size) in parts {
        file.extend([1, flags].iter().flat_map(|word| word.to_le_bytes()));
        file.extend([offset as u64, address, address, in_file, size, 4096].iter().flat_map(|long| long.to_le_bytes()));
    }
    file.extend(text);
    file.extend_from_slice(&program.data);
    file
}
