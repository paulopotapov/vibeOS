//! Os degradês das páginas têm de ficar como no Chromium: `tests/paginas/degrades` tem uma página
//! com muitos, e como ele a pintou.

use crate::css::gradient::Gradient;
use crate::css::look::{Art, Edge, Letters, Look, Repeat};
use crate::css::{Styles, View};
use crate::gradient::Brush;
use crate::html::Document;
use crate::page::{self, Dip, Kind, Layout, Sizes};
use crate::picture;
use crate::selector::Now;

const VIEW: View = View { width: 948, height: 574, size: 16, is_paper: false };

pub fn dressed(source: &str, view: View) -> Layout {
    page::arrange(&Document::parse(source), &Sizes::new(), &mut Styles::default(), Now::default(), view)
}

/// Uma cor por cima de branco.
fn on_white(dot: u32) -> [i32; 3] {
    let alpha = (dot >> 24) as i32;
    [16, 8, 0].map(|shift| ((dot >> shift & 255) as i32 * alpha + 255 * (255 - alpha) + 127) / 255)
}

#[test]
fn gradients_look_like_chromium_paints_them() {
    let theirs = picture::decode(include_bytes!("paginas/degrades/degrades.png"), 1 << 20).unwrap();
    let source = include_str!("paginas/degrades/degrades.html");
    let layout = dressed(source, VIEW);
    let mut done = 0;
    for item in &layout.items {
        let Kind::Panel(panel) = &item.kind else { continue };
        let Art::Gradient(gradient) = &panel.layers[0].art else { panic!("falta o degradê") };
        let brush = Brush::new(gradient.ready((item.w as f32, item.h as f32)), 1.0);
        let (mut row, mut places) = (vec![0; item.w as usize], Vec::new());
        // Os que estão a uma cor ou duas de distância são só arredondamentos.
        let (mut off, mut far) = (0, 0);
        for y in 0..item.h {
            brush.row((0, y), &mut row, &mut places);
            for (dot, x) in row.iter().zip(item.x..) {
                let there = on_white(theirs.pixels[(item.y + y) as usize * theirs.width + x as usize]);
                let away = on_white(*dot).iter().zip(there).map(|(a, b)| (a - b).abs()).max().unwrap();
                (off, far) = (off + i32::from(away > 3), far + i32::from(away > 24));
            }
        }
        // O Chromium faz uma mudança com o meio fora do sítio com menos bocados do que nós.
        assert!(off <= item.w * item.h / 10 && far <= 8, "o {} está longe em {off} pontos, e muito em {far}: {gradient:?}", done + 1);
        done += 1;
    }
    assert_eq!(done, 50);
}

#[test]
fn a_part_of_a_row_is_like_the_whole() {
    let units = VIEW.units(16.0, 16.0);
    for text in ["linear-gradient(30deg, red, 20%, blue)", "repeating-radial-gradient(circle at 20% 90%, red, gold 13px)", "repeating-conic-gradient(from 3deg, red, blue 17deg, #0000 0 29deg)"] {
        let gradient = Gradient::read(text, 0, &units).unwrap();
        let brush = Brush::new(gradient.ready((97.0, 41.0)), 0.7);
        let (mut whole, mut places) = (vec![0; 97], Vec::new());
        for y in 0..41 {
            brush.row((0, y), &mut whole, &mut places);
            for from in [1, 2, 7, 50] {
                let mut part = vec![0; 97 - from - y as usize % 5];
                brush.row((from as i32, y), &mut part, &mut places);
                let is_near = |a: u32, b: u32| on_white(a).iter().zip(on_white(b)).all(|(a, b)| (a - b).abs() < 3);
                let away = part.iter().zip(&whole[from..]).filter(|(a, b)| !is_near(**a, **b)).count();
                assert!(away <= 1, "{text} linha {y} a partir de {from}");
            }
        }
    }
}

