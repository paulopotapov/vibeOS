//! O navegador sem a janela: ler HTML, arrumar a página e mandar formulários.

use crate::css::{Styles, View};
use crate::html::{decode, Document};
use crate::page::{self, encode_form, Item, Kind, Layout, Sizes, Values};
use crate::selector::Now;

/// Arruma uma página com os estilos que ela traz escritos.
pub fn arrange(document: &Document, sizes: &Sizes, width: i32, size: i32) -> Layout {
    thread_local!(static STYLES: std::cell::RefCell<Styles> = std::cell::RefCell::default());
    STYLES.with_borrow_mut(|styles| page::arrange(document, sizes, styles, Now::default(), View { width, height: 600, size, is_paper: false }))
}

fn items(source: &str, width: i32) -> Vec<Item> {
    arrange(&Document::parse(source), &Sizes::new(), width, 16).items
}

/// O texto tal como se lê na página, de cima para baixo e da esquerda para a direita.
fn shown(source: &str, width: i32) -> String {
    let mut lines: std::collections::BTreeMap<i32, Vec<(i32, String)>> = Default::default();
    for item in items(source, width) {
        if let Kind::Text { text, .. } = item.kind {
            lines.entry(item.y + item.h * 3 / 4).or_default().push((item.x, text));
        }
    }
    let line = |mut parts: Vec<(i32, String)>| {
        parts.sort();
        parts.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("|")
    };
    lines.into_values().map(line).collect::<Vec<_>>().join("\n")
}

#[test]
fn entities() {
    assert_eq!(decode("a &amp; b &lt;c&gt; &eacute;&#233;&#xe9; &nada; &copy=1 &amp"), "a & b <c> ééé &nada; &copy=1 &");
    assert_eq!(decode("&#150;&#0;&#x110000;&hellip;"), "–\u{fffd}\u{fffd}…");
}

#[test]
fn text_becomes_lines() {
    assert_eq!(shown("<p>Olá\n   <b>mundo</b>!</p><p>outro", 800), "Olá|mundo|!\noutro");
    assert_eq!(shown("um dois três quatro", 20 * 2 + 9 * 8), "um dois\ntrês\nquatro");
    assert_eq!(shown("a<br>b<br/>c</br>d", 800), "a\nb\nc\nd");
    assert_eq!(shown("<pre>a\n  b  c\n</pre>", 800), "a\n  b  c");
    assert_eq!(shown("abcdefghijklmnop", 100), "abcdefg\nhijklmn\nop");
    assert_eq!(shown("<ul><li>um<li>dois<ol start=3><li>três</ol></ul>", 800), "um\ndois\n3.|três");
    assert_eq!(shown("1 < 2 <!-- <p>não --> <script>if (a</b) '<p>x'</script>e <style>p{}</style><title>t</title>fim", 800), "1 < 2 e fim");
    assert_eq!(shown("<div hidden>a</div><p style='display: none'>b</p>c", 800), "c");
    assert_eq!(shown("<p>a<div>b</div>c", 800), "a\nb\nc");
    assert_eq!(Document::parse("<title> Um\n &amp; dois </title>").title().unwrap(), "Um & dois");
}

#[test]
fn words_never_leave_the_page() {
    let text = "Uma frase com algumas palavras e umapalavramuitocompridaquenãocabeemladonenhumdestapáginaestreita. ".repeat(20);
    for source in [text.clone(), format!("<ul><li>{text}<blockquote>{text}</ul>"), format!("<table><tr><td>{text}<td>curto<td>{text}</table>")] {
        for width in [100, 200, 333, 900, 2000] {
            let source = source.replace("umapalavramuitocomprida", if source.contains("<table") { "" } else { "umapalavramuitocomprida" });
            for item in items(&source, width) {
                assert!(item.x >= 0 && item.x + item.w <= width, "{width}: {item:?}");
            }
        }
    }
}

