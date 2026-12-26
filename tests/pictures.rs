//! As imagens de `imagens/`, comparadas com o que outro programa (Pillow) lê nelas:
//! ao lado de cada uma está um `.rgba` com os pontos certos.

use crate::picture::reel::Reel;
use crate::picture::{decode, inflate, Picture};
use crate::sprites::resize;

use crate::picture_writer as write;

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

/// Um número que muda se algum ponto mudar. A cor do que não se vê não conta.
fn mark(picture: &Picture) -> u32 {
    let dots = picture.pixels.iter().map(|dot| if dot >> 24 == 0 { 0 } else { *dot });
    dots.fold(0x811c_9dc5, |mark, dot| (mark ^ dot).wrapping_mul(0x0100_0193))
}

/// As de `mexidas/`: quantas vezes se veem ao todo, e o tempo e a marca de cada imagem.
/// Foram comparadas com as que o Chromium mostra, ponto a ponto, quando se escreveu isto.
#[test]
fn moving_pictures_look_right() {
    let known = include_str!("mexidas/certas.txt");
    let mut all = String::new();
    for line in known.lines() {
        let name = line.split(' ').next().unwrap();
        let mut reel = Reel::open(&std::fs::read(format!("tests/mexidas/{name}")).unwrap(), LIMIT).unwrap();
        let mut found = Vec::new();
        let mut total = 0;
        while let Some(wait) = reel.advance().filter(|_| total < 50) {
            let shot = format!("{wait}:{:08x}", mark(reel.picture()));
            if total < reel.len() {
                found.push(shot);
            } else {
                // Cada volta é igual à primeira.
                assert_eq!(found[total % reel.len()], shot, "{name}");
            }
            total += 1;
        }
        let plays = if total == 50 { 0 } else { total / reel.len() };
        all += &format!("{name} {plays} {}\n", found.join(" "));
        // Quem só quer uma imagem parada fica com a primeira.
        let first = decode(&std::fs::read(format!("tests/mexidas/{name}")).unwrap(), LIMIT).unwrap();
        if !name.ends_with(".png") {
            assert!(found[0].ends_with(&format!(":{:08x}", mark(&first))), "{name}");
        }
    }
    assert_eq!(all, known);
    for (_, data, _) in samples() {
        assert!(Reel::open(&data, LIMIT).is_none());
    }
}

