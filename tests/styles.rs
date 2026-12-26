//! As folhas de estilo: cada caixa das páginas de `tests/paginas/estilos` tem de ficar onde o
//! Chromium a pôs, e com as mesmas cores (os `.txt` ao lado). As letras
//! de lá foram as Liberation, que são também as nossas.

use std::rc::Rc;

use crate::dom::World;
use crate::faces::Face;
use crate::html::Document;

/// Dá à página as letras que ela pede, das que vêm com os exemplos.
pub fn fetch_letters(world: &mut World) {
    while let Some(key) = world.styles.book.next() {
        let data: &[u8] = match &key.1[..] {
            "caveat.woff2" => include_bytes!("../programs/exemplos/caveat.woff2"),
            "fraunces.woff2" => include_bytes!("../programs/exemplos/fraunces.woff2"),
            _ => &[],
        };
        world.styles.book.add(key, Face::open(data).map(Rc::new));
        world.arrange();
    }
}

/// O que se diz de cada etiqueta: o nome, onde está e as cores.
fn told(source: &str) -> Vec<String> {
    told_in(source, 800, 600)
}

fn told_in(source: &str, width: i32, height: i32) -> Vec<String> {
    let mut document = Document::parse(source);
    document.complete(0);
    let mut world = World::new(document);
    (world.width, world.height, world.size) = (width, height, 16);
    world.settle();
    fetch_letters(&mut world);
    let body = world.document.find("body").unwrap();
    let nodes = world.document.inside(body);
    let mut lines = Vec::new();
    for node in nodes {
        let element = &world.document.nodes[node];
        // De um desenho conta-se a caixa, e não as formas.
        let mut around = std::iter::successors(element.parent, |outer| world.document.nodes[*outer].parent);
        let is_inside = around.any(|outer| world.document.nodes[outer].name == "svg");
        if element.name.is_empty() || element.name.starts_with('#') || is_inside || matches!(&element.name[..], "br" | "script" | "style") {
            continue;
        }
        let mut line = element.name.clone();
        line += &element.attribute("id").map_or(String::new(), |id| format!("#{id}"));
        line += &element.attribute("class").map_or(String::new(), |class| format!(".{}", class.replace(' ', ".")));
        let look = world.layout.looks[node].clone();
        let place = world.place(node);
        let (Some(look), Some((x, y, w, h))) = (look, place) else {
            lines.push(line + " -");
            continue;
        };
        let color = look.show("color").unwrap();
        lines.push(match &look.show("display").unwrap()[..] {
            "inline" => format!("{line} {x} {w} {color}"),
            _ => format!("{line} {x} {y} {w} {h} {color} {}", look.show("background-color").unwrap()),
        });
    }
    lines
}

/// Um ponto para cima ou para baixo não conta: nós só temos pontos inteiros.
fn is_same(ours: &str, theirs: &str, most: i32) -> bool {
    let (ours, theirs): (Vec<&str>, Vec<&str>) = (ours.split([' ', '(', ',']).collect(), theirs.split([' ', '(', ',']).collect());
    let close = |(a, b): (&&str, &&str)| a == b || a.parse::<i32>().ok().zip(b.parse::<i32>().ok()).is_some_and(|(a, b)| (a - b).abs() <= most);
    ours.len() == theirs.len() && ours.iter().zip(&theirs).all(close)
}