#[test]
fn tables_have_columns() {
    let source = "<table><thead><tr><th>Nome<th>Idade</thead><tr><td>Ana Maria<td>7<tr><td>Rui<td>41</table>depois";
    assert_eq!(shown(source, 800), "Nome|Idade\nAna Maria|7\nRui|41\ndepois");
    let ages: Vec<i32> = items(source, 800).iter().filter(|item| matches!(&item.kind, Kind::Text { text, .. } if ["Idade", "7", "41"].contains(&&text[..]))).map(|item| item.x).collect();
    assert!(ages.len() == 3 && ages.iter().all(|x| *x == ages[0]));
}

#[test]
fn links_and_places() {
    let document = Document::parse("<h2 id=topo>T</h2><a href='/x?a=1&amp;b=2'>vai <b>ali</b></a> <a name=fim>f</a>");
    let layout = arrange(&document, &Sizes::new(), 800, 16);
    let links: Vec<_> = layout.items.iter().filter_map(|item| document.nodes[item.node?].attribute("href")).collect();
    assert_eq!(links, ["/x?a=1&b=2", "/x?a=1&b=2"]);
    assert_eq!(layout.items.iter().filter(|item| item.kind == Kind::Anchor).count(), 2);
}

#[test]
fn pictures_take_their_place() {
    let document = Document::parse("<a href=x><img src=a alt=A></a><img src=b width=50><img src=c width=30 height=20><img src=d width=1 height=1><img src=e alt=E>");
    let images: Vec<usize> = (0..document.nodes.len()).filter(|node| document.nodes[*node].name == "img").collect();
    let show = |sizes: &Sizes| -> Vec<(i32, i32)> {
        let items = arrange(&document, sizes, 240, 16).items;
        items.into_iter().filter(|item| matches!(item.kind, Kind::Picture(_))).map(|item| (item.w, item.h)).collect()
    };
    assert_eq!(show(&Sizes::new()), [(30, 20)]);
    let sizes = Sizes::from([(images[0], (400, 100)), (images[1], (100, 60)), (images[4], (0, 0))]);
    assert_eq!(show(&sizes), [(200, 50), (50, 30), (30, 20)]);
}

#[test]
fn forms_are_sent_as_the_page_wants() {
    let source = "<form action=/p><input name=q value='olá mundo'><input type=hidden name=h value='a&amp;b'><input type=checkbox name=c checked>
        <input type=checkbox name=d><input type=radio name=r value=1><input type=radio name=r value=2 checked>
        <select name=s><option value=x>X<option selected>Y e Z</select><textarea name=t>um
dois</textarea><input name=off disabled><input type=submit name=ok value=Vai><button name=outro value=2>Não</button></form><input name=fora>";
    let document = Document::parse(source);
    let values = Values::new();
    let form = document.find("form").unwrap();
    let common = "q=ol%C3%A1+mundo&h=a%26b&c=on&r=2&s=Y+e+Z&t=um%0Adois";
    assert_eq!(encode_form(&document, &values, form, None), common);
    let button = document.nodes.iter().position(|node| node.attribute("name") == Some("ok"));
    assert_eq!(encode_form(&document, &values, form, button), format!("{common}&ok=Vai"));
}

/// Nenhuma página, por mais estragada que venha, pode parar o navegador.
#[test]
fn any_garbage_is_a_page() {
    let parts = [
        "<", ">", "</", "<p>", "<table>", "<tr>", "<td colspan=9>", "</table>", "<ul>", "<li>", "</ul>", "<a href=x>", "</a>", "<b>", "</b>", "texto ",
        "<pre>", "</pre>", "&amp;", "&#x", "<input name=a>", "<select><option>x", "</select>", "<textarea>", "</textarea>", "<!--", "-->", "\"", "'",
        "=", "é", "\u{1F600}", "<blockquote>", "</blockquote>", "<h1 id=a>", "</h1>", "<form>", "</form>", "<title>", "<br>", "<hr>", "\n", "<center>",
        "<script>", "</script>", "<div style='text-align:center'>", "</div>", "<ol start=99999999999>", "<td>", "<img alt=x>", "</p>", "</br>", "<",
    ];
    let mut random = crate::Random(3);
    for round in 0..20_000 {
        let source: String = (0..random.below(60)).map(|_| parts[random.below(parts.len())]).collect();
        let document = Document::parse(&source);
        let width = [1, 40, 300, 1200][round % 4];
        let layout = arrange(&document, &Sizes::new(), width, 16);
        assert!(layout.items.iter().all(|item| item.h >= 0 && item.y >= 0 && item.y <= layout.height), "{source}");
        encode_form(&document, &Values::new(), 0, None);
        assert_eq!(document.inside(0).len(), document.nodes.len());
    }
    let deep = "<div><table><tr><td>".repeat(50_000);
    arrange(&Document::parse(&deep), &Sizes::new(), 800, 16);
}

