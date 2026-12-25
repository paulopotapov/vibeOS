//! As imagens de `imagens/`, comparadas com o que outro programa (Pillow) lê nelas:
//! ao lado de cada uma está um `.rgba` com os pontos certos.

use crate::picture::{decode, inflate, Picture};

#[path = "../src/picture/write.rs"]
mod write;

const LIMIT: usize = 1 << 20;

fn samples() -> Vec<(String, Vec<u8>, Vec<u8>)> {
    let read = |path: &std::path::Path| std::fs::read(path).unwrap();
    let mut found: Vec<_> = std::fs::read_dir("tests/imagens").unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.extension().unwrap() != "rgba").collect();
    found.sort();
    found.into_iter().map(|path| (path.file_name().unwrap().to_str().unwrap().to_string(), read(&path), read(&path.with_file_name(format!("{}.rgba", path.file_name().unwrap().to_str().unwrap()))))).collect()
}

#[test]
fn pictures_look_right() {
    let samples = samples();
    assert!(samples.len() >= 20);
    for (name, data, wanted) in samples {
        let picture = decode(&data, LIMIT).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(picture.width * picture.height * 4, wanted.len(), "{name}");
        let mut differences = Vec::new();
        for (dot, wanted) in picture.pixels.iter().zip(wanted.chunks(4)) {
            let got = [dot >> 16, dot >> 8, *dot, dot >> 24].map(|value| value as u8);
            assert_eq!(got[3], wanted[3], "{name}");
            // A cor do que não se vê não interessa.
            if got[3] > 0 {
                differences.push((0..3).map(|channel| got[channel].abs_diff(wanted[channel])).max().unwrap());
            }
        }
        let (worst, sum) = (*differences.iter().max().unwrap(), differences.iter().map(|value| u32::from(*value)).sum::<u32>());
        let average = sum as f32 / differences.len() as f32;
        if name.ends_with(".jpg") {
            // Sem as cores reduzidas tem de ser quase igual; com elas, cada um alisa à sua maneira.
            let full = ["normal0.jpg", "progressiva444.jpg", "cinza.jpg"].contains(&&name[..]);
            assert!(if full { worst <= 4 } else { average < 12.0 }, "{name}: {worst} {average}");
        } else {
            assert_eq!(worst, 0, "{name}");
        }
    }
}

#[test]
fn broken_pictures_are_harmless() {
    let mut random = crate::Random(8);
    for (_, data, _) in samples() {
        assert!(decode(&data, 100).is_none());
        for round in 0..400 {
            let mut bad = data.clone();
            for _ in 0..=random.below(4) {
                let at = random.below(bad.len());
                bad[at] = random.next() as u8;
            }
            if round % 3 == 0 {
                bad.truncate(random.below(bad.len()));
            }
            if let Some(picture) = decode(&bad, LIMIT) {
                assert_eq!(picture.width * picture.height, picture.pixels.len());
            }
        }
        // Uma que chega cortada ainda mostra o princípio.
        let _ = decode(&data[..data.len() / 2], LIMIT);
    }
    for size in 0..2000 {
        let noise: Vec<u8> = (0..size % 300).map(|_| random.next() as u8).collect();
        inflate::inflate(&noise, 10_000);
    }
}

#[test]
fn pictures_change_size() {
    let picture = Picture { width: 2, height: 2, pixels: vec![0xffff0000, 0xff0000ff, 0x00123456, 0xff00ff00] };
    assert_eq!(picture.scaled(2, 2, 0xffffff), [0xff0000, 0x0000ff, 0xffffff, 0x00ff00]);
    assert_eq!(picture.scaled(1, 1, 0xffffff), [0x7f7f7f]);
    assert_eq!(picture.scaled(4, 2, 0)[..4], [0xff0000, 0xff0000, 0x0000ff, 0x0000ff]);
    assert_eq!(picture.scaled(0, 7, 0).len(), 7);
}

#[test]
fn written_pictures_read_back() {
    let mut random = crate::Random(5);
    let mut texts = vec![vec![], b"a".to_vec(), vec![7; 100_000], (0..70_000).map(|_| random.next() as u8).collect()];
    // Bocados repetidos, perto e longe, com todos os tamanhos e distâncias.
    for _ in 0..200 {
        let mut text: Vec<u8> = (0..5).map(|_| random.next() as u8).collect();
        while text.len() < 60_000 {
            let len = 1 + random.below(300);
            if random.below(3) == 0 {
                text.extend((0..len.min(20)).map(|_| random.next() as u8));
            } else {
                let far = 1 + (1 << random.below(16));
                let start = text.len() - 1 - random.below(text.len().min(far));
                (0..len).for_each(|index| text.push(text[start + index]));
            }
        }
        texts.push(text);
    }
    for text in texts {
        assert!(inflate::zlib(&write::zlib(&text), 1 << 20).unwrap() == text);
    }
    assert!(write::zlib(&vec![7; 100_000]).len() < 1_000);

    let pixels: Vec<u32> = (0..60 * 40).map(|at| if at % 60 < 30 { 0x14161f } else { random.next() as u32 & 0xff_ffff }).collect();
    let data = write::png(60, &pixels);
    let picture = decode(&data, LIMIT).unwrap();
    assert_eq!((picture.width, picture.height), (60, 40));
    assert!(picture.pixels.iter().zip(&pixels).all(|(got, wanted)| *got == wanted | 0xff00_0000));
}
