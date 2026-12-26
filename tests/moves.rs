//! O que se mexe nas páginas: as mudanças suaves, as animações e as caixas que rodam.

use crate::bend::{Bend, Sheet};
use crate::css::moves::Told;
use crate::css::values::Length;
use crate::dom::World;
use crate::html::Document;
use crate::page::{self, Area};
use crate::selector::Now;

fn open(source: &str) -> World {
    let mut document = Document::parse(source);
    document.complete(0);
    let mut world = World::new(document);
    (world.width, world.height, world.size) = (800, 600, 16);
    world.settle();
    world
}

fn named(world: &World, name: &str) -> usize {
    world.document.nodes.iter().position(|node| node.attribute("id") == Some(name)).unwrap()
}

/// Deixa passar o tempo até esta altura. Verdadeiro se mudou alguma coisa.
fn wait(world: &mut World, time: u64) -> bool {
    world.time = time;
    let now = Now { hover: world.hover, time, ..Now::default() };
    let view = world.view();
    page::step(&world.document, &world.sizes, &mut world.styles, now, view, &mut world.layout)
}

/// Põe o rato por cima desta etiqueta, a esta hora.
fn point(world: &mut World, name: Option<&str>, time: u64) {
    world.hover = name.map(|name| named(world, name));
    world.time = time;
    world.arrange();
}

fn width(world: &mut World) -> i32 {
    let node = named(world, "a");
    world.place(node).unwrap().2
}

fn told(world: &mut World) -> Vec<(&'static str, String, i32)> {
    world.styles.told().into_iter().map(|Told { event, name, time, .. }| (event, name.to_string(), (time * 1000.0).round() as i32)).collect()
}

#[test]
fn a_change_takes_its_time_and_comes_back_from_where_it_was() {
    let mut world = open("<style>#a { width: 100px; height: 10px; transition: width 1s linear } #a:hover { width: 300px }</style><div id=a></div>");
    // O que acaba de aparecer não vem de lado nenhum.
    assert_eq!((width(&mut world), world.styles.next(0)), (100, None));
    point(&mut world, Some("a"), 1000);
    assert_eq!((width(&mut world), world.styles.next(1000)), (100, Some(0)));
    assert!(wait(&mut world, 1500));
    assert_eq!(width(&mut world), 200);
    // Tirar o rato a meio volta pelo mesmo caminho, e só demora o que já tinha andado.
    point(&mut world, None, 1500);
    assert_eq!(width(&mut world), 200);
    wait(&mut world, 1750);
    assert_eq!(width(&mut world), 150);
    wait(&mut world, 2000);
    assert_eq!((width(&mut world), world.styles.next(2000)), (100, None));
    assert_eq!(told(&mut world), [("transitionend", String::from("width"), 500)]);
    // Com tudo parado não há nada para fazer.
    assert!(!wait(&mut world, 9000));
}

#[test]
fn a_change_can_wait_and_some_are_at_once() {
    let mut world = open("<style>#a { width: 100px; height: 10px; color: red; transition: width .5s linear 2s } #a:hover { width: 200px; color: blue }</style><div id=a></div>");
    point(&mut world, Some("a"), 0);
    let node = named(&world, "a");
    let color = |world: &World| world.layout.looks[node].as_ref().unwrap().show("color").unwrap();
    assert_eq!((width(&mut world), color(&world)), (100, String::from("rgb(0, 0, 255)")));
    assert_eq!(world.styles.next(500), Some(1500));
    wait(&mut world, 2250);
    assert_eq!(width(&mut world), 150);
}

#[test]
fn animations_begin_repeat_and_end() {
    let source = "<style>@keyframes anda { from { width: 100px } to { width: 200px } }
        #a { width: 50px; height: 10px; animation: anda 1s linear 500ms 2 alternate forwards }</style><div id=a></div>";
    let mut world = open(source);
    let seen = [0, 250, 499, 500, 750, 1000, 1500, 1750, 2499, 2500, 3000].map(|time| {
        wait(&mut world, time);
        width(&mut world)
    });
    assert_eq!(seen, [50, 50, 50, 100, 125, 150, 200, 175, 100, 100, 100]);
    assert_eq!(world.styles.next(3000), None);
    let all = told(&mut world);
    assert_eq!(all.first().unwrap().0, "animationstart");
    assert_eq!(all.last().unwrap(), &("animationend", String::from("anda"), 2000));
}