#[test]
fn finds_words_in_a_page() {
    let layout = arrange(&Document::parse("<p>Vinho <b>Ver</b>de e vinho\n verde.<p>VINHO<p>verde ão"), &Sizes::new(), 800, 16);
    let found = |wanted: &str| {
        let marks = crate::page::find(&layout, wanted);
        let text = |mark: &crate::page::Mark| match &layout.items[mark.item].kind {
            Kind::Text { text, .. } => text.chars().skip(mark.from).take(mark.to - mark.from).collect::<String>(),
            _ => unreachable!(),
        };
        let mut all: Vec<String> = Vec::new();
        for mark in &marks {
            all.resize(mark.number + 1, String::new());
            all[mark.number] += text(mark).trim();
        }
        all
    };
    // Apanha palavras partidas por letras grossas, por linhas e por parágrafos.
    assert_eq!(found("verde"), ["Verde", "verde", "verde"]);
    assert_eq!(found(" VINHO  verde").len(), 3);
    assert_eq!(found("ÃO"), ["ão"]);
    assert_eq!(found("inh").len(), 3);
    assert!(found("branco").is_empty() && found("").is_empty() && found("  ").is_empty());
}

#[test]
fn takes_text_out_of_a_page() {
    use crate::page::{spot, text_between, word};
    let copied = |source: &str, width: i32| {
        let layout = arrange(&Document::parse(source), &Sizes::new(), width, 16);
        text_between(&layout, (0, 0), (usize::MAX, usize::MAX))
    };
    // As linhas que só mudam por não caberem não contam, nem as letras grossas a meio.
    let long = "um dois <b>tr</b>ês quatro cinco seis sete oito nove dez onze doze";
    assert_eq!(copied(long, 200), "um dois três quatro cinco seis sete oito nove dez onze doze");
    assert_eq!(copied(&"a".repeat(90), 300), "a".repeat(90));
    assert_eq!(copied("um<br>dois<p>três", 800), "um\ndois\n\ntrês");
    assert_eq!(copied("<table><tr><td>pão<td>2<tr><td>leite<td>3</table>", 800), "pão\t2\nleite\t3");
    assert_eq!(copied("<ul><li>a<li>b</ul>", 800), "a\nb");

    let layout = arrange(&Document::parse("<p>Uma frase <b>bem</b> grande<p>outra"), &Sizes::new(), 800, 16);
    let texts: Vec<usize> = (0..layout.items.len()).filter(|index| matches!(layout.items[*index].kind, Kind::Text { .. })).collect();
    let first = &layout.items[texts[0]];
    let at = spot(&layout, first.x + 5 * 8 + 1, first.y + 3).unwrap();
    assert_eq!(at, (texts[0], 5));
    let (from, to) = word(&layout, at);
    assert_eq!(text_between(&layout, from, to), "frase");
    assert_eq!(text_between(&layout, at, (texts[1], 2)), "rase be");
    assert_eq!(spot(&layout, 0, 0), Some((texts[0], 0)));
    assert_eq!(spot(&layout, 0, 5000), Some((*texts.last().unwrap(), 5)));
    assert_eq!(spot(&arrange(&Document::parse(""), &Sizes::new(), 800, 16), 5, 5), None);
}
