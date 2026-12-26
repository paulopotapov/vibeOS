//! Os vetores oficiais da `crypto.subtle` do Navegador (`programs/navegador/cipher.rs`):
//! NIST (FIPS 197, SP 800-38A, GCM), RFC 4231, 5869, 6070, 7914, 6979, 7748. Se algum falhar,
//! a conta está errada, não o vetor.

use crate::cipher::{self, Aes, Digest};

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
}

fn hexed(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn cifra_resumos() {
    assert_eq!(hexed(&cipher::sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(hexed(&Digest::Sha256.of(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hexed(&Digest::Sha384.of(b"abc")).len(), 96);
    assert_eq!(hexed(&Digest::Sha512.of(b"abc")).len(), 128);
}

#[test]
fn cifra_hmac_rfc4231() {
    let one = cipher::mac(Digest::Sha256, &[0x0b; 20], &[b"Hi There"]);
    assert_eq!(hexed(&one), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
    let two = cipher::mac(Digest::Sha256, b"Jefe", &[b"what do ya want for nothing?"]);
    assert_eq!(hexed(&two), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    // Chave maior que o bloco (131 bytes, caso 6 da RFC 4231).
    let long = cipher::mac(Digest::Sha256, &[0xaa; 131], &[b"Test Using Larger Than Block-Size Key - Hash Key First"]);
    assert_eq!(hexed(&long), "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54");
}

#[test]
fn cifra_hkdf_rfc5869() {
    let okm = cipher::hkdf(Digest::Sha256, &[0x0b; 22], &hex("000102030405060708090a0b0c"), &hex("f0f1f2f3f4f5f6f7f8f9"), 42).unwrap();
    assert_eq!(hexed(&okm), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865");
}

#[test]
fn cifra_pbkdf2_rfc6070_e_7914() {
    let one = cipher::pbkdf2(Digest::Sha1, b"password", b"salt", 1, 20).unwrap();
    assert_eq!(hexed(&one), "0c60c80f961f0e71f3a9b524af6012062fe037a6");
    let two = cipher::pbkdf2(Digest::Sha1, b"password", b"salt", 2, 20).unwrap();
    assert_eq!(hexed(&two), "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
    let many = cipher::pbkdf2(Digest::Sha1, b"password", b"salt", 4096, 20).unwrap();
    assert_eq!(hexed(&many), "4b007901b765489abead49d926f721d065a429c1");
    let rfc7914 = cipher::pbkdf2(Digest::Sha256, b"passwd", b"salt", 1, 64).unwrap();
    assert_eq!(
        hexed(&rfc7914),
        "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783"
    );
}

#[test]
fn cifra_aes_fips197() {
    let plain = hex("00112233445566778899aabbccddeeff");
    let cases = [
        ("000102030405060708090a0b0c0d0e0f", "69c4e0d86a7b0430d8cdb78070b4c55a"),
        ("000102030405060708090a0b0c0d0e0f1011121314151617", "dda97ca4864cdfe06eaf70a0ec0d7191"),
        ("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", "8ea2b7ca516745bfeafc49904b496089"),
    ];
    for (key, cipher_text) in cases {
        let aes = Aes::new(&hex(key)).unwrap();
        let mut block = [0u8; 16];
        block.copy_from_slice(&plain);
        aes.encrypt(&mut block);
        assert_eq!(hexed(&block), cipher_text);
        aes.decrypt(&mut block);
        assert_eq!(hexed(&block), "00112233445566778899aabbccddeeff");
    }
    assert!(Aes::new(&[0; 15]).is_none());
}

#[test]
fn cifra_cbc_sp800_38a() {
    let aes = Aes::new(&hex("2b7e151628aed2a6abf7158809cf4f3c")).unwrap();
    let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    let sealed = cipher::cbc_seal(&aes, &iv, &hex("6bc1bee22e409f96e93d7e117393172a"));
    assert_eq!(hexed(&sealed[..16]), "7649abac8119b246cee98e9b12e9197d");
    assert_eq!(cipher::cbc_open(&aes, &iv, &sealed).unwrap(), hex("6bc1bee22e409f96e93d7e117393172a"));
    let mut broken = sealed.clone();
    broken[31] ^= 1;
    assert!(cipher::cbc_open(&aes, &iv, &broken).is_none());
}

#[test]
fn cifra_gcm_vetores_de_mcgrew_viega() {
    let aes = Aes::new(&[0; 16]).unwrap();
    // Caso 1: vazio.
    let empty = cipher::gcm_seal(&aes, &[0; 12], b"", b"", 16).unwrap();
    assert_eq!(hexed(&empty), "58e2fccefa7e3061367f1d57a4e7455a");
    // Caso 2: um bloco de zeros.
    let two = cipher::gcm_seal(&aes, &[0; 12], b"", &[0; 16], 16).unwrap();
    assert_eq!(hexed(&two), "0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf");
    assert_eq!(cipher::gcm_open(&aes, &[0; 12], b"", &two, 16).unwrap(), vec![0; 16]);
    let mut forged = two.clone();
    forged[20] ^= 1;
    assert!(cipher::gcm_open(&aes, &[0; 12], b"", &forged, 16).is_none());
    assert!(cipher::gcm_open(&aes, &[0; 12], b"x", &two, 16).is_none());
}

#[test]
fn cifra_ecdsa_rfc6979() {
    let secret = hex("c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721");
    let public = cipher::p256_public(&secret).unwrap();
    assert_eq!(
        hexed(&public),
        "0460fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb67903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299"
    );
    let k = hex("a6e3c57dd01abe90086538398355dd4c3b17aa873382b0f24d6129493d8aad60");
    let sig = cipher::p256_sign_with(&secret, Digest::Sha256, b"sample", &k).unwrap();
    assert_eq!(
        hexed(&sig),
        "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8"
    );
    assert!(cipher::p256_verify(&public, Digest::Sha256, b"sample", &sig));
    assert!(!cipher::p256_verify(&public, Digest::Sha256, b"samplf", &sig));
    assert!(cipher::p256_on_curve(&public));
    assert!(!cipher::p256_on_curve(&[&public[..64], &[0]].concat()));
}

#[test]
fn cifra_ecdh_e_gerar_chaves() {
    let (alice, bob) = (cipher::p256_generate(&[7; 32]).unwrap(), cipher::p256_generate(&[9; 32]).unwrap());
    let (secret_a, public_a) = (&alice[..32], &alice[32..]);
    let (secret_b, public_b) = (&bob[..32], &bob[32..]);
    assert!(cipher::p256_on_curve(public_a) && cipher::p256_on_curve(public_b));
    let one = cipher::p256_ecdh(secret_a, public_b).unwrap();
    let two = cipher::p256_ecdh(secret_b, public_a).unwrap();
    assert_eq!(one, two);
    assert_eq!(one.len(), 32);
    // A chave pública tem de bater com o segredo que a gerou.
    assert_eq!(cipher::p256_public(secret_a).unwrap(), public_a);
}

#[test]
fn cifra_x25519_rfc7748() {
    let alice = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    let bob = hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
    let alice_public = cipher::x25519_public(&alice).unwrap();
    let bob_public = cipher::x25519_public(&bob).unwrap();
    assert_eq!(hexed(&alice_public), "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
    assert_eq!(hexed(&bob_public), "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    let shared = cipher::x25519_shared(&alice, &bob_public).unwrap();
    assert_eq!(hexed(&shared), "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    assert_eq!(cipher::x25519_shared(&bob, &alice_public).unwrap(), shared);
}

/// A página de `tests/paginas/subtle` diz o mesmo que no Chromium (o `.txt` foi feito lá).
/// Corre num `https:`, que é contexto seguro, como a página em `file://` no Chromium.
#[test]
fn cifra_pagina_como_no_chromium() {
    let source = std::fs::read_to_string("tests/paginas/subtle/cifra.html").unwrap();
    let expected = std::fs::read_to_string("tests/paginas/subtle/cifra.txt").unwrap();
    let said = crate::scripts::said_at(&source, "https://site.test/cifra.html");
    assert_eq!(said, expected);
}

/// Sem contexto seguro (`http:`), a página não tem `crypto.subtle`, como manda a norma.
#[test]
fn cifra_sem_subtle_em_http() {
    let said = crate::scripts::said_at("<script>console.log(typeof crypto.subtle, typeof CryptoKey)</script>", "http://site.test/");
    // `CryptoKey` existe em todo o lado, como no Chromium; só `subtle` é de contexto seguro.
    assert_eq!(said, "undefined function\n");
}

/// RSA fica de fora: recusa-se com `NotSupportedError`.
#[test]
fn cifra_rsa_recusa() {
    let source = r#"<script>
        crypto.subtle.generateKey({ name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" }, true, ["sign"])
          .then(() => console.log("feito"), (error) => console.log("erro", error.name));
        </script>"#;
    let said = crate::scripts::said_at(source, "https://site.test/");
    assert_eq!(said, "erro NotSupportedError\n");
}

/// PBKDF2 com 100 000 voltas em SHA-256: quanto demora (a conta em si é a de RFC 7914, acima).
#[test]
fn cifra_pbkdf2_cem_mil_voltas() {
    let start = std::time::Instant::now();
    let key = cipher::pbkdf2(Digest::Sha256, b"password", b"salt", 100_000, 32).unwrap();
    eprintln!("pbkdf2 100000 voltas: {:?} ({})", start.elapsed(), hexed(&key));
    assert_eq!(key.len(), 32);
}
