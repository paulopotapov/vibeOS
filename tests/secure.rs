//! A criptografia contra contas feitas pelo OpenSSL, em `crypto.txt`.

use crate::crypto::hash::{sha256, Hash};
use crate::crypto::signature::{check_ecdsa, Curve, RsaKey};
use crate::crypto::{chacha, x25519};
use crate::tls::x509::{check, from_text, read_roots, Certificate, Doubt, Key, Root};

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes().chunks(2).filter(|pair| pair != b"-").map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

fn hash(name: &str) -> Hash {
    match name {
        "sha256" => Hash::Sha256,
        "sha384" => Hash::Sha384,
        "sha512" => Hash::Sha512,
        _ => panic!("{name}"),
    }
}

#[test]
fn crypto_agrees_with_openssl() {
    let mut kinds = std::collections::HashMap::new();
    for line in include_str!("crypto.txt").lines().filter(|line| !line.starts_with('#')) {
        let parts: Vec<&str> = line.split(' ').collect();
        *kinds.entry(parts[0]).or_insert(0) += 1;
        let data = |index: usize| hex(parts[index]);
        // Qualquer bit trocado tem de ser notado.
        let spoil = |mut data: Vec<u8>, bit: usize| {
            let at = bit % (8 * data.len());
            data[at / 8] ^= 1 << (at % 8);
            data
        };
        match parts[0] {
            "sha256" | "sha384" | "sha512" => assert_eq!(hash(parts[0]).of(&data(1)), data(2)),
            "chacha" => {
                let (key, nonce) = (data(1).try_into().unwrap(), data(2).try_into().unwrap());
                let (extra, clear, sealed) = (data(3), data(4), data(5));
                let mut work = clear.clone();
                let tag = chacha::seal(&key, &nonce, &extra, &mut work);
                assert_eq!([&work[..], &tag].concat(), sealed);
                assert!(!chacha::open(&key, &nonce, &extra, &mut work, &spoil(tag.to_vec(), clear.len())));
                assert!(chacha::open(&key, &nonce, &extra, &mut work, &tag));
                assert_eq!(work, clear);
            }
            "x25519" => {
                let (secret, public) = (data(1).try_into().unwrap(), data(2).try_into().unwrap());
                assert_eq!(x25519::multiply_point(&secret, &public).to_vec(), data(3));
            }
            "p256" | "p384" => {
                let curve = if parts[0] == "p256" { Curve::P256 } else { Curve::P384 };
                let (hash, key, message, r, s) = (hash(parts[1]), data(2), data(3), data(4), data(5));
                assert!(check_ecdsa(curve, &key, hash, &message, &r, &s));
                assert!(!check_ecdsa(curve, &key, hash, &spoil(message.clone(), 77), &r, &s));
                assert!(!check_ecdsa(curve, &key, hash, &message, &spoil(r.clone(), 99), &s));
                assert!(!check_ecdsa(curve, &key, hash, &message, &r, &spoil(s.clone(), 5)));
                assert!(!check_ecdsa(curve, &spoil(key.clone(), 300), hash, &message, &r, &s));
                assert!(!check_ecdsa(curve, &key, hash, &message, &[0], &[0]));
            }
            "pkcs1" | "pss" => {
                let key = RsaKey { modulus: data(2), exponent: vec![1, 0, 1] };
                let check = |message: &[u8], signature: &[u8]| match parts[0] {
                    "pss" => key.check_pss(hash(parts[1]), message, signature),
                    _ => key.check_pkcs1(hash(parts[1]), message, signature),
                };
                let (message, signature) = (data(3), data(4));
                assert!(check(&message, &signature), "{line}");
                assert!(!check(&spoil(message.clone(), 3), &signature));
                assert!(!check(&message, &spoil(signature.clone(), 1000)));
                assert!(!check(&message, &signature[1..]));
                assert!(!check(&message, &key.modulus));
            }
            other => panic!("{other}"),
        }
    }
    assert_eq!(kinds.len(), 9);
}

/// RFC 7748: mil vezes seguidas, cada resultado a servir para a conta seguinte.
#[test]
fn x25519_survives_a_thousand_rounds() {
    let mut secret = [0; 32];
    secret[0] = 9;
    let mut point = secret;
    for _ in 0..1000 {
        (secret, point) = (x25519::multiply_point(&secret, &point), secret);
    }
    assert_eq!(secret.to_vec(), hex("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51"));
    // Números acima de p também têm de dar certo: 2^255 - 1 é o mesmo que 18.
    let mut small = [0; 32];
    small[0] = 18;
    let mut big = [0xff; 32];
    big[31] = 0x7f;
    assert_eq!(x25519::multiply_point(&sha256(b"a"), &big), x25519::multiply_point(&sha256(b"a"), &small));
}

#[test]
fn every_root_has_a_usable_key() {
    let roots = read_roots(include_bytes!("../src/tls/roots.bin"));
    assert!(roots.len() > 100);
    assert!(roots.iter().all(|root| Key::parse(root.key).is_some() && !root.subject.is_empty()));
}

/// O que vem da rede pode ser qualquer coisa.
#[test]
fn certificates_are_never_trusted_to_make_sense() {
    let good = from_text(include_bytes!("certificate.pem").to_vec());
    assert!(Certificate::parse(&good).is_some());
    let mut random = crate::Random(9);
    for round in 0..200_000 {
        let mut data = good.clone();
        for _ in 0..=random.below(3) {
            let at = random.below(data.len());
            data[at] = random.next() as u8;
        }
        if round % 4 == 0 {
            data.truncate(random.below(data.len()));
        }
        let _ = Certificate::parse(&data);
        let _ = Root::from_certificate(&data);
        let _ = read_roots(&data);
    }
    assert_eq!(check(&[], "a.pt", 0, &[], &[]).unwrap_err(), Doubt::Untrusted);
    assert_eq!(from_text(b"qualquer coisa".to_vec()), b"qualquer coisa");
}

#[test]
fn duplicate_extension_is_rejected() {
    let mut der = from_text(include_bytes!("certificate.pem").to_vec());
    assert!(Certificate::parse(&der).is_some());
    let oid = [6, 3, 0x55, 0x1d];
    let mut at = der.windows(4).enumerate().filter(|(_, bytes)| *bytes == oid).map(|(i, _)| i + 4);
    let (a, b) = (at.next().unwrap(), at.next().unwrap());
    // Duas extensões não críticas com o mesmo OID, de conteúdo opaco.
    der[a] = 100;
    der[b] = 101;
    assert!(Certificate::parse(&der).is_some());
    der[b] = 100;
    assert!(Certificate::parse(&der).is_none());
}
