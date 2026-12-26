//! Os cantos, as bordas e as sombras das caixas.

use crate::css::look::{Letters, Look, Stroke};
use crate::css::View;
use crate::page::{Area, Kind};
use crate::rounds::{Corners, Round};
use crate::shades::{blurred, round_off, Curve, Shades};

const VIEW: View = View { width: 800, height: 600, size: 16, is_paper: false };

fn next(seed: &mut u32, most: u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed % most
}

/// Quanto de cada ponto está dentro, ponto a ponto.
fn cover(round: &Round, area: Area) -> Vec<u8> {
    let mut out = vec![0u8; (area.w * area.h) as usize];
    out.chunks_mut(area.w as usize).zip(area.y..).for_each(|(row, y)| round.row(y, area.x, row));
    out
}

#[test]
fn round_boxes_cover_what_they_should() {
    let whole = Area { x: -5, y: -5, w: 120, h: 90 };
    let own = Area { x: 0, y: 0, w: 100, h: 80 };
    // Uma elipse, pela conta que se sabe: pi vezes os dois raios.
    let ellipse = Round::new(own, [[50.0, 40.0]; 4]);
    let sum: f64 = cover(&ellipse, whole).iter().map(|dot| f64::from(*dot) / 255.0).sum();
    assert!((sum - 50.0 * 40.0 * std::f64::consts::PI).abs() < 6.0, "{sum}");
    // Os raios que não cabem encolhem todos por igual.
    assert_eq!(Round::new(own, [[200.0; 2]; 4]).corners, [[40.0; 2]; 4]);
    assert_eq!(Round::new(own, [[30.0, 0.0], [10.0; 2], [0.0; 2], [5.0; 2]]).corners, [[0.0; 2], [10.0; 2], [0.0; 2], [5.0; 2]]);
    // Em caixas de toda a maneira, o que se diz que está cheio está mesmo, e o que está fora não.
    let mut seed = 7;
    for _ in 0..2000 {
        let mut corners = Corners::default();
        corners.iter_mut().flatten().for_each(|size| *size = next(&mut seed, 60) as f32 / 1.5);
        let own = Area { x: next(&mut seed, 9) as i32 - 4, y: next(&mut seed, 9) as i32 - 4, w: next(&mut seed, 100) as i32, h: next(&mut seed, 80) as i32 };
        let round = Round::new(own, corners).grown(next(&mut seed, 9) as f32 - 4.0).inside([0.0, 1.5, 0.0, next(&mut seed, 4) as f32]);
        let (belt, most) = (round.belt(), round.area());
        for (at, dot) in cover(&round, whole).into_iter().enumerate() {
            let (x, y) = (whole.x + at as i32 % whole.w, whole.y + at as i32 / whole.w);
            assert!(!belt.has(x, y) || dot == 255, "{round:?} {x} {y} {dot}");
            assert!(most.has(x, y) || dot == 0, "{round:?} {x} {y} {dot}");
        }
        // Uma linha pedida aos bocados é igual à inteira.
        let mut part = [0u8; 13];
        round.row(3, 11, &mut part);
        let mut row = vec![0u8; whole.w as usize];
        round.row(3, whole.x, &mut row);
        assert_eq!(part[..], row[(11 - whole.x) as usize..][..13]);
    }
}

#[test]
fn shadows_are_the_box_blurred() {
    let curve = Curve::new();
    assert!((curve.at(0.0) - 0.5).abs() < 1e-6 && (curve.at(1.0) - 0.8427).abs() < 3e-3 && curve.at(9.0) == 1.0 && curve.at(-9.0) == 0.0);
    let shades = Shades::default();
    for (w, h, corners, sigma) in [(90, 50, [[0.0; 2]; 4], 5.0), (90, 50, [[20.0; 2]; 4], 4.0), (300, 200, [[12.0; 2]; 4], 6.0), (90, 50, [[0.0; 2], [30.0; 2], [0.0; 2], [30.0; 2]], 3.0), (40, 40, [[20.0; 2]; 4], 12.0), (200, 40, [[60.0, 20.0]; 4], 1.0)] {
        let cast = shades.cast(Round::new(Area { x: 7, y: 9, w, h }, corners), sigma);
        // O mesmo, mas a desfocar a caixa inteira ponto a ponto. Como cada ponto já é a média do que
        // tapa, espalha-se um pouco mais, e isso nota-se nos borrões pequenos.
        let slack = (4.0 + 4.0 / sigma) as u8;
        let area = cast.area;
        let slow = blurred(&cover(&Round::new(Area { x: 7, y: 9, w, h }, corners), area), area.w as usize, sigma);
        let mut row = vec![0u8; area.w as usize];
        for y in 0..area.h {
            cast.row(area.y + y, area.x, &mut row);
            for (x, (fast, slow)) in row.iter().zip(&slow[(y * area.w) as usize..]).enumerate() {
                assert!(fast.abs_diff(*slow) <= slack, "{w}x{h} {corners:?} {sigma}: ({x}, {y}) {fast} {slow}");
            }
        }
        // Fora dela não há nada, nem se se pedir mais do que a linha toda.
        let mut far = vec![9u8; 30];
        cast.row(area.y - 1, area.x, &mut far);
        assert!(far.iter().all(|dot| *dot == 0));
        cast.row(area.y + area.h / 2, area.x + area.w, &mut far);
        assert!(far.iter().all(|dot| *dot == 0));
    }
}

