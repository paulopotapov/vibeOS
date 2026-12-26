//! Guardar uma página em PDF: por onde se parte, e se o que se escreve se lê com o nosso leitor.

use crate::css::veil::Blend;
use crate::css::{Styles, View};
use crate::folds::{folds, links, reach, titles, Slice};
use crate::html::Document;
use crate::page::{self, Area, Kind, Layout, Sizes};
use crate::pdf::book::{Aim, Book};
use crate::pdf::press::{self as reader, Desk};
use crate::pdf::text::Text;
use crate::press::{Chapter, Cut, Paper, Press, Target};
use crate::rounds::Round;
use crate::selector::Now;
use crate::shapes::Matrix;

const TALL: i32 = 1000;

fn laid(source: &str) -> (Document, Layout) {
    let document = Document::parse(source);
    let layout = page::arrange(&document, &Sizes::new(), &mut Styles::default(), Now::default(), View { width: 700, height: TALL, size: 16, is_paper: true });
    (document, layout)
}

fn cut(source: &str) -> (Layout, Vec<Slice>) {
    let (document, layout) = laid(source);
    let slices = folds(&document, &layout, TALL);
    assert_eq!(slices[0].top, 0);
    for pair in slices.windows(2) {
        assert_eq!(pair[0].bottom, pair[1].top);
    }
    for slice in &slices {
        assert!(slice.top < slice.bottom && slice.bottom - slice.top + slice.lead() <= TALL, "{slice:?}");
    }
    (layout, slices)
}

/// Em que folha está cada texto. Nenhum pode ficar em duas.
fn sheets(layout: &Layout, slices: &[Slice]) -> Vec<(String, usize)> {
    let texts = layout.items.iter().filter_map(|item| if let Kind::Text { text, .. } = &item.kind { Some((text.clone(), item.y, item.y + item.h)) } else { None });
    texts.map(|(text, top, bottom)| {
        let sheet = slices.iter().position(|slice| slice.top <= top && bottom <= slice.bottom).unwrap_or_else(|| panic!("{text} ficou a meio"));
        (text, sheet)
    }).collect()
}

fn sheet_of(all: &[(String, usize)], wanted: &str) -> usize {
    all.iter().find(|(text, _)| text == wanted).unwrap().1
}

#[test]
fn no_line_is_cut_in_half() {
    for size in [11, 16, 23, 40] {
        let text = "palavras e mais palavras ".repeat(30);
        let (layout, slices) = cut(&format!("<div style='font-size: {size}px'>{}</div>", format!("<p>{text}</p>").repeat(20)));
        assert!(slices.len() > 2);
        sheets(&layout, &slices);
        // Não se gasta papel à toa.
        assert!(slices.windows(2).all(|pair| pair[0].bottom - pair[0].top > TALL * 9 / 10));
    }
}

