//! As letras próprias dos sites. Em `tests/letras/letras.txt` está o que outros dois programas,
//! o fontTools e o HarfBuzz, dizem dos mesmos ficheiros: a largura, a área e a caixa de cada
//! desenho, e que letras e distâncias dá cada palavra.

use std::rc::Rc;

use crate::dom::World;
use crate::faces::{Book, Face, Key, Kit, Set};
use crate::html::Document;

const TTF: &[u8] = include_bytes!("letras/caveat.ttf");
const WOFF: &[u8] = include_bytes!("letras/caveat.woff");
const CURVES: &[u8] = include_bytes!("letras/caveat.otf");
const CAVEAT: &[u8] = include_bytes!("../programs/exemplos/caveat.woff2");
const FRAUNCES: &[u8] = include_bytes!("../programs/exemplos/fraunces.woff2");

fn book(all: &[(&str, (f32, f32), &[u8])]) -> Book {
    let mut book = Book::default();
    let key = |name: &str| -> Key { ("".into(), name.into()) };
    let kit = |(name, weight, _): &(&str, (f32, f32), &[u8])| Kit { family: name.to_string(), weight: *weight, is_slanted: false, links: vec![key(name)], ranges: vec![] };
    book.set(all.iter().map(kit).collect());
    for (name, _, data) in all {
        book.add(key(name), Face::open(data).map(Rc::new));
    }
    book
}

#[test]
fn letters_are_read_like_others_read_them() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for part in include_str!("letras/letras.txt").split("= ").skip(1) {
        let mut lines = part.lines();
        let title = lines.next().unwrap();
        let [name, weight, units]: [&str; 3] = title.split(' ').collect::<Vec<_>>().try_into().unwrap();
        let (weight, units): (u16, f32) = (weight.parse().unwrap(), units.parse().unwrap());
        let data = match name {
            "caveat.ttf" => TTF,
            "caveat.woff" => WOFF,
            "caveat.otf" => CURVES,
            "caveat.woff2" => CAVEAT,
            _ => FRAUNCES,
        };
        let face = Face::open(data).expect(title);
        let hand = book(&[("x", (100.0, 900.0), data)]).hand(&"x".into(), weight, false);
        for line in lines {
            checked += 1;
            let Some(word) = line.strip_prefix("> ") else {
                let theirs: Vec<f32> = line.split(' ').map(|number| number.parse().unwrap()).collect();
                let (width, area, edges) = face.facts(theirs[0] as u16, weight.into());
                let is_close = (width - theirs[1]).abs() < 1.1 && (area.abs() - theirs[2].abs()).abs() < (theirs[2].abs() * 0.015).max(300.0);
                if !is_close || edges.iter().zip(&theirs[3..]).any(|(ours, theirs)| (ours - theirs).abs() > 4.0) {
                    wrong.push(format!("{title}: {line} deu {width} {area} {edges:?}"));
                }
                continue;
            };
            let (word, theirs) = word.split_once(' ').unwrap();
            let ours = hand.line(word, 1000.0, 0.0).show();
            let mut x = 0.0;
            let mut is_same = ours.split(' ').count() == theirs.split(' ').count() + 1;
            for (ours, theirs) in ours.split(' ').zip(theirs.split(' ').chain([":0"])) {
                let ((glyph, at), (other, wide)) = (ours.split_once(':').unwrap_or(("", ours)), theirs.split_once(':').unwrap());
                is_same &= glyph == other && (at.parse::<f32>().unwrap() - x).abs() < 3.0;
                x += wide.parse::<f32>().unwrap() * 1000.0 / units;
            }
            if !is_same {
                wrong.push(format!("{title}: {word} devia dar {theirs} e deu {ours}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(checked > 150, "{checked}");
}

/// Um ficheiro estragado, ou feito de propósito para enganar, não se abre ou lê-se mal, mas
/// nunca para o navegador.
#[test]
fn broken_letters_do_no_harm() {
    let mut seed = 7u32;
    let mut random = |most: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % most
    };
    for data in [TTF, WOFF, CURVES, CAVEAT, FRAUNCES] {
        for round in 0..if data.len() > 10_000 { 40 } else { 400 } {
            let mut data = data.to_vec();
            if round % 4 == 0 {
                data.truncate(random(data.len()));
            } else {
                for _ in 0..1 + round % 5 {
                    let at = random(data.len());
                    data[at] = [0, 1, 0x7f, 0x80, 0xff, random(256) as u8][random(6)];
                }
            }
            let hand = book(&[("x", (100.0, 900.0), &data)]).hand(&"x".into(), 700, false);
            let set = Set { hand, size: 24.0, track: 0.0 };
            set.width("Afinal o café custa 3,50 €");
            set.paint("AVATa vibeOS", (0, 0), 0, false);
        }
    }
}

#[test]
fn each_word_gets_the_letters_the_page_asked_for() {
    let source = r#"<style>
        @font-face { font-family: "Minha"; src: local("Minha"), url(nada.eot), url("a.woff2") format("woff2"); font-weight: 400 }
        @font-face { font-family: Minha; src: url(b.svg#x) format("svg"), url(b.woff2?v=2); font-weight: 700 900; unicode-range: U+20-7e, U+4?? }
        @media (width < 100px) { @font-face { font-family: Outra; src: url(c.woff) } }
        body { font: 400 20px/1.5 "Minha", serif } b { font-weight: 800 } i { font-family: Outra } u { letter-spacing: .1em; font-family: inherit }
        </style><p>um<b>dois</b><i>três</i><u>quatro</u>"#;
    let mut document = Document::parse(source);
    document.complete(0);
    let mut world = World::new(document);
    (world.width, world.height, world.size) = (800, 600, 16);
    world.settle();
    let look = |world: &World, name: &str| world.layout.looks[world.document.find(name).unwrap()].clone().unwrap();
    assert_eq!(look(&world, "p").show("font-family").unwrap(), "\"Minha\", serif");
    assert_eq!(look(&world, "u").show("letter-spacing").unwrap(), "2px");
    // Uma família de que ninguém sabe sai sem patilhas.
    assert_eq!(look(&world, "i").letters.width("iii"), world.styles.book.hand(&"Arial".into(), 400, false).line("iii", 20.0, 0.0).width);
    // Só se pede o que faz falta: a da folha estreita não.
    let mut asked = Vec::new();
    while let Some(key) = world.styles.book.next() {
        let data = if key.1.starts_with('a') { CAVEAT } else { FRAUNCES };
        asked.push(key.1.to_string());
        world.styles.book.add(key, Face::open(data).map(Rc::new));
    }
    asked.sort();
    assert_eq!(asked, ["a.woff2", "b.woff2?v=2"]);
    world.arrange();
    let (thin, thick) = (look(&world, "p").letters.set(), look(&world, "b").letters.set());
    assert!(thin != thick && thin.heights() != thick.heights());
    // A de oitocentos não traz o ã, e a página não disse onde está.
    assert!(thick.width("aaa") > thin.width("aaa"));
    assert_eq!(thick.width("ã"), world.styles.book.hand(&"serif".into(), 800, false).line("ã", 20.0, 0.0).width);
    // Uma letra que nenhuma traz sai com as dos menus.
    assert_eq!(thin.width("語"), 10.0);
}