/// As que são grandes de mais para se guardarem fazem-se linha a linha, e têm de dar o mesmo.
#[test]
fn giant_shadows_need_no_sheet() {
    let shades = Shades::default();
    let mut row = vec![0u8; 400];
    // A beira de um círculo tão grande que é quase a direito, igual à de uma caixa a direito.
    let round = Round::new(Area { x: 0, y: 0, w: 60, h: 40 }, [[30.0, 20.0]; 4]).grown(1e5);
    let cast = shades.cast(round, 5.0);
    cast.row(20, -100_200, &mut row);
    let curve = Curve::new();
    for (x, dot) in row.iter().enumerate() {
        let wanted = (curve.at((x as f32 - 199.5) / 5.0) * 255.0) as u8;
        assert!(dot.abs_diff(wanted) <= 2, "{x}: {dot} {wanted}");
    }
    // Um borrão enorme, à volta de uma caixa pequena.
    let own = Round::new(Area { x: 500, y: 500, w: 200, h: 120 }, [[40.0; 2]; 4]);
    let cast = shades.cast(own, 140.0);
    let whole = Area { x: 0, y: 0, w: 1200, h: 1120 };
    let slow = blurred(&cover(&own, whole), 1200, 140.0);
    for y in (0..1120).step_by(80) {
        cast.row(y, 400, &mut row);
        for (x, dot) in row.iter().enumerate() {
            assert!(dot.abs_diff(slow[y as usize * 1200 + 400 + x]) <= 4, "{x} {y}");
        }
    }
}

#[test]
fn pictures_lose_their_corners() {
    let mut dots = vec![0xff12_3456u32; 40 * 20];
    round_off(&mut dots, (40, 20), [[10.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]]);
    assert_eq!((dots[0] >> 24, dots[39], dots[40 * 10], dots[40 * 19]), (0, 0xff12_3456, 0xff12_3456, 0xff12_3456));
}

#[test]
fn borders_and_shadows_are_read() {
    let units = VIEW.units(16.0, 16.0);
    let look = |rules: &[(&str, &str)]| {
        let mut look = Look::new(&Letters::new(16.0, 0));
        let answers: Vec<bool> = rules.iter().map(|(name, value)| look.set(name, value, &units, &"".into()).is_some()).collect();
        (look, answers)
    };
    let (one, _) = look(&[("border-radius", "1px 2px 3px / 50%"), ("border-top-left-radius", "7px 9px")]);
    assert_eq!(one.corners((100, 40)), [[7.0, 9.0], [2.0, 20.0], [3.0, 20.0], [2.0, 20.0]]);
    let (two, answers) = look(&[("box-shadow", "0 1px 2px red, inset 3px 4px 5px 6px blue"), ("box-shadow", "1px"), ("box-shadow", "1px 1px -2px red"), ("box-shadow", "1px 1px red blue"), ("text-shadow", "1px 1px 1px 1px"), ("text-shadow", "inset 1px 1px")]);
    assert_eq!(answers, [true, false, false, false, false, false]);
    assert_eq!(two.shadows.iter().map(|one| (one.is_inside, one.x, one.y, one.blur, one.spread, one.color)).collect::<Vec<_>>(), [(false, 0.0, 1.0, 2.0, 0.0, 0xffff_0000), (true, 3.0, 4.0, 5.0, 6.0, 0xff00_00ff)]);
    let (three, answers) = look(&[("border", "dashed 3px red"), ("border-left-style", "double"), ("outline", "2px dotted"), ("outline-offset", "4px"), ("border", "solid solid"), ("border", "1px 2px solid")]);
    assert_eq!((three.lines, &answers[4..]), ([Stroke::Dashed, Stroke::Dashed, Stroke::Dashed, Stroke::Double], &[false, false][..]));
    assert_eq!((three.outline.line, three.outline.width, three.outline.away, three.outline.color), (Stroke::Dotted, 2.0, 4.0, None));
    let (four, _) = look(&[("box-shadow", "0 0 1px red"), ("box-shadow", "none")]);
    assert!(four.shadows.is_empty());
}

#[test]
fn round_boxes_cut_what_is_inside() {
    let page = |rules: &str, inside: &str| crate::gradients::dressed(&format!("<style>.c {{ width: 200px; height: 100px; overflow: hidden; border-radius: 20px; {rules} }}</style><body style='margin: 0'><div class=c>{inside}</div>"), VIEW);
    let rounds = |layout: &crate::page::Layout| layout.items.iter().filter(|item| matches!(item.kind, Kind::Fill(_))).map(|item| item.round).collect::<Vec<_>>();
    let one = page("", "<p style='background: red; margin: 0; height: 30px'></p><p style='background: blue; margin: 0 30px; height: 30px'></p>");
    assert_eq!((rounds(&one), one.rounds.len()), (vec![1, 0], 1));
    assert_eq!((one.rounds[0].area.w, one.rounds[0].corners), (200, [[20.0; 2]; 4]));
    // Uma dentro da outra: a de dentro lembra-se da de fora.
    let two = page("border: 5px solid", "<div class=c style='border: 0; background: #0f0'><p style='background: red; margin: 0; height: 30px'></p></div>");
    assert_eq!((two.rounds[0].parent, two.rounds[1].parent, two.rounds[1].corners), (2, 0, [[15.0; 2]; 4]));
    assert!(rounds(&page("overflow: visible", "<p style='background: red; margin: 0; height: 30px'></p>")) == [0]);
}
