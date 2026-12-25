//! A página em texto limpo: o que se vê, com números no que se pode usar.

use crate::html::Document;
use crate::browser::arrange;
use crate::page::{Sizes, Values};
use crate::reader::{differences, name, read, Numbers};

const SHOP: &str = include_str!("paginas/loja.html");

fn text_of(source: &str) -> String {
    let document = Document::parse(source);
    let layout = arrange(&document, &Sizes::new(), 800, 16);
    let mut numbers = Numbers::default();
    numbers.update(&document, &layout, &[]);
    read(&document, &Values::new(), &layout, &numbers)
}

#[test]
fn a_page_is_plain_text() {
    assert_eq!(text_of(SHOP), include_str!("paginas/loja.txt").trim_end());
}

/// Uma coisa nova recebe um número novo, e as que já o tinham ficam com o mesmo.
#[test]
fn numbers_stay() {
    let first = Document::parse("<a href=x>um</a><button>dois</button>");
    let mut numbers = Numbers::default();
    let update = |numbers: &mut Numbers, document: &Document| numbers.update(document, &arrange(document, &Sizes::new(), 800, 16), &[]);
    update(&mut numbers, &first);
    let (one, two) = (numbers.node(1).unwrap(), numbers.node(2).unwrap());
    assert_eq!((numbers.call(&first, one), name(&first, one)), ("link 1".into(), "um".into()));
    assert_eq!((numbers.call(&first, two), name(&first, two)), ("botão 2".into(), "dois".into()));
    // Desaparece e volta a ser feita igual: é a mesma.
    numbers.forget(one);
    update(&mut numbers, &first);
    assert_eq!((numbers.node(1), numbers.node(2), numbers.node(3)), (Some(one), Some(two), None));
    // Com outro nome já é outra coisa, e o número antigo não serve para nada.
    let other = Document::parse("<a href=x>três</a><button>dois</button>");
    numbers.forget(one);
    update(&mut numbers, &other);
    assert_eq!((numbers.node(1), numbers.node(2), numbers.node(3)), (None, Some(two), Some(one)));
    assert!(numbers.was_given(1) && !numbers.was_given(4));
}

/// Botões com o mesmo nome distinguem-se pelo que têm ao lado; se nem isso, não se adivinha.
#[test]
fn numbers_are_not_guessed() {
    let list = |names: &[&str]| Document::parse(&names.iter().map(|name| format!("<p>{name} <button>Juntar</button></p>")).collect::<String>());
    let layout = |document: &Document| arrange(document, &Sizes::new(), 800, 16);
    let text = |numbers: &mut Numbers, document: &Document| {
        // A página foi toda feita outra vez: nenhum elemento é o mesmo.
        (0..document.nodes.len()).for_each(|node| numbers.forget(node));
        numbers.update(document, &layout(document), &[]);
        read(document, &Values::new(), &layout(document), numbers).replace("\n\n", ", ").replace(" Juntar", "")
    };
    let mut numbers = Numbers::default();
    assert_eq!(text(&mut numbers, &list(&["Pão", "Leite", "Sal"])), "Pão [botão 1], Leite [botão 2], Sal [botão 3]");
    assert_eq!(text(&mut numbers, &list(&["Sal", "Mel", "Pão"])), "Sal [botão 3], Mel [botão 4], Pão [botão 1]");
    assert_eq!(text(&mut numbers, &list(&["Leite", "Sal", "Sal"])), "Leite [botão 2], Sal [botão 5], Sal [botão 6]");
}

/// O que só ouve cliques também é um botão, mas não quem os ouve por tudo o que tem dentro.
#[test]
fn listeners_are_buttons() {
    let document = Document::parse("<div id=a><p id=b>Carrega aqui</p><p id=c><a href=x>Ou aqui</a></p></div><label id=d>Nome</label>");
    let layout = arrange(&document, &Sizes::new(), 800, 16);
    let of = |id: &str| document.inside(0).into_iter().find(|node| document.nodes[*node].attribute("id") == Some(id)).unwrap();
    let mut numbers = Numbers::default();
    numbers.update(&document, &layout, &[of("a"), of("b"), of("c"), of("d")]);
    assert_eq!(read(&document, &Values::new(), &layout, &numbers), "[botão 1] Carrega aqui\n\n[link 2] Ou aqui\n\nNome");
}

#[test]
fn only_what_changed() {
    assert_eq!(differences("a\nb\nb\n\nc", "a\nb\nd\n\nc\nc"), (vec!["b"], vec!["d", "c"]));
    assert_eq!(differences("igual", "igual"), (vec![], vec![]));
}
