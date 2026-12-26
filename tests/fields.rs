//! As contas dos campos de números, datas e cores.

use crate::dom::World;
use crate::fields::{self, Limits, Moment, Typing, Unit, When};
use crate::html::Document;
use crate::page::{self, Field};
use crate::reader::{self, Numbers};

const KINDS: [When; 5] = [When::Date, When::Month, When::Week, When::Time, When::Both];

#[test]
fn days_are_the_ones_of_the_calendar() {
    assert_eq!(fields::days(1970, 1, 1), 0);
    assert_eq!(fields::days(2000, 3, 1), 11_017);
    // Dia a dia, mais de quatro séculos: cada um vem a seguir ao outro.
    let (mut year, mut month, mut day) = (1890, 1, 1);
    for count in fields::days(1890, 1, 1)..fields::days(2310, 1, 1) {
        assert_eq!((fields::days(year, month, day), fields::date(count)), (count, (year, month, day)));
        day += 1;
        if day > fields::month_length(year, month) {
            (month, day) = (month + 1, 1);
        }
        if month > 12 {
            (year, month) = (year + 1, 1);
        }
    }
    // As semanas começam à segunda, e a primeira é a que tem a primeira quinta.
    assert_eq!(fields::week(fields::days(2026, 12, 26)), (2026, 52));
    assert_eq!(fields::week(fields::days(2021, 1, 3)), (2020, 53));
    assert_eq!(fields::week(fields::days(2024, 12, 30)), (2025, 1));
    assert_eq!(fields::weekday(fields::week_start(2020, 53)), 0);
}

#[test]
fn what_is_written_is_read_again() {
    let all = [(When::Date, "2026-12-26"), (When::Month, "0987-02"), (When::Week, "2026-W53"), (When::Time, "23:59"), (When::Both, "2026-12-26T00:05"), (When::Time, "07:08:09")];
    for (when, text) in all {
        let moment = Moment::read(when, text).unwrap();
        assert_eq!(moment.write(when), text);
        assert_eq!(Moment::from_count(when, moment.count(when).unwrap()).unwrap().write(when), text);
    }
    for when in KINDS {
        for text in ["", " ", "-", "2026", "2026-", "2026-2-3", "2026-02-30", "24:00", "2026-W00", "a26-01-01", "2026-01-01T", "é:é", "99999999999999999999-01-01"] {
            assert_eq!(Moment::read(when, text), None, "{text}");
        }
    }
}

#[test]
fn a_date_is_typed_number_by_number() {
    let units = Moment::units(When::Date, false);
    assert_eq!(units, [Unit::Day, Unit::Month, Unit::Year]);
    let typed = |digits: &str| {
        let mut typing = Typing::new(When::Date, "");
        digits.chars().for_each(|digit| typing.digit(&units, digit.to_digit(10).unwrap()));
        typing
    };
    assert_eq!(typed("26122026").moment.write(When::Date), "2026-12-26");
    // Um 4 já só pode ser o dia quatro, e um 7 o mês sete.
    assert_eq!(typed("472026").moment.write(When::Date), "2026-07-04");
    // Por acabar, ainda não vale nada.
    assert_eq!(typed("2612").moment.write(When::Date), "");
    assert_eq!(typed("2612").at, 2);
    let now = Moment::read(When::Date, "2026-12-26").unwrap();
    let mut moment = Moment::default();
    moment.turn(Unit::Day, 1, &now);
    moment.turn(Unit::Month, -1, &now);
    moment.turn(Unit::Year, 1, &now);
    assert_eq!(moment.write(When::Date), "2026-12-01");
    let mut last = Moment::read(When::Date, "2026-12-31").unwrap();
    last.turn(Unit::Day, 1, &now);
    assert_eq!(last.get(Unit::Day), Some(1));
}

#[test]
fn numbers_stay_on_their_steps() {
    let limits = Limits { least: Some(1.0), most: Some(10.0), step: Some(2.0), base: 1.0 };
    assert_eq!([0.0, 3.9, 4.1, 99.0].map(|value| limits.hold(value)), [1.0, 3.0, 5.0, 9.0]);
    assert!(limits.is_on_step(7.0) && !limits.is_on_step(8.0));
    assert_eq!((limits.moved(4.0, 1.0), limits.moved(4.0, -1.0), limits.moved(9.0, 1.0)), (5.0, 3.0, 9.0));
    let tenths = Limits { least: None, most: None, step: Some(0.1), base: 0.0 };
    let mut value = 0.0;
    for _ in 0..3 {
        value = tenths.moved(value, 1.0);
    }
    assert_eq!(tenths.text(Field::Number, value), "0.3");
}

