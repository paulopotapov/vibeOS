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
        ("aviso", include_str!("paginas/estilos/aviso.html"), include_str!("paginas/estilos/aviso.txt")),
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

/// Uma folha como as que o Tailwind 4 faz, com `count` utilidades.
fn tailwind(count: usize) -> String {
    let mut css = String::from("@layer properties{@supports (color:red){*,:before,:after,::backdrop{--tw-a:initial;--tw-b:0}}}@layer theme{:root,:host{");
    for at in 0..400 {
        css += &format!("--color-c{at}:oklch(70% .1 {at});--spacing-{at}:{at}px;");
    }
    css += "--spacing:.25rem}}@layer base{*,:after,:before,::backdrop,::file-selector-button{box-sizing:border-box;border:0 solid;margin:0;padding:0}html,:host{line-height:1.5}a{color:inherit;text-decoration:inherit}button,input,select,optgroup,textarea{font:inherit;background-color:#0000}ol,ul,menu{list-style:none}:where(select:is([multiple],[size])) optgroup{font-weight:bolder}[hidden]:where(:not([hidden=until-found])){display:none!important}}@layer components;@layer utilities{";
    for at in 0..count {
        let one = match at % 8 {
            0 => format!(".p-{at}{{padding:calc(var(--spacing)*{})}}", at % 9),
            1 => format!(".text-{at}{{color:var(--color-c{})}}", at % 400),
            2 => format!(".hover\\:bg-{at}{{&:hover{{@media (hover:hover){{background-color:var(--color-c{})}}}}}}", at % 400),
            3 => format!(".md\\:w-{at}{{@media (width>=48rem){{width:{}px}}}}", at % 700),
            4 => format!(":where(.space-y-{at}>:not(:last-child)){{margin-bottom:{}px}}", at % 5),
            5 => format!(".group:hover .group-hover\\:o-{at}{{opacity:.5}}"),
            6 => format!(".data-\\[state\\=open\\]\\:m-{at}[data-state=open]{{margin:{}px}}", at % 4),
            _ => format!(".\\[\\&_p\\]\\:mt-{at} p{{margin-top:{}px}}", at % 6),
        };
        css += &one;
    }
    // O que não se arruma por classe: `prose`, atributos e a posição entre irmãos.
    for at in 0..150 {
        css += &format!(".prose :where(h{}):not(:where([class~=not-prose],[class~=not-prose] *)){{margin-top:1em}}[data-slot=s{at}]{{display:flex}}.sidebar ul li:nth-child({}n+1) a{{color:#333}}", at % 4 + 1, at % 7 + 2);
    }
    css += "li:nth-child(odd){background:#eee}li:nth-last-child(1){margin:0}input:checked~div span{color:red}.flex{display:flex}.col{flex-direction:column}}";
    css
}

/// Uma conversa: barra ao lado, muitas mensagens, e uma lista comprida de irmãos.
fn chat() -> String {
    let mut body = String::from("<div class='flex p-8'><aside class='sidebar p-16'><ul>");
    for at in 0..400 {
        body += &format!("<li class='group p-{}'><a href=x class='text-{}'>Conversa {at}</a></li>", at * 8 % 1600, at * 8 + 1);
    }
    body += "</ul></aside><main class='flex col space-y-4 p-24'>";
    for at in 0..150 {
        body += &format!("<article id=m{at} class='p-32 text-9 md:w-{} prose' data-state=open><div class='flex p-40' data-slot=s1><span class='text-17 p-48'>Eu</span></div><div class='p-56 [&_p]:mt-7'><p class='text-25'>Uma resposta com <strong class='text-33'>texto</strong> e <code class='p-64'>codigo</code>.</p><ul><li>um</li><li>dois</li></ul><p>Fim.</p></div></article>", at % 50 * 8 + 3);
    }
    body += "</main></div><ol>";
    for at in 0..2000 {
        body += &format!("<li>{at}</li>");
    }
    body + "</ol>"
}