#[test]
fn boxes_are_where_chromium_puts_them() {
    let pages = [
        ("barras", include_str!("paginas/estilos/barras.html"), include_str!("paginas/estilos/barras.txt")),
        ("datas", include_str!("paginas/estilos/datas.html"), include_str!("paginas/estilos/datas.txt")),
        ("campos", include_str!("paginas/estilos/campos.html"), include_str!("paginas/estilos/campos.txt")),
        ("caixas", include_str!("paginas/estilos/caixas.html"), include_str!("paginas/estilos/caixas.txt")),
        ("cascata", include_str!("paginas/estilos/cascata.html"), include_str!("paginas/estilos/cascata.txt")),
        ("filas", include_str!("paginas/estilos/filas.html"), include_str!("paginas/estilos/filas.txt")),
        ("grelhas", include_str!("paginas/estilos/grelhas.html"), include_str!("paginas/estilos/grelhas.txt")),
        ("icones", include_str!("paginas/estilos/icones.html"), include_str!("paginas/estilos/icones.txt")),
        ("letras", include_str!("paginas/estilos/letras.html"), include_str!("paginas/estilos/letras.txt")),
        ("margens", include_str!("paginas/estilos/margens.html"), include_str!("paginas/estilos/margens.txt")),
        ("soltas", include_str!("paginas/estilos/soltas.html"), include_str!("paginas/estilos/soltas.txt")),
        ("tabelas", include_str!("paginas/estilos/tabelas.html"), include_str!("paginas/estilos/tabelas.txt")),
        ("tortas", include_str!("paginas/estilos/tortas.html"), include_str!("paginas/estilos/tortas.txt")),
        ("conversa", include_str!("paginas/estilos/conversa.html"), include_str!("paginas/estilos/conversa.txt")),
        ("entrada", include_str!("paginas/estilos/entrada.html"), include_str!("paginas/estilos/entrada.txt")),
        ("componentes", include_str!("paginas/estilos/componentes.html"), include_str!("paginas/estilos/componentes.txt")),
    ];
    let mut wrong = Vec::new();
    for (name, source, theirs) in pages {
        // As bordas juntas das tabelas não se partem ao meio, e o que sobra reparte-se de outra maneira.
        // E as linhas com partes de um ponto vão empurrando as de baixo.
        let most = match name { _ if std::env::var("JUSTO").is_ok() => 0, "tabelas" => 3, "letras" | "conversa" => 2, _ => 1 };
        let ours = told(source);
        let theirs: Vec<&str> = theirs.lines().collect();
        assert_eq!(ours.len(), theirs.len(), "{name}");
        let all = ours.iter().zip(theirs).enumerate().filter(|(_, (ours, theirs))| !is_same(ours, theirs, most));
        wrong.extend(all.map(|(at, (ours, theirs))| format!("{name}, linha {}:\n  aqui:  {ours}\n  devia: {theirs}", at + 1)));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Quanto cada caixa com nome anda na janela depois de a página descer.
fn tops(world: &mut World, scroll: i32, names: &[&str]) -> Vec<i32> {
    world.settle();
    world.layout.hold(scroll);
    let named = |world: &World, name: &str| world.document.nodes.iter().position(|node| node.attribute("id") == Some(name)).unwrap();
    names.iter().map(|name| named(world, name)).collect::<Vec<_>>().into_iter().map(|node| world.place(node).unwrap().1 - scroll).collect()
}

#[test]
fn what_is_held_stays_in_the_window() {
    let source = "<style>body { margin: 0 } div { height: 100px } #sticky { position: sticky; top: 10px; height: 20px }
        #fixed { position: fixed; bottom: 0; height: 30px } #low { position: sticky; bottom: 5px; height: 20px }
        #cut { overflow: hidden } #inside { position: sticky; top: 0; height: 10px }</style>
        <div>a</div><div style='height: 300px'><div id=sticky>b</div></div><div id=fixed>c</div>
        <div id=cut><div id=inside>d</div></div><div style='height: 2000px'></div><div style='height: 500px'></div><div id=low>e</div>";
    let mut world = World::new(Document::parse(source));
    (world.width, world.height, world.size) = (800, 600, 16);
    let names = ["sticky", "fixed", "inside", "low"];
    // A última está sempre à vista: a página é a caixa onde ela pode andar.
    assert_eq!(tops(&mut world, 0, &names), [100, 570, 400, 575]);
    assert_eq!(tops(&mut world, 200, &names), [10, 570, 200, 575]);
    // Chega ao fim da caixa onde está e vai-se embora com ela.
    assert_eq!(tops(&mut world, 390, &names), [-10, 570, 10, 575]);
    // Voltar ao cimo desfaz tudo.
    assert_eq!(tops(&mut world, 0, &names), [100, 570, 400, 575]);
    // As que estão presas à janela não fazem a página maior.
    assert_eq!(world.layout.height, 3020);
}

/// Arruma uma página pequena com o rato por cima da etiqueta que tem este nome.
fn hovered(source: &str, name: &str) -> World {
    let mut world = World::new(Document::parse(source));
    (world.width, world.height, world.size) = (800, 600, 16);
    world.settle();
    world.hover = named(&world, name);
    world.arrange();
    world
}

fn named(world: &World, name: &str) -> Option<usize> {
    world.document.nodes.iter().position(|node| node.attribute("id") == Some(name))
}

#[test]
fn the_pointer_changes_what_is_under_it() {
    let source = "<style>li ul { display: none } li:hover > ul { display: block } #botao:hover { color: rgb(1, 2, 3) }
        form:focus-within { color: rgb(9, 9, 9) } a { cursor: help }</style>
        <ul><li id=um>Menu<ul><li id=dois>Dentro</li></ul></li></ul><button id=botao>Vai</button><p id=nada>Nada</p><a id=link href=x>x</a>";
    let is_open = |name: &str| {
        let world = hovered(source, name);
        let inside = named(&world, "dois").unwrap();
        world.layout.places.contains_key(&inside)
    };
    assert_eq!(["nada", "botao", "um", "dois"].map(is_open), [false, false, true, true]);
    let color = |name: &str| {
        let world = hovered(source, name);
        world.layout.looks[named(&world, "botao").unwrap()].as_ref().unwrap().show("color").unwrap()
    };
    assert_eq!(color("botao"), "rgb(1, 2, 3)");
    assert_ne!(color("nada"), "rgb(1, 2, 3)");
    // Só vale a pena arrumar tudo outra vez se houver uma regra que olhe para ali.
    let world = hovered(source, "nada");
    let minds = |name: &str| world.styles.minds(&world.document, &[named(&world, name).unwrap()]);
    assert_eq!(["um", "dois", "botao"].map(minds), [true; 3]);
    assert!(!minds("nada"));
}