#[test]
fn boxes_and_titles_stay_together() {
    let source = |tall: i32| format!("<style>* {{ margin: 0 }} .caixa {{ border: 1px solid; height: 200px }}</style><div style='height: {tall}px; background: red'></div>
        <h2>Título</h2><p>texto<div class=caixa>dentro<br>fim</div>");
    // Cabe tudo menos o fim da caixa: ela passa inteira.
    let (layout, slices) = cut(&source(800));
    let all = sheets(&layout, &slices);
    assert_eq!((sheet_of(&all, "texto"), sheet_of(&all, "dentro"), sheet_of(&all, "fim")), (0, 1, 1));
    // Só cabia o título: vai com o texto.
    let (layout, slices) = cut(&source(965));
    let all = sheets(&layout, &slices);
    assert_eq!((sheet_of(&all, "Título"), sheet_of(&all, "texto")), (1, 1));
}

#[test]
fn the_page_says_where_a_sheet_starts() {
    let (layout, slices) = cut("<style>.nova { break-before: page } .fim { page-break-after: always } .junta { break-inside: avoid; height: 700px }</style>
        <p>um<p class=nova>dois<p class=fim>três<p>quatro<div style='height: 500px'></div><div class=junta>cinco</div>");
    let all = sheets(&layout, &slices);
    assert_eq!(["um", "dois", "três", "quatro", "cinco"].map(|text| sheet_of(&all, text)), [0, 1, 1, 2, 3]);
}

#[test]
fn the_head_of_a_table_comes_back_on_every_sheet() {
    let rows: String = (0..100).map(|row| format!("<tr><td>linha {row}")).collect();
    let (_, slices) = cut(&format!("<p>antes<table style='border-collapse: collapse'><thead><tr><th>Nome</thead><tbody>{rows}</table><p>depois"));
    assert!(slices.len() > 2 && slices[0].head.is_none());
    let head = slices[1].head.unwrap();
    assert!(head.0 > 0 && head.1 > head.0 && slices[1..].iter().all(|slice| slice.head == Some(head)));
    // Sem cabeçalho, mostra-se a linha de cima.
    let (_, slices) = cut(&format!("<table style='border-collapse: collapse'>{rows}</table>"));
    assert!(slices[0].rise == 0 && slices[1].rise > 0 && slices[1].head.is_none());
}

#[test]
fn links_titles_and_print_styles() {
    let (document, layout) = laid("<style>@media print { .ecra { display: none } } @media screen { .papel { display: none } }
        @keyframes chega { from { opacity: 0 } } h1 { animation: chega 5s backwards }</style>
        <h1>Um <b>dois</b></h1><p class=ecra>ecrã<p class=papel>papel <a href='#x'>um sítio</a><h3>Três</h3><div style='width: 900px'>x</div><p style='text-align: right; width: 900px'>y");
    let texts: Vec<&str> = layout.items.iter().filter_map(|item| if let Kind::Text { text, .. } = &item.kind { Some(&text[..]) } else { None }).collect();
    assert!(texts.contains(&"papel") && !texts.contains(&"ecrã"));
    let links = links(&document, &layout);
    assert_eq!((links.len(), &links[0].1[..]), (1, "#x"));
    let titles = titles(&document, &layout);
    assert_eq!(titles.iter().map(|(depth, name, _)| (*depth, &name[..])).collect::<Vec<_>>(), [(0, "Um dois"), (2, "Três")]);
    // As letras que não cabem na folha contam para ela encolher.
    assert!((890..=910).contains(&reach(&layout)), "{}", reach(&layout));
    // No papel, as animações já acabaram.
    let title = document.find("h1").unwrap();
    assert_eq!(layout.looks[title].as_ref().unwrap().opacity, 1.0);
}

fn printed(draw: impl Fn(&mut Press)) -> Vec<u8> {
    let mut press = Press::new(Paper { width: 200.0, height: 300.0, margin: (10.0, 10.0), scale: 0.5 });
    draw(&mut press);
    press.finish("Título, ação (com) \\ €", &[
        Chapter { depth: 0, name: "Um".into(), sheet: 0, y: 0.0 },
        Chapter { depth: 2, name: "Dentro".into(), sheet: 0, y: 40.0 },
        Chapter { depth: 0, name: "Dois".into(), sheet: 1, y: 20.0 },
    ])
}

/// Abre-o e pinta uma folha, com dois pontos por cada um do papel: um por cada um da página.
fn seen(file: &[u8], sheet: usize) -> impl Fn(i32, i32) -> [u32; 3] {
    let book = Book::open(file.to_vec(), b"").unwrap_or_else(|_| panic!("não abriu"));
    let paper = reader::print(&book, &mut Desk::new(), &book.pages[sheet], (400, 600), (0, 0, 400, 600), &mut |_| true).unwrap();
    move |x, y| {
        let dot = paper.row(y + 20, x + 20, 1 + x + 20)[0];
        [dot >> 16 & 255, dot >> 8 & 255, dot & 255]
    }
}

fn boxed(x: i32, y: i32, w: i32, h: i32, radius: f32) -> Round {
    Round::new(Area { x, y, w, h }, [[radius; 2]; 4])
}

#[test]
fn what_is_written_can_be_read_back() {
    let file = printed(|press| {
        press.start(0x102030, (360, 560), 0);
        press.fill(&boxed(10, 10, 100, 50, 0.0), 0xffff_0000);
        press.fill(&boxed(200, 10, 100, 100, 50.0), 0xff00_ff00);
        press.fill(&boxed(10, 100, 100, 50, 0.0), 0x80ff_ffff);
        press.strokes((10, 200), 16, 0xff_ffff, false, "Olá, mundo");
        // Em tiras, como chegam as imagens: a de cima não se vê, e a do meio só metade.
        for y in 0..60 {
            let row: Vec<u32> = (0..80).map(|x| if y < 20 { 0 } else if x < 40 { 0xff00_00ff } else { 0x8000_00ff }).collect();
            press.pixels(Area { x: 200, y: 200 + y, w: 80, h: 1 }, &row);
        }
        // Cortado e rodado.
        press.open(&[Cut::Round(boxed(10, 300, 50, 50, 0.0))], Matrix::SAME, 0.5, Blend::Normal);
        press.fill(&boxed(0, 290, 100, 100, 0.0), 0xffff_ffff);
        press.close();
        press.end(vec![(Area { x: 10, y: 10, w: 100, h: 50 }, Target::Web("https://example.com/a(b)".into())), (Area { x: 0, y: 0, w: 5, h: 5 }, Target::Sheet(1, 100.0))]);
        press.start(0xff_ffff, (360, 560), 0);
        press.end(Vec::new());
    });
    let at = seen(&file, 0);
    let near = |(x, y): (i32, i32), color: [u32; 3]| assert!(at(x, y).iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 3), "{x},{y}: {:?} e devia ser {color:?}", at(x, y));
    near((5, 5), [16, 32, 48]);
    near((60, 30), [255, 0, 0]);
    near((250, 60), [0, 255, 0]);
    near((203, 13), [16, 32, 48]);
    near((60, 125), [136, 144, 152]);
    near((220, 210), [16, 32, 48]);
    near((220, 240), [0, 0, 255]);
    near((270, 240), [8, 16, 152]);
    near((30, 320), [136, 144, 152]);
    near((80, 320), [16, 32, 48]);

    let book = Book::open(file, b"").unwrap_or_else(|_| panic!("não abriu"));
    assert_eq!((book.pages.len(), book.title().as_deref()), (2, Some("Título, ação (com) \\ €")));
    assert_eq!(Text::new(&reader::read(&book, &mut Desk::new(), &book.pages[0])).between(0, 99), "Olá, mundo");
    let chapters: Vec<_> = book.chapters().into_iter().map(|chapter| (chapter.level, chapter.title, chapter.goal.unwrap().page)).collect();
    assert_eq!(chapters, [(0, "Um".into(), 0), (1, "Dentro".into(), 0), (0, "Dois".into(), 1)]);
    let links = book.links(&book.pages[0]);
    assert_eq!(links[0].aim, Aim::Address("https://example.com/a(b)".into()));
    assert!(matches!(&links[1].aim, Aim::Inside(goal) if goal.page == 1));
}

#[test]
fn a_picture_is_kept_only_once() {
    let mut random = 1u32;
    let dots: Vec<u32> = (0..100 * 100).map(|_| { random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); 0xff00_0000 | random >> 8 }).collect();
    let many = |count: i32| printed(|press| {
        press.start(0xff_ffff, (360, 560), 0);
        (0..count).for_each(|at| press.pixels(Area { x: at * 110, y: 0, w: 100, h: 100 }, &dots));
        press.end(Vec::new());
    }).len();
    assert!(many(3) < many(1) + 300);
}
