//! Os desenhos de `tests/paginas/desenhos` têm de ficar como o Chromium os pinta (os `.png` ao
//! lado, que são fotografias dele).

use crate::dom::World;
use crate::html::Document;
use crate::page::{self, Kind};
use crate::reader::{self, Numbers};
use crate::svg::{self, Drawing};
use crate::{picture, saved};
use std::collections::BTreeMap;

/// Uma cor destas por cima de um papel branco.
fn over(dot: u32) -> [i32; 3] {
    let alpha = (dot >> 24) as i32;
    [16, 8, 0].map(|shift| ((dot >> shift & 0xff) as i32 * alpha + 255 * (255 - alpha) + 127) / 255)
}

#[test]
fn drawings_look_like_chromium_paints_them() {
    let all: [(&str, &[u8], &[u8]); 3] = [
        ("formas", include_bytes!("paginas/desenhos/formas.svg"), include_bytes!("paginas/desenhos/formas.png")),
        ("cores", include_bytes!("paginas/desenhos/cores.svg"), include_bytes!("paginas/desenhos/cores.png")),
        ("partes", include_bytes!("paginas/desenhos/partes.svg"), include_bytes!("paginas/desenhos/partes.png")),
    ];
    for (name, source, theirs) in all {
        let theirs = picture::decode(theirs, 1 << 20).unwrap();
        let drawing = Drawing::read(source).unwrap();
        assert_eq!(drawing.size(), (theirs.width as i32, theirs.height as i32), "{name}");
        let ours = drawing.draw(drawing.size());
        let away = |(ours, theirs): (&u32, &u32)| {
            let (ours, theirs) = (over(*ours), over(theirs | 0xff00_0000));
            (0..3).map(|at| (ours[at] - theirs[at]).abs()).max().unwrap()
        };
        let all: Vec<i32> = ours.iter().zip(&theirs.pixels).map(away).collect();
        // Nas pontas, cada um suaviza à sua maneira, e o Chromium faz as curvas com poucos
        // bocados. Uma forma fora do sítio dava muitos pontos destes.
        let far: Vec<usize> = (0..all.len()).filter(|at| all[*at] > 80).collect();
        let places: Vec<(usize, usize, i32)> = far.iter().take(12).map(|at| (at % theirs.width, at / theirs.width, all[*at])).collect();
        assert!(far.len() <= all.len() / 1000, "{name}: {} pontos longe, como {places:?}", far.len());
    }
}

fn world(source: &str) -> World {
    let mut world = World::new(Document::parse(source));
    (world.width, world.height, world.size) = (800, 600, 16);
    world.settle();
    world
}

/// As cores que se veem num desenho da página, sem as das pontas.
fn colors(world: &World, id: &str) -> Vec<u32> {
    let node = world.document.nodes.iter().position(|node| node.attribute("id") == Some(id)).unwrap();
    let dots = svg::draw(&world.document, &world.layout.looks, node, (20, 20));
    let mut seen: Vec<u32> = dots.into_iter().filter(|dot| dot >> 24 == 255).collect();
    seen.sort_unstable();
    seen.dedup();
    seen
}

#[test]
fn icons_take_the_colors_of_the_page() {
    // O que está escondido também se pode mostrar noutro sítio, com outra cor.
    let world = world(
        "<style>.a { color: #123456 } #dois path { fill: #00f }</style><div style='display: none'><svg><symbol id=casa viewBox='0 0 10 10'><path d='M0 0h10v10H0z'/></symbol></svg></div>
        <svg id=um class=a fill=currentColor><use href='#casa'/></svg><svg id=dois viewBox='0 0 1 1'><path d='M0 0h1v1H0'/></svg><svg id=tres><use href='#nada'/></svg><p>Depois",
    );
    assert_eq!(colors(&world, "um"), [0xff12_3456]);
    assert_eq!(colors(&world, "dois"), [0xff00_00ff]);
    assert_eq!(colors(&world, "tres"), []);
    // As etiquetas que se fecham a si próprias não engolem o resto da página.
    let depth = |text: &str| std::iter::successors(world.document.nodes.iter().position(|node| node.text.contains(text)), |node| world.document.nodes[*node].parent).count();
    assert_eq!(depth("Depois"), 3);
}

#[test]
fn broken_drawings_do_no_harm() {
    for source in [
        "", "<svg", "<svg/>", "<svg width=1e30 height=1e30><path d='M0 0L1e30 1e30 -1e30 1e38z' stroke=red stroke-width=1e20></svg>",
        "<svg id=a viewBox='0 0 0 0'><use href='#a'/><use href='#b'/><g id=b><use href='#b'/></g></svg>",
        "<svg width=10 height=10><path d='M'/><path d='A1 1'/><path d='M1 1A0 0 0 0 0 1 1a5 5 0 1111 1e9zzz'/><circle r=NaN /><circle r=-1 /></svg>",
        "<svg width=10 height=10><linearGradient id=x href='#y'/><linearGradient id=y href='#x'/><rect width=10 height=10 fill='url(#x)' stroke='url(#nada) red' stroke-dasharray='0 0 0'/></svg>",
        "<svg width=10 height=10><rect width=10 height=10 transform='scale(0) matrix(1 2) rotate(' stroke=red stroke-dasharray='.0001'/></svg>",
    ] {
        if let Some(drawing) = Drawing::read(source.as_bytes()) {
            assert_eq!(drawing.draw((16, 9)).len(), 16 * 9, "{source}");
        }
    }
}