/// `testa css_bench -- --ignored --nocapture`, com opt-level=2.
#[test]
#[ignore]
fn css_bench() {
    use std::time::Instant;
    let ms = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    let css = tailwind(5000);
    let start = Instant::now();
    let sheet = crate::css::Sheet::parse(&css, "");
    println!("folha {} KB: ler {:.0} ms", css.len() / 1024, ms(start));
    drop(sheet);
    let mut document = Document::parse(&format!("<style>{css}</style>{}", chat()));
    document.complete(0);
    let mut world = World::new(document);
    (world.width, world.height, world.size) = (1200, 800, 16);
    let start = Instant::now();
    world.settle();
    println!("{} nos: primeira vez {:.0} ms", world.document.nodes.len(), ms(start));
    let start = Instant::now();
    world.touch();
    world.settle();
    println!("sem mudar nada: {:.1} ms", ms(start));
    let start = Instant::now();
    let now = Default::default();
    let view = world.view();
    let looks = world.styles.looks(&world.document, now, view);
    println!("  so estilos: {:.1} ms", ms(start));
    let start = Instant::now();
    let root = crate::boxes::build(&world.document, &looks, &Default::default()).unwrap();
    println!("  so caixas: {:.1} ms", ms(start));
    let start = Instant::now();
    let _layout = crate::layout::arrange(&world.document, &root, &looks.trims, view, false);
    println!("  so arrumacao: {:.1} ms", ms(start));
    let node = world.document.inside(0).into_iter().find(|node| world.document.nodes[*node].attribute("id") == Some("m75")).unwrap();
    world.document.nodes[node].attributes.iter_mut().find(|(name, _)| name == "class").unwrap().1.push_str(" p-72");
    let start = Instant::now();
    world.touch();
    world.settle();
    println!("mudou uma classe: {:.1} ms", ms(start));
    let text = world.document.inside(node).into_iter().find(|node| world.document.nodes[*node].text.starts_with("Fim")).unwrap();
    world.document.nodes[text].text.push_str(" Mais.");
    let start = Instant::now();
    world.touch();
    world.settle();
    println!("mudou um texto: {:.1} ms", ms(start));
    // Flex dentro de flex, em coluna e em fila: os filhos não se podem arrumar vezes sem conta.
    for class in ["flex col", "flex"] {
        let deep = format!("{}<p>um texto qualquer</p>{}", format!("<div class='{class}'><i>i</i>").repeat(14), "</div>".repeat(14));
        let mut document = Document::parse(&format!("<style>.flex{{display:flex}}.col{{flex-direction:column}}</style>{deep}"));
        document.complete(0);
        let mut world = World::new(document);
        (world.width, world.height, world.size) = (1200, 800, 16);
        let start = Instant::now();
        world.settle();
        println!("{class} a 14 niveis: {:.1} ms", ms(start));
    }
}

/// Depois de mudar uma classe, o que se aproveita da vez anterior tem de dar o mesmo que
/// calcular tudo de novo.
#[test]
fn restyles_after_a_change() {
    let css = "<style>:root{--c:red;--a:1px}.on{--c:blue}.on p,.off~i{margin-left:var(--a)}p{color:var(--c)}li:nth-child(odd){color:green}\
        :where(.gap>:not(:last-child)){margin-bottom:3px}[data-open]{width:9px}.x .y{height:var(--b,4px)}</style>";
    let body = "<div id=d class='off gap'><p>um</p><p class=y>dois</p></div><i>i</i><ul><li>a</li><li>b</li><li>c</li></ul>";
    let world = |source: &str| {
        let mut document = Document::parse(&format!("{css}{source}"));
        document.complete(0);
        let mut world = World::new(document);
        (world.width, world.height, world.size) = (800, 600, 16);
        world.settle();
        world
    };
    let looks = |world: &World| world.layout.looks.iter().map(|look| format!("{look:?}")).collect::<Vec<_>>();
    let mut old = world(body);
    let node = old.document.inside(0).into_iter().find(|node| old.document.nodes[*node].attribute("id") == Some("d")).unwrap();
    old.document.nodes[node].attributes.iter_mut().find(|(name, _)| name == "class").unwrap().1 = String::from("on x");
    old.document.nodes[node].attributes.push((String::from("data-open"), String::new()));
    old.touch();
    old.settle();
    let mut new = world(body);
    new.document.nodes[node].attributes = old.document.nodes[node].attributes.clone();
    new.styles = Default::default();
    new.arrange();
    assert_eq!(looks(&old), looks(&new));
    // Só o texto, e depois um filho a mais, que muda `:nth-child` e `:empty`.
    let list = old.document.inside(0).into_iter().find(|node| old.document.nodes[*node].name == "ul").unwrap();
    let first = old.document.nodes[list].children[0];
    let text = old.document.nodes[first].children[0];
    old.document.nodes[text].text.push_str("mais");
    old.touch();
    old.settle();
    old.document.nodes[list].children.rotate_left(1);
    old.touch();
    old.settle();
    let after = looks(&old);
    old.styles = Default::default();
    old.arrange();
    assert_eq!(after, looks(&old));
}