#[test]
fn what_only_turns_does_not_need_everything_put_in_place_again() {
    let source = "<style>@keyframes gira { to { transform: rotate(360deg) } } #a { width: 100px; height: 20px; animation: gira 1s linear infinite }</style>
        <p>antes</p><div id=a>roda <b id=b>dentro</b></div><p>depois</p>";
    let mut world = open(source);
    for time in [1, 130, 250, 777, 1400] {
        assert!(wait(&mut world, time));
        let quick: Vec<_> = ["a", "b"].map(|name| named(&world, name)).into_iter().map(|node| world.place(node)).collect();
        let bends = world.layout.bends.clone();
        world.arrange();
        let slow: Vec<_> = ["a", "b"].map(|name| named(&world, name)).into_iter().map(|node| world.place(node)).collect();
        assert_eq!((quick, bends), (slow, world.layout.bends.clone()), "{time}");
    }
}

#[test]
fn a_click_on_something_turned_finds_it() {
    let world = open(include_str!("paginas/estilos/tortas.html"));
    // Que caixa o Chromium encontra em cada sítio: a primeira é a um, e zero é nenhuma.
    let theirs = [(55, 35, 1), (105, 85, 1), (25, 15, 0), (175, 55, 3), (295, 55, 3), (375, 45, 4), (445, 75, 4), (565, 65, 5), (595, 135, 5), (55, 145, 6), (115, 165, 6), (85, 165, 7), (245, 145, 8), (335, 195, 8), (385, 115, 10), (435, 205, 10), (545, 145, 11), (595, 215, 11), (505, 125, 0), (675, 155, 12), (745, 185, 12)];
    let boxes: Vec<usize> = (0..world.document.nodes.len()).filter(|node| matches!(&world.document.nodes[*node].name[..], "div" | "b" | "p")).collect();
    for (x, y, wanted) in theirs {
        let node = page::at(&world.document, &world.layout, x, y);
        let ours = node.and_then(|node| boxes.iter().position(|one| *one == node)).map_or(0, |at| at + 1);
        assert_eq!(ours, wanted, "{x} {y}");
    }
}

/// Uma folha de dois por dois pontos, com um livre à volta, pintada torta em cima de quatro por quatro.
fn bent(matrix: [f32; 4]) -> Vec<u32> {
    let area = Area { x: 1, y: 1, w: 2, h: 2 };
    let room = Sheet::room(area).unwrap();
    let (a, b, c, d) = (0x102030, 0x405060, 0x708090, 0xa0b0c0);
    let on = |back: u32| {
        let mut all = vec![back; 16];
        (all[5], all[6], all[9], all[10]) = (a, b, c, d);
        all
    };
    let bend = Bend { matrix, origin: [Length::Sum(1.0, 0.0), Length::Sum(1.0, 0.0)], area, ..Bend::default() };
    let pixels = Sheet::between(room, on(0), &on(0xffffff)).bent(&bend.turn(0), area).unwrap();
    Sheet { area, pixels }.into_pixels()
}

#[test]
fn turning_a_picture_moves_its_dots() {
    let [a, b, c, d] = [0xff10_2030, 0xff40_5060, 0xff70_8090, 0xffa0_b0c0];
    assert_eq!(bent([1.0, 0.0, 0.0, 1.0]), [a, b, c, d]);
    assert_eq!(bent([-1.0, 0.0, 0.0, 1.0]), [b, a, d, c]);
    // Um quarto de volta, no sentido dos ponteiros do relógio.
    assert_eq!(bent([0.0, 1.0, -1.0, 0.0]), [c, a, d, b]);
    // Ao dobro só se vê o meio, com as cores misturadas.
    let big = bent([2.0, 0.0, 0.0, 2.0]);
    assert!(big.iter().all(|dot| dot >> 24 == 255), "{big:x?}");
}
