//! Os GIF que o vibeOS escreve, lidos outra vez.

use crate::movie::Movie;
use crate::picture::{decode, reel::Reel};

fn next(seed: &mut u32, most: u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed % most
}

/// O que se vê depois de cada imagem, e quanto ela dura.
fn play(data: &[u8]) -> Vec<(Vec<u32>, u32)> {
    let Some(mut reel) = Reel::open(data, 1 << 22) else {
        let one = decode(data, 1 << 22).unwrap();
        return vec![(one.pixels.iter().map(|dot| dot & 0xff_ffff).collect(), 0)];
    };
    (0..reel.len()).map(|_| {
        let time = reel.advance().unwrap();
        (reel.picture().pixels.iter().map(|dot| dot & 0xff_ffff).collect(), time)
    }).collect()
}

/// A maior diferença entre duas cores, e a média.
fn away(ours: &[u32], theirs: &[u32]) -> (u32, f64) {
    let all: Vec<u32> = ours.iter().zip(theirs).flat_map(|(a, b)| [16, 8, 0].map(|shift| (a >> shift & 255).abs_diff(b >> shift & 255))).collect();
    (*all.iter().max().unwrap(), all.iter().sum::<u32>() as f64 / all.len() as f64)
}

#[test]
fn few_colors_stay_as_they_are() {
    let mut seed = 3;
    for size in [(1, 1), (7, 5), (200, 90)] {
        for colors in [1, 2, 3, 4, 17, 200, 255] {
            let mut movie = Movie::new(size.0, size.1);
            let mut screen = vec![0u32; size.0 * size.1];
            let mut wanted: Vec<Vec<u32>> = Vec::new();
            for step in 0..5 {
                let palette: Vec<u32> = (0..colors).map(|_| next(&mut seed, 1 << 24)).collect();
                let (w, h) = (next(&mut seed, size.0 as u32) as usize + 1, next(&mut seed, size.1 as u32) as usize + 1);
                let (w, h) = if step == 0 { size } else { (w, h) };
                let (x, y) = (next(&mut seed, (size.0 - w) as u32 + 1) as usize, next(&mut seed, (size.1 - h) as u32 + 1) as usize);
                let dots: Vec<u32> = (0..w * h).map(|at| match next(&mut seed, 3) {
                    0 => palette[next(&mut seed, colors) as usize],
                    1 => screen[(y + at / w) * size.0 + x + at % w],
                    _ => palette[at / 9 % colors as usize],
                }).collect();
                dots.chunks(w).enumerate().for_each(|(row, dots)| screen[(y + row) * size.0 + x..][..w].copy_from_slice(dots));
                movie.add((x, y, w), &dots, step * 100);
                if wanted.last() != Some(&screen) {
                    wanted.push(screen.clone());
                }
            }
            let got = play(&movie.finish(500));
            // As misturas com o que já lá estava podem passar das 255: aí só ficam parecidas.
            assert_eq!(got.len(), wanted.len());
            for ((got, _), wanted) in got.iter().zip(&wanted) {
                let (most, _) = away(got, wanted);
                assert!(most == 0 || colors == 255 && most < 30, "{size:?} {colors}: {most}");
            }
        }
    }
}

#[test]
fn many_colors_are_close() {
    let (w, h) = (320, 200);
    // Um degradê, como o fundo do ecrã, e por cima uma caixa de uma cor só.
    let sky = |x: usize, y: usize| ((x * 70 / w) as u32) << 16 | ((y * 90 / h) as u32) << 8 | (60 + (x + y) * 120 / (w + h)) as u32;
    let mut dots: Vec<u32> = (0..w * h).map(|at| sky(at % w, at / w)).collect();
    for y in 50..150 {
        dots[y * w + 60..][..150].fill(0x1e_212c);
    }
    let mut movie = Movie::new(w, h);
    movie.add((0, 0, w), &dots, 0);
    movie.add((0, 0, w), &dots, 40);
    let before = movie.len();
    dots[50 * w..60 * w].fill(0xff_ffff);
    movie.add((0, 40, w), &dots[40 * w..80 * w], 1_000);
    assert!(movie.len() - before < 900, "{}", movie.len() - before);
    let got = play(&movie.finish(1_500));
    assert_eq!(got.iter().map(|(_, time)| *time).collect::<Vec<_>>(), [1_000, 1_000]);
    let (most, mean) = away(&got[1].0, &dots);
    assert!(most <= 24 && mean < 3.0, "{most} {mean}");
    // A caixa grande fica com a cor certa.
    assert!((70..150).all(|y| got[1].0[y * w + 60..][..150].iter().all(|dot| *dot == 0x1e_212c)));
}

#[test]
fn noise_does_not_break_the_codes() {
    let mut seed = 77;
    let (w, h) = (301, 233);
    let dots: Vec<u32> = (0..w * h).map(|_| next(&mut seed, 1 << 24)).collect();
    let mut movie = Movie::new(w, h);
    movie.add((0, 0, w), &dots, 0);
    let got = play(&movie.finish(0));
    let (most, mean) = away(&got[0].0, &dots);
    assert!(most < 110 && mean < 20.0, "{most} {mean}");
    // Umas poucas cores ao calhas: os códigos acabam-se e recomeçam muitas vezes.
    let dots: Vec<u32> = (0..w * h).map(|_| [0, 0xff, 0xff00, 0xff_0000, 0xff_ffff][next(&mut seed, 5) as usize]).collect();
    let mut movie = Movie::new(w, h);
    movie.add((0, 0, w), &dots, 0);
    assert_eq!(play(&movie.finish(0))[0].0, dots);
}
