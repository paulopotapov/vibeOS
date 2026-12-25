//! As contas da criptografia, feitas a partir das normas. Não sabe nada do kernel:
//! corre nos testes do computador contra valores conhecidos.
//!
//! O que mexe em segredos (`x25519`, `chacha`, `aes`) demora sempre o mesmo, seja qual for o
//! segredo. `signature` só confirma assinaturas, que são públicas.

pub mod aes;
pub mod chacha;
pub mod hash;
pub mod signature;
pub mod x25519;

/// Compara sem deixar ver, pelo tempo, onde está a diferença.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && core::hint::black_box(a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b))) == 0
}