#[test]
fn addresses_can_carry_a_file() {
    let read = |link: &str| page::unpack(link).map(|data| String::from_utf8_lossy(&data).into_owned());
    assert_eq!(read("data:,ol%C3%A1%20100%").as_deref(), Some("olá 100%"));
    assert_eq!(read("data:text/plain;base64,b2zDoQ==").as_deref(), Some("olá"));
    assert_eq!(read("data:text/plain;charset=utf-8;base64,b2zD%0A oQ").as_deref(), Some("olá"));
    assert_eq!(read("data:image/svg+xml;utf8,<svg a='1,2'>").as_deref(), Some("<svg a='1,2'>"));
    assert_eq!(read("data:;base64,a*b"), None);
    assert_eq!(read("data:sem virgula"), None);
}

#[test]
fn buttons_with_an_icon_say_their_name_once() {
    let mut world = world(
        "<style>button { color: red }</style><button><svg width=10 height=10><path d='M0 0h9v9'/></svg> <b>Guardar</b></button>
        <button aria-label=Procurar><svg width=10 height=10></svg></button><button>Simples</button><a href=/ title=Casa><svg width=10 height=10></svg></a>",
    );
    let pictures = world.layout.items.iter().filter(|item| matches!(item.kind, Kind::Picture(_))).count();
    assert_eq!(pictures, 3);
    let mut numbers = Numbers::default();
    numbers.update(&world.document, &world.layout, &[]);
    let text = reader::read(&world.document, &Default::default(), &world.layout, &numbers);
    assert_eq!(text.split_whitespace().collect::<Vec<_>>().join(" "), "[botão 1] Guardar [botão 2] Procurar [botão 3] Simples [link 4] Casa");
    // Carregar no desenho ou nas letras é carregar no botão.
    let button = world.document.find("button").unwrap();
    let (x, y, w, h) = world.place(button).unwrap();
    for (x, y) in [(x + 8, y + h / 2), (x + w - 12, y + h / 2), (x + 1, y + 1)] {
        let hit = page::at(&world.document, &world.layout, x, y).unwrap();
        assert!(world.document.is_inside(hit, button), "{x} {y}");
    }
}

#[test]
fn what_sites_keep_survives_the_trip_to_the_disk() {
    let all: BTreeMap<String, String> = [("", "vazio"), ("nome", ""), ("a\tb\n", "linha\r\n\\n \\ fim\\"), ("ção", "{\"x\":1}")].map(|(name, value)| (name.to_string(), value.to_string())).into();
    assert_eq!(saved::read(&saved::write(&all)), all);
    assert_eq!(saved::write(&all).lines().count(), 4);
    assert!(saved::read("lixo sem tab\n\n").is_empty());
    let file = |origin: &str| saved::file(origin);
    assert_eq!(file("https://site.pt").as_deref(), Some("/sites/https+site.pt.txt"));
    assert_eq!(file("http://site.pt:8080").as_deref(), Some("/sites/http+site.pt=8080.txt"));
    assert_eq!(file("/exemplos/cafe.html").as_deref(), Some("/sites/disco+exemplos+cafe.html.txt"));
    // Ninguém consegue sair da pasta nem ficar com o ficheiro de outro.
    assert_eq!(file("http://../../definicoes").as_deref(), Some("/sites/http+..+..+definicoes.txt"));
    assert_ne!(file("/a+b"), file("/a/b"));
    assert_eq!(file(""), None);
    assert_eq!(file(&format!("http://{}", "a".repeat(300))), None);
}

#[test]
fn use_takes_shapes_from_another_file() {
    let world = world("<svg id=a width=20 height=20 fill=\"#ff0000\"><use href=\"/s/icones.svg#menu\"/></svg>");
    let file = Drawing::read(br##"<svg xmlns="http://www.w3.org/2000/svg"><defs><symbol id="menu" viewBox="0 0 2 2"><path fill="currentColor" d="M0 0h2v2H0z"/></symbol></defs></svg>"##).unwrap();
    let node = world.document.nodes.iter().position(|node| node.attribute("id") == Some("a")).unwrap();
    let painted = |files: &svg::Files| svg::draw_with(&world.document, &world.layout.looks, node, (20, 20), files).iter().filter(|dot| *dot >> 24 == 255).count();
    // Enquanto o ficheiro não vem, não há nada para ver.
    assert_eq!(painted(&[]), 0);
    assert_eq!(painted(&[("/s/icones.svg", &file)]), 400);
    assert_eq!(painted(&[("outro.svg", &file)]), 0);
}