#[test]
fn colors_go_around_the_wheel() {
    for color in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x7c6cff, 0x123456, 0x808080] {
        assert_eq!(fields::from_wheel(fields::to_wheel(color)), color, "{color:06x}");
    }
}

#[test]
fn long_text_is_split_where_it_fits() {
    let rows = |text: &str, wraps: bool| fields::rows(text, 5.0, wraps, &|text| text.chars().count() as f32).into_iter().map(|(from, to)| text[from..to].trim_end().to_string()).collect::<Vec<_>>();
    assert_eq!(rows("um dois três", true), ["um", "dois", "três"]);
    assert_eq!(rows("açúcares", true), ["açúca", "res"]);
    assert_eq!(rows("a\n\nb", true), ["a", "", "b"]);
    assert_eq!(rows("um dois três", false), ["um dois três"]);
    assert_eq!(rows("", true), [""]);
    assert_eq!(rows("fim\n", true), ["fim", ""]);
}

fn world(source: &str) -> World {
    let mut document = Document::parse(source);
    document.complete(0);
    let mut world = World::new(document);
    (world.width, world.height, world.size) = (800, 600, 16);
    world.settle();
    world
}

#[test]
fn fields_say_what_they_have() {
    let world = world(
        "<label>Volume <input type=range max=11 value=7></label><p><input type=date aria-label=Dia value=2026-12-26><p><input type=time aria-label=Hora>
        <p><input type=color aria-label=Tinta value=#ff0000><p><select multiple aria-label=Levar><option selected>Pão<option>Queijo</select>
        <p><input type=number aria-label=Quantos value=3><p>Feito: <progress value=1 max=4></progress>",
    );
    let mut numbers = Numbers::default();
    numbers.update(&world.document, &world.layout, &[]);
    let text = reader::read(&world.document, &Default::default(), &world.layout, &numbers);
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).map(str::trim).collect();
    assert_eq!(
        lines,
        [
            "Volume [barra 1]: 7 (de 0 a 11)",
            "[data 2] Dia: 2026-12-26",
            "[hora 3] Hora: (vazio)",
            "[cor 4] Tinta: #ff0000",
            "[lista 5] Levar: *Pão*, Queijo",
            "[campo 6] Quantos: 3",
            "Feito: [25%]",
        ]
    );
}

#[test]
fn a_page_window_covers_the_rest() {
    let mut world = world("<style>p { color: red }</style><button id=b>fora</button><dialog open id=d style='width: 100px'><button id=c>dentro</button></dialog>");
    let named = |world: &World, name: &str| world.document.nodes.iter().position(|node| node.attribute("id") == Some(name)).unwrap();
    let (outer, window, inner) = (named(&world, "b"), named(&world, "d"), named(&world, "c"));
    let hit = |world: &mut World, node: usize| {
        let (x, y, w, h) = world.place(node).unwrap();
        page::at(&world.document, &world.layout, x + w / 2, y + h / 2)
    };
    let found = hit(&mut world, outer).unwrap();
    assert!(world.document.is_inside(found, outer));
    world.document.nodes[window].attributes.push((String::from(crate::selector::MODAL), String::from("1")));
    let world = &mut {
        let mut fresh = World::new(std::mem::replace(&mut world.document, Document::parse("")));
        (fresh.width, fresh.height, fresh.size) = (800, 600, 16);
        fresh.settle();
        fresh
    };
    // Fica ao meio da janela, e o que está por trás já não responde.
    let (x, y, w, h) = world.place(window).unwrap();
    assert!((2 * x + w - 800).abs() <= 1 && (2 * y + h - 600).abs() <= 1, "{x} {y} {w} {h}");
    assert_eq!(hit(world, outer), Some(window));
    let found = hit(world, inner).unwrap();
    assert!(world.document.is_inside(found, inner));
}
