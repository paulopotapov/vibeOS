//! O que os programas pintam num `<canvas>` tem de ficar como o Chromium o pinta: os `.png` de
//! `tests/paginas/telas` são o que ele lá pôs ao correr as mesmas páginas.

use crate::dom;
use crate::picture;
use crate::scripts::{with_room, Page};

/// As cores de um ponto, já com a transparência metida nelas: num que mal se vê pouco importa a cor.
fn inks(dot: u32) -> [i32; 4] {
    let alpha = (dot >> 24) as i32;
    let ink = |shift: u32| (dot >> shift & 255) as i32 * alpha / 255;
    [ink(16), ink(8), ink(0), alpha]
}

#[test]
fn canvases_look_like_chromium_paints_them() {
    let all: [(&str, &str, &[u8]); 3] = [
        ("formas", include_str!("paginas/telas/formas.html"), include_bytes!("paginas/telas/formas.png")),
        ("letras", include_str!("paginas/telas/letras.html"), include_bytes!("paginas/telas/letras.png")),
        ("tintas", include_str!("paginas/telas/tintas.html"), include_bytes!("paginas/telas/tintas.png")),
    ];
    with_room(move || {
        for (name, source, theirs) in all {
            let theirs = picture::decode(theirs, 1 << 20).unwrap();
            let mut page = Page::open(source, 1 << 20);
            page.wait(200.0);
            assert_eq!(page.said, Vec::<String>::new());
            let world = dom::world(&mut page.machine);
            let node = world.document.nodes.iter().position(|node| node.attribute("id") == Some("tela")).unwrap();
            let easel = world.easels[&node].borrow();
            if let Ok(folder) = std::env::var("TELAS") {
                std::fs::write(format!("{folder}/{name}.png"), crate::picture_writer::png(easel.width, &easel.dots, true)).unwrap();
            }
            assert_eq!((easel.width, easel.height), (theirs.width, theirs.height), "{name}");
            let away = |(ours, theirs): (&u32, &u32)| inks(*ours).iter().zip(inks(*theirs)).map(|(ours, theirs)| (ours - theirs).abs()).max().unwrap();
            let all: Vec<i32> = easel.dots.iter().zip(&theirs.pixels).map(away).collect();
            // Nas pontas, cada um suaviza à sua maneira, e o Chromium faz as curvas com poucos
            // bocados. Uma forma fora do sítio dava muitos pontos destes.
            let far: Vec<usize> = (0..all.len()).filter(|at| all[*at] > 80).collect();
            let places: Vec<(usize, usize, i32)> = far.iter().take(12).map(|at| (at % theirs.width, at / theirs.width, all[*at])).collect();
            assert!(far.len() <= all.len() / 1000, "{name}: {} pontos longe, como {places:?}", far.len());
        }
    });
}