#[test]
fn only_real_gradients_are_read() {
    let units = VIEW.units(16.0, 16.0);
    let read = |text: &str| Gradient::read(text, 0xff00_0000, &units);
    for text in [
        "linear-gradient()", "linear-gradient(red)", "linear-gradient(red, 20%)", "linear-gradient(20%, red, blue)", "linear-gradient(red, 10%, 20%, blue)", "linear-gradient(to, red, blue)",
        "linear-gradient(to left right, red, blue)", "linear-gradient(left, red, blue)", "linear-gradient(red blue, green)", "linear-gradient(red 1% 2% 3%, blue)", "linear-gradient(in, red, blue)",
        "linear-gradient(in nada, red, blue)", "radial-gradient(circle 10%, red, blue)", "radial-gradient(at, red, blue)", "radial-gradient(10px 20px 30px, red, blue)", "conic-gradient(from, red, blue)",
        "conic-gradient(red 10px, blue)", "outro-gradient(red, blue)", "-moz-linear-gradient(red, blue)", "gradient(red, blue)", "red", "linear-gradient(red, blue", "linear-gradient(,,)",
    ] {
        assert!(read(text).is_none(), "{text}");
    }
    // Uns quantos bocados de texto à sorte, para ver se nada rebenta.
    let words = ["red", "blue 20%", "45deg", "to", "left", "top", "in oklch longer hue", "in", "hue", "circle", "at", "50%", "-1e30px", "0", "from", "1e38deg", ",", "calc(1px + 2%)", "transparent", "closest-side", "oklch(70% 2 1e9)", "hsl(1 2% 3%)", "none", "1e-30%"];
    let mut seed = 7u32;
    let mut next = |most: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % most
    };
    let mut good = 0;
    for _ in 0..200_000 {
        let kind = ["linear", "radial", "conic", "repeating-linear", "repeating-radial", "repeating-conic", "-webkit-linear"][next(7)];
        let mut inside = String::new();
        for _ in 0..next(7) + 1 {
            inside.push_str(words[next(words.len())]);
            inside.push_str([" ", ", ", ", "][next(3)]);
        }
        let Some(gradient) = read(&format!("{kind}-gradient({})", inside.trim_end_matches([' ', ',']))) else { continue };
        good += 1;
        let size = [(0.0, 0.0), (1.0, 1.0), (300.0, 2.0), (4000.0, 4000.0)][next(4)];
        Brush::new(gradient.ready(size), 1.0).row((next(500) as i32 - 100, next(50) as i32), &mut vec![0; next(40) + 1], &mut Vec::new());
    }
    assert!(good > 1_000, "{good}");
}

