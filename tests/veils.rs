//! Os filtros, os recortes, as máscaras e as misturas de cores.

use crate::browser::arrange;
use crate::css::look::{Letters, Look};
use crate::css::veil::{Blend, Cut, Filter, Join};
use crate::css::View;
use crate::html::Document;
use crate::page::{Area, Kind, Sizes};
use crate::rounds::Round;
use crate::veils::{blend_row, filter, fog, spill, Beyond, Outline};

const VIEW: View = View { width: 800, height: 600, size: 16, is_paper: false };

fn next(seed: &mut u32, most: u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed % most
}

fn dressed(name: &str, value: &str) -> Option<Look> {
    let mut look = Look::new(&Letters::new(20.0, 0));
    look.set(name, value, &VIEW.units(20.0, 16.0), &"".into())?;
    Some(look)
}

/// O que o Chromium responde a quem pergunta. Vazio é o que ele não percebe.
#[test]
fn veils_read_like_chromium() {
    let theirs = [
        ("filter", r#"blur(1em) brightness(50%) hue-rotate(.5turn)"#, r#"blur(20px) brightness(0.5) hue-rotate(180deg)"#),
        ("filter", r#"blur() invert() opacity(200%)"#, r#"blur(0px) invert(1) opacity(1)"#),
        ("filter", r#"brightness(300%) sepia(3) contrast(0)"#, r#"brightness(3) sepia(1) contrast(0)"#),
        ("filter", r#"drop-shadow(2px 3px red)"#, r#"drop-shadow(rgb(255, 0, 0) 2px 3px 0px)"#),
        ("filter", r#"drop-shadow(#00f8 2px 3px 4px) blur(0)"#, r#"drop-shadow(rgba(0, 0, 255, 0.533) 2px 3px 4px) blur(0px)"#),
        ("filter", r#"none"#, r#"none"#),
        ("filter", r#"blur(-1px)"#, r#""#),
        ("filter", r#"blur(3)"#, r#""#),
        ("filter", r#"blur(1px),blur(2px)"#, r#""#),
        ("filter", r#"coisa(1)"#, r#""#),
        ("filter", r#"drop-shadow(1px 2px 3px 4px red)"#, r#""#),
        ("filter", r#"hue-rotate(20)"#, r#""#),
        ("filter", r#"brightness(-1)"#, r#""#),
        ("filter", r#"drop-shadow(inset 1px 1px red)"#, r#""#),
        ("backdrop-filter", r#"blur(12px) saturate(180%)"#, r#"blur(12px) saturate(1.8)"#),
        ("clip-path", r#"circle()"#, r#"circle()"#),
        ("clip-path", r#"circle(30% at 10px 20%)"#, r#"circle(30% at 10px 20%)"#),
        ("clip-path", r#"circle(closest-side at right 10px bottom 20px)"#, r#"circle(at calc(100% - 10px) calc(100% - 20px))"#),
        ("clip-path", r#"ellipse(10px 20% at right)"#, r#"ellipse(10px 20% at 100% 50%)"#),
        ("clip-path", r#"inset(10px 20px)"#, r#"inset(10px 20px)"#),
        ("clip-path", r#"inset(1px 2px 3px 4px round 5px 6px)"#, r#"inset(1px 2px 3px 4px round 5px 6px)"#),
        ("clip-path", r#"inset(10% round 1px 2px / 3px)"#, r#"inset(10% round 1px 2px / 3px)"#),
        ("clip-path", r#"polygon(0 0, 100% 0, 50% 100%)"#, r#"polygon(0px 0px, 100% 0px, 50% 100%)"#),
        ("clip-path", r#"polygon(evenodd, 0 0, 10px 0, 50% 2em)"#, r#"polygon(evenodd, 0px 0px, 10px 0px, 50% 40px)"#),
        ("clip-path", r#"polygon(0 0, 1px)"#, r#""#),
        ("clip-path", r#"circle(-1px)"#, r#""#),
        ("clip-path", r#"inset()"#, r#""#),
        ("clip-path", r#"path(1)"#, r#""#),
        ("clip-path", r#"quadrado()"#, r#""#),
        ("clip-path", r#"none"#, r#"none"#),
        ("mix-blend-mode", r#"color-dodge"#, r#"color-dodge"#),
        ("mix-blend-mode", r#"tudo"#, r#""#),
        ("isolation", r#"isolate"#, r#"isolate"#),
        ("isolation", r#"sim"#, r#""#),
    ];
    for (name, value, wanted) in theirs {
        assert_eq!(dressed(name, value).and_then(|look| look.show(name)).unwrap_or_default(), wanted, "{name}: {value}");
    }
}

/// Um borrão feito devagar, ponto a ponto.
fn slow(pixels: &[u32], (w, h): (i32, i32), sigma: f64, beyond: Beyond) -> Vec<[f64; 4]> {
    let far = (sigma * 4.0) as i32 + 2;
    let weights: Vec<f64> = (-far..=far).map(|at| (-f64::from(at * at) / (2.0 * sigma * sigma)).exp()).collect();
    let whole: f64 = weights.iter().sum();
    let place = |at: i32, size: i32| match beyond {
        Beyond::Nothing => (0..size).contains(&at).then_some(at),
        Beyond::Mirror => Some(at.rem_euclid(2 * size)).map(|at| at.min(2 * size - 1 - at)),
    };
    let pass = |from: &[[f64; 4]], step: (i32, i32)| -> Vec<[f64; 4]> {
        (0..w * h).map(|at| {
            let mut sum = [0.0; 4];
            for (away, weight) in (-far..=far).zip(&weights) {
                let Some((x, y)) = place(at % w + away * step.0, w).zip(place(at / w + away * step.1, h)) else { continue };
                (0..4).for_each(|part| sum[part] += from[(y * w + x) as usize][part] * weight / whole);
            }
            sum
        }).collect()
    };
    let parts: Vec<[f64; 4]> = pixels.iter().map(|dot| dot.to_be_bytes().map(f64::from)).collect();
    pass(&pass(&parts, (1, 0)), (0, 1))
}

#[test]
fn blurs_are_close_to_the_slow_ones() {
    let mut seed = 99;
    for (sigma, size) in [(0.7, (31, 20)), (1.5, (40, 33)), (3.0, (50, 41)), (5.0, (64, 47)), (11.0, (90, 77)), (24.0, (130, 120))] {
        // Umas quantas caixas de cores, umas tapadas e outras nem por isso.
        let mut pixels = vec![0u32; (size.0 * size.1) as usize];
        for _ in 0..6 {
            let (x, y, w, h) = (next(&mut seed, size.0 as u32), next(&mut seed, size.1 as u32), next(&mut seed, 40) + 4, next(&mut seed, 40) + 4);
            let alpha = [255, 255, 120][next(&mut seed, 3) as usize];
            let color = alpha << 24 | next(&mut seed, alpha + 1) << 16 | next(&mut seed, alpha + 1) << 8 | next(&mut seed, alpha + 1);
            for (at, dot) in (0..).zip(&mut pixels) {
                if (x..x + w).contains(&(at % size.0 as u32)) && (y..y + h).contains(&(at / size.0 as u32)) {
                    *dot = color;
                }
            }
        }
        for beyond in [Beyond::Nothing, Beyond::Mirror] {
            let theirs = slow(&pixels, size, sigma, beyond);
            let mut ours = pixels.clone();
            fog(&mut ours, (size.0 as usize, size.1 as usize), sigma as f32, beyond, [&[], &[]]);
            // Nas beiras a folha pequena não calha certa com a grande: aí conta só a média.
            let edge = if sigma < 4.0 { 0 } else { (sigma * 2.0) as i32 };
            let inside = Area { x: edge, y: edge, w: size.0 - 2 * edge, h: size.1 - 2 * edge };
            let (mut most, mut sum) = (0.0f64, 0.0);
            for (at, (ours, theirs)) in (0..).zip(ours.iter().zip(&theirs)) {
                for (ours, theirs) in ours.to_be_bytes().into_iter().zip(theirs) {
                    let away = (f64::from(ours) - theirs).abs();
                    sum += away;
                    most = if inside.has(at % size.0, at / size.0) { most.max(away) } else { most };
                }
            }
            let mean = sum / f64::from(size.0 * size.1 * 4);
            assert!(most < if sigma < 1.0 { 9.0 } else { 3.0 } && mean < 1.6, "{sigma}: {most} {mean}");
        }
    }
}

#[test]
fn filters_dye_every_color() {
    let done = |value: &str, dot: u32| {
        let filters = Filter::read(value, &VIEW.units(16.0, 16.0), Default::default()).unwrap();
        // Nove, para passar pelos dois caminhos que o Assembly tem.
        let mut dots = vec![dot; 9];
        filter(&mut dots, (9, 1), &filters, Beyond::Nothing);
        assert!(dots.iter().all(|one| *one == dots[0]), "{value} {dots:x?}");
        dots[0]
    };
    let near = |value: &str, dot: u32, wanted: u32| {
        let ours = done(value, dot);
        assert!(ours.to_be_bytes().iter().zip(wanted.to_be_bytes()).all(|(ours, wanted)| ours.abs_diff(wanted) <= 1), "{value}: {ours:x} {wanted:x}");
    };
    near("invert(1)", 0xff10_2030, 0xffef_dfcf);
    near("brightness(2)", 0xff10_90ff, 0xff20_ffff);
    near("grayscale(1)", 0xffff_0000, 0xff36_3636);
    near("contrast(0)", 0xff12_3456, 0xff80_8080);
    near("opacity(.5)", 0xff80_4020, 0x8040_2010);
    near("hue-rotate(360deg)", 0xff12_3456, 0xff12_3456);
    // Num ponto meio transparente as contas fazem-se à cor que ele tem, e não à que se vê.
    near("invert(1)", 0x8000_0000, 0x8080_8080);
    near("invert(1)", 0, 0);
    // Nenhum faz uma cor maior do que o A dela.
    let mut seed = 5;
    for _ in 0..2_000 {
        let alpha = next(&mut seed, 256);
        let dot = alpha << 24 | next(&mut seed, alpha + 1) << 16 | next(&mut seed, alpha + 1) << 8 | next(&mut seed, alpha + 1);
        let value = ["invert(.7)", "brightness(9)", "contrast(4)", "sepia(1)", "saturate(20)", "hue-rotate(77deg)"][next(&mut seed, 6) as usize];
        let [top, colors @ ..] = done(value, dot).to_be_bytes();
        assert!(u32::from(top) == alpha && colors.iter().all(|one| *one <= top), "{value} {dot:x}");
    }
}

#[test]
fn odd_filters_do_no_harm() {
    let units = VIEW.units(16.0, 16.0);
    for value in ["blur(99999px)", "drop-shadow(99999px -99999px 9999px red)", "brightness(1e30)", "contrast(1e30) invert(1)", "hue-rotate(1e30deg)", "blur(1e30px)", "saturate(1e38) saturate(1e38)"] {
        let Some(filters) = Filter::read(value, &units, Default::default()) else { continue };
        assert!((0..100_000).contains(&spill(&filters)), "{value} {}", spill(&filters));
        for size in [(0, 0), (1, 1), (1, 40), (33, 2)] {
            for beyond in [Beyond::Nothing, Beyond::Mirror] {
                let mut dots = vec![0xff80_4020; size.0 * size.1];
                filter(&mut dots, size, &filters, beyond);
                assert_eq!(dots.len(), size.0 * size.1);
            }
        }
    }
}

#[test]
fn shapes_cover_what_a_click_finds() {
    let own = Round::new(Area { x: 10, y: 5, w: 80, h: 60 }, Default::default());
    let area = Area { x: 0, y: 0, w: 100, h: 70 };
    let shapes = [
        ("circle()", std::f64::consts::PI * 900.0),
        ("circle(farthest-side at 0 0)", std::f64::consts::PI * 1600.0 - 1020.0),
        ("ellipse(30px 20px)", std::f64::consts::PI * 600.0),
        ("inset(10px 20px)", 1600.0),
        ("inset(90%)", 0.0),
        ("polygon(50% 0, 100% 100%, 0 100%)", 2400.0),
        ("polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, 20% 20%, 80% 20%, 80% 80%, 20% 80%, 20% 20%)", 4800.0 - 48.0 * 36.0),
        ("path('M10 10H70V50H10Z')", 2400.0),
        ("xywh(10px 5px 50px 40px)", 2000.0),
        ("circle(0)", 0.0),
    ];
    for (value, wanted) in shapes {
        let (cut, _) = Cut::read(value, &VIEW.units(16.0, 16.0)).unwrap().unwrap();
        let shape = Outline::new(&cut, &own);
        let cover = shape.cover(area);
        let sum = cover.iter().map(|part| f64::from(*part) / 255.0).sum::<f64>();
        if !value.contains("farthest") {
            assert!((sum - wanted).abs() < 8.0, "{value}: {sum} {wanted}");
        }
        for (at, part) in (0..).zip(cover) {
            let has = shape.has(((at % area.w) as f32 + 0.5, (at / area.w) as f32 + 0.5));
            assert!(if has { part > 60 } else { part < 195 }, "{value} {at} {has} {part}");
        }
    }
}

#[test]
fn masks_join_and_colors_mix() {
    let joined = |join: Join| [(255, 255), (255, 0), (0, 255), (0, 0), (128, 128)].map(|(top, under)| join.mix(top, under));
    assert_eq!(joined(Join::Add), [255, 255, 255, 0, 192]);
    assert_eq!(joined(Join::Subtract), [0, 255, 0, 0, 64]);
    assert_eq!(joined(Join::Intersect), [255, 0, 0, 0, 64]);
    assert_eq!(joined(Join::Exclude), [0, 255, 255, 0, 128]);
    let mixed = |top: u32, under: u32, blend: Blend| {
        let mut under = [under];
        blend_row(&[top], &mut under, blend);
        under[0]
    };
    assert_eq!(mixed(0xffff_8000, 0xff80_80ff, Blend::Multiply), 0xff80_4000);
    assert_eq!(mixed(0xffff_0000, 0xff00_ff00, Blend::Screen), 0xffff_ff00);
    assert_eq!(mixed(0xffff_ffff, 0xff10_2030, Blend::Difference), 0xffef_dfcf);
    assert_eq!(mixed(0, 0xff10_2030, Blend::Difference), 0xff10_2030);
    // Onde não há nada por trás fica a cor como é, em qualquer das maneiras.
    for blend in [Blend::Normal, Blend::Multiply, Blend::Burn, Blend::Hue, Blend::Luminosity, Blend::Plus] {
        assert_eq!(mixed(0x8040_2010, 0, blend), 0x8040_2010, "{blend:?}");
    }
}

/// As caixas pintam-se pela ordem da página, mesmo as que estão fora do lugar.
#[test]
fn loose_boxes_keep_their_turn() {
    let colors = |source: &str| -> Vec<u32> {
        let layout = arrange(&Document::parse(source), &Sizes::new(), 800, 16);
        let mut items: Vec<_> = layout.items.iter().collect();
        items.sort_by(|a, b| a.layer.total_cmp(&b.layer));
        items.iter().filter_map(|item| match &item.kind {
            Kind::Fill(color) => Some(color & 0xff_ffff),
            Kind::Panel(panel) => Some(panel.paper & 0xff_ffff),
            _ => None,
        }).collect()
    };
    let style = "<style>div, i { height: 9px; width: 9px } .a { position: absolute } .r { position: relative }</style>";
    let shown = colors(&format!("{style}<div class=a style='background: #010101'></div><div class=r style='background: #020202'></div><div class=a style='background: #030303'><div class=a style='background: #040404'></div><div class=r style='background: #050505'></div></div><div class=r style='background: #060606'></div><p>a<i class=a style='background: #070707'></i>b</p><div class=r style='background: #080808'></div><div style='background: #090909'></div>"));
    assert_eq!(shown, [9, 1, 2, 3, 4, 5, 6, 7, 8].map(|one| one * 0x01_0101));
}
