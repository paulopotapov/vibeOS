//! CRC-32, a soma de controlo dos .zip e das PNG: se um byte mudar pelo caminho, ela já não
//! bate certo.

/// A soma de vários bocados seguidos, como se fossem um só.
pub fn crc32(parts: &[&[u8]]) -> u32 {
    !parts.iter().fold(!0, |sum, part| update(sum, part))
}

#[cfg(target_os = "none")]
fn update(sum: u32, data: &[u8]) -> u32 {
    unsafe extern "C" {
        fn crc32_update(sum: u32, data: *const u8, len: usize) -> u32;
    }
    unsafe { crc32_update(sum, data.as_ptr(), data.len()) }
}

/// O mesmo que `crc.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn update(sum: u32, data: &[u8]) -> u32 {
    data.iter().fold(sum, |sum, byte| (0..8).fold(sum ^ u32::from(*byte), |sum, _| if sum & 1 == 1 { sum >> 1 ^ 0xedb8_8320 } else { sum >> 1 }))
}