/// As camadas de `background`, e o que ele deixa quando não se percebe.
#[test]
fn backgrounds_have_many_layers() {
    let units = VIEW.units(16.0, 16.0);
    let look = |rules: &[(&str, &str)]| {
        let mut look = Look::new(&Letters::new(16.0, 0));
        let answers: Vec<bool> = rules.iter().map(|(name, value)| look.set(name, value, &units, &"".into()).is_some()).collect();
        (look, answers)
    };
    let (one, _) = look(&[("background", "url(a.png) no-repeat 10px 20px/30px, linear-gradient(red, blue) content-box fixed, radial-gradient(red, blue) center / cover padding-box border-box #123456")]);
    let layers = one.layers();
    assert_eq!((layers.len(), one.paper), (3, 0xff12_3456));
    assert_eq!((layers[0].way.repeats, layers[1].way.is_fixed, layers[1].way.origin, layers[1].way.clip), ([Repeat::Once; 2], true, Edge::Content, Edge::Content));
    assert_eq!((layers[2].way.origin, layers[2].way.clip, one.paper_edge()), (Edge::Padding, Edge::Border, Edge::Border));
    // As listas mais curtas começam outra vez, e a ordem por que se escrevem não importa.
    let (two, _) = look(&[("background-repeat", "no-repeat, repeat-x"), ("background-image", "linear-gradient(red, blue), none, linear-gradient(red, blue), url('b, c.png')")]);
    assert_eq!(two.layers().iter().map(|layer| layer.way.repeats).collect::<Vec<_>>(), [[Repeat::Once; 2], [Repeat::Once; 2], [Repeat::Again, Repeat::Once]]);
    // Uma coisa mal escrita não estraga o que já lá estava.
    let (three, answers) = look(&[("background", "linear-gradient(red, blue)"), ("background", "linear-gradient(red)"), ("background", "red, blue"), ("background", "coisa"), ("background-size", "1px 2px 3px"), ("background-clip", "tudo")]);
    assert_eq!((three.layers().len(), &answers[..]), (1, &[true, false, false, false, false, false][..]));
    let (four, _) = look(&[("background", "linear-gradient(red, blue)"), ("background", "none")]);
    assert_eq!((four.layers().len(), four.backs), (0, None));
    // `text` também se pode dizer aqui, e é só dessa camada.
    let (five, answers) = look(&[("background", "linear-gradient(red, blue) text space round, linear-gradient(red, blue)"), ("background-size", "-5px"), ("background", "red, red text")]);
    assert_eq!((five.is_for_letters(), five.paper_edge(), &answers[..]), (true, Edge::Border, &[true, false, false][..]));
    assert_eq!((five.layers()[0].way.repeats, five.layers()[1].way.clip), ([Repeat::Space, Repeat::Round], Edge::Border));
    let (six, _) = look(&[("background", "red text")]);
    assert_eq!((six.paper, six.paper_edge()), (0xffff_0000, Edge::Text));
}

#[test]
fn letters_can_take_the_background_of_a_box() {
    let layout = dressed(
        "<style>.t { background: linear-gradient(red, blue); -webkit-background-clip: text; color: transparent; padding: 5px }</style><h1 class=t>Um <b>dois</b> <i style='color: green'>três</i></h1><p>a <span class=t>b c</span> d <span style='color: transparent'>nada</span></p>",
        VIEW,
    );
    let texts: Vec<(&str, bool)> = layout.items.iter().filter_map(|item| if let Kind::Text { text, dip, .. } = &item.kind { Some((&text[..], matches!(dip, Dip::From(..)))) } else { None }).collect();
    assert_eq!(texts, [("Um", true), ("dois", true), ("três", false), ("a", false), ("b c", true), ("d", false)]);
    // O lugar da caixa conta-se a partir do texto.
    for item in &layout.items {
        if let Kind::Text { dip: Dip::From(panel, area), .. } = &item.kind {
            assert!(area.x <= -5 && area.y <= 0 && area.w >= item.w + 10 && panel.layers.len() == 1);
        }
        assert!(!matches!(&item.kind, Kind::Panel(panel) if !panel.layers.is_empty()));
    }
}

#[test]
fn the_page_takes_the_background_of_the_body() {
    let first = |source: &str| {
        let layout = dressed(source, VIEW);
        let panels: Vec<(i32, i32, Option<i32>)> = layout.items.iter().filter_map(|item| if let Kind::Panel(panel) = &item.kind { Some((item.w, item.h, panel.tall)) } else { None }).collect();
        (layout.items[layout.order[0] as usize].kind.clone(), panels)
    };
    let (under, panels) = first("<style>* { margin: 0 } body { height: 100px; background: linear-gradient(red, blue) } p { position: relative; z-index: -5 }</style><body><p>olá");
    assert_eq!(panels, [(948, 574, Some(100))]);
    assert!(matches!(under, Kind::Panel(_)));
    // Se a de fora já tem um, a outra fica com o seu.
    let (_, panels) = first("<style>* { margin: 0 } html { background: linear-gradient(red, blue) } body { height: 100px; background: linear-gradient(red, blue) }</style><html><body>olá");
    assert_eq!(panels, [(948, 574, Some(100)), (948, 100, None)]);
}