#[test]
fn broken_moving_pictures_are_harmless() {
    let mut random = crate::Random(21);
    for name in ["gif1.gif", "gif2.gif", "png1.png", "png2.png", "webp1.webp", "webp3.webp"] {
        let data = std::fs::read(format!("tests/mexidas/{name}")).unwrap();
        for _ in 0..300 {
            let mut bad = data.clone();
            for _ in 0..=random.below(5) {
                let at = if random.below(2) == 0 { random.below(80) } else { random.below(bad.len()) };
                bad[at] = random.next() as u8;
            }
            bad.truncate(random.below(2 * bad.len()).max(1));
            let Some(mut reel) = Reel::open(&bad, 1 << 16) else { continue };
            for _ in 0..8 {
                reel.advance();
            }
            let picture = reel.picture();
            assert_eq!(picture.width * picture.height, picture.pixels.len());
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
    // Contas em que cada letra aparece tanto como as duas anteriores juntas: os códigos
    // ficavam compridos demais.
    let (mut a, mut b, mut odd) = (1, 1, Vec::new());
    for letter in 0..24 {
        odd.extend((0..a).map(|at| if at % 2 == 0 { letter } else { letter ^ 0x80 }));
        (a, b) = (b, a + b);
    }
    // Baralhadas, para não haver repetições.
    let mut place = 1u64;
    for at in (1..odd.len()).rev() {
        place = place.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        odd.swap(at, (place >> 33) as usize % (at + 1));
    }
    let source = std::fs::read("src/desktop.rs").unwrap();
    for data in [odd, source.repeat(4)] {
        let small = write::deflate(&data);
        assert!(inflate::inflate(&small, 1 << 20).unwrap() == data[..data.len().min(1 << 20)]);
        assert!(small.len() * 3 < data.len() * 2);
        // Aos bocados dá o mesmo, com um cabeçalho e uma soma à volta.
        let mut squeezer = write::Squeezer::new();
        data.chunks(100_003).for_each(|part| squeezer.push(part));
        let (small, whole) = (squeezer.end(), write::zlib(&data));
        assert!(inflate::inflate(&small[2..], 1 << 20).unwrap() == data[..data.len().min(1 << 20)]);
        assert!(small[small.len() - 4..] == whole[whole.len() - 4..] && small.len() < whole.len() * 11 / 10);
    }

    let pixels: Vec<u32> = (0..60 * 40).map(|at| if at % 60 < 30 { 0x14161f } else { random.next() as u32 & 0xff_ffff }).collect();
    let data = write::png(60, &pixels, false);
    let picture = decode(&data, LIMIT).unwrap();
    assert_eq!((picture.width, picture.height), (60, 40));
    assert!(picture.pixels.iter().zip(&pixels).all(|(got, wanted)| *got == wanted | 0xff00_0000));

    let pixels: Vec<u32> = (0..60 * 40).map(|_| random.next() as u32).collect();
    assert_eq!(decode(&write::png(60, &pixels, true), LIMIT).unwrap().pixels, pixels);
}

#[test]
fn only_the_paper_outside_the_drawing_goes_away() {
    // Um anel: o buraco do meio é papel, mas faz parte do desenho.
    let drawn = |art: &str| -> Vec<u32> { art.bytes().filter(|dot| *dot != b'/').map(|dot| match dot { b'#' => 0xff12_3456, b'.' => 0xffff_ffff, _ => 0 }).collect() };
    let before: Vec<u32> = drawn("......./..###../..#.#../..###.#/.......").iter().map(|dot| dot & 0xff_ffff).collect();
    assert_eq!(write::without_paper(7, &before, 0xff_ffff), drawn("       /  ###  /  #.#  /  ### #/       "));
    assert_eq!(write::without_paper(1, &[1, 0xff_ffff, 2], 0xff_ffff), [0xff00_0001, 0, 0xff00_0002]);
}

#[test]
fn sprites_change_size() {
    let picture = Picture { width: 2, height: 2, pixels: vec![0xff00_0010, 0x0012_3456, 0xff00_0030, 0x8000_0040] };
    let [a, b, c, d] = picture.pixels[..] else { unreachable!() };
    assert_eq!(resize(&picture, 2, 2), [a, b, c, d]);
    assert_eq!(resize(&picture, -2, 2), [b, a, d, c]);
    assert_eq!(resize(&picture, 2, -2), [c, d, a, b]);
    assert_eq!(resize(&picture, 4, 2), [a, a, b, b, c, c, d, d]);
    assert_eq!(resize(&picture, 3, 1).len(), 3);
    // A cor do que não se vê não entra na média.
    assert_eq!(resize(&picture, 1, 1), [((255 + 255 + 128) / 4) << 24 | (0x10 * 255 + 0x30 * 255 + 0x40 * 128) / (255 + 255 + 128)]);
    for size in 1..40 {
        assert_eq!(resize(&picture, size, 41 - size).len() as i32, size * (41 - size));
    }
}

#[test]
fn pictures_mix_with_what_is_below() {
    use crate::canvas::{Canvas, Rect};
    let mut canvas = Canvas::new(300, 3);
    canvas.fill(canvas.bounds(), 0x20_80ff);
    let top: Vec<u32> = (0..256).map(|alpha| alpha << 24 | 0xff_0080).collect();
    canvas.set_clip(Rect::new(0, 0, 290, 3));
    canvas.blend(&top, 256, 40, 1);
    canvas.blend(&top, 256, -10, 2);
    let row = |y: usize| &canvas.pixels()[y * 300..(y + 1) * 300];
    assert!(row(0).iter().all(|dot| *dot == 0x20_80ff));
    assert_eq!((row(1)[39], row(1)[40], row(1)[40 + 128], row(1)[289], row(1)[290]), (0x20_80ff, 0x20_80ff, 0x90_40bf, 0xfa_0383, 0x20_80ff));
    assert_eq!((row(2)[0], row(2)[245], row(2)[246]), (row(1)[50], 0xff_0080, 0x20_80ff));
}
