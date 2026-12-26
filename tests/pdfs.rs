//! O leitor de PDF contra ficheiros feitos por outros programas. As imagens ao lado de cada um
//! foram feitas pelo Poppler: não se espera que saia tudo igual, só muito parecido.

use crate::pdf::book::{Aim, Book, Failure, Goal};
use crate::pdf::press::{self, Desk};
use crate::pdf::text::Text;
use crate::picture;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/pdfs/{name}")).unwrap()
}

fn open(name: &str, password: &str) -> Result<Book, Failure> {
    Book::open(data(name), password.as_bytes())
}

fn good(name: &str) -> Book {
    open(name, "").unwrap_or_else(|_| panic!("{name} não abriu"))
}

fn text(book: &Book, page: usize) -> Text {
    Text::new(&press::read(book, &mut Desk::new(), &book.pages[page]))
}

/// A média de cada quadrado de cinco por cinco: um desvio de meio ponto não conta.
fn blurred(dots: &[u32], width: usize) -> Vec<[i32; 3]> {
    let height = dots.len() / width;
    let at = |x: usize, y: usize| {
        let mut sums = [0; 3];
        for near_y in y.saturating_sub(2)..=(y + 2).min(height - 1) {
            for near_x in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                let dot = dots[near_y * width + near_x];
                (0..3).for_each(|part| sums[part] += (dot >> (16 - 8 * part) & 255) as i32);
            }
        }
        let count = (((y + 2).min(height - 1) + 1 - y.saturating_sub(2)) * ((x + 2).min(width - 1) + 1 - x.saturating_sub(2))) as i32;
        sums.map(|sum| sum / count)
    };
    (0..height).flat_map(|y| (0..width).map(move |x| at(x, y))).collect()
}

#[test]
fn pages_look_the_same_as_in_other_readers() {
    // Em permilagem: quantos pontos podem ficar com uma cor muito diferente.
    let all = [("sombras", 2), ("misturas", 2), ("mascaras", 45), ("imagens", 5), ("rodada", 8), ("comprimido", 1), ("letras", 12), ("grafico", 2), ("grafico3", 2), ("antigas", 1), ("tres", 2)];
    for (name, limit) in all {
        let book = good(&format!("{name}.pdf"));
        let wanted = picture::decode(&data(&format!("{name}.png")), 1 << 24).unwrap();
        let (width, height) = (wanted.width as i32, wanted.height as i32);
        let paper = press::print(&book, &mut Desk::new(), &book.pages[0], (width, height), (0, 0, width, height), &mut |_| true).unwrap();
        let (ours, theirs) = (blurred(&paper.dots, wanted.width), blurred(&wanted.pixels, wanted.width));
        let far = ours.iter().zip(&theirs).filter(|(a, b)| (0..3).any(|part| (a[part] - b[part]).abs() > 64)).count();
        assert!(far * 1000 <= limit * ours.len(), "{name}: {far} pontos diferentes em {}", ours.len());
    }
}

#[test]
fn a_part_of_a_page_is_the_same_as_the_whole() {
    let book = good("mascaras.pdf");
    let mut desk = Desk::new();
    let mut part = |area| press::print(&book, &mut desk, &book.pages[0], (400, 500), area, &mut |_| true).unwrap();
    let whole = part((0, 0, 400, 500));
    let some = part((37, 201, 260, 333));
    // Os azulejos dos padrões podem sair um pouco diferentes.
    let far = (201..333).flat_map(|y| some.row(y, 37, 260).iter().zip(whole.row(y, 37, 260))).filter(|(a, b)| (0..24).step_by(8).any(|by| (**a >> by & 255).abs_diff(**b >> by & 255) > 8)).count();
    assert!(far < 600, "{far}");
}

#[test]
fn a_page_can_be_stopped_halfway() {
    let book = good("misturas.pdf");
    let mut left = 3;
    let answer = press::print(&book, &mut Desk::new(), &book.pages[0], (400, 500), (0, 0, 400, 500), &mut |_| {
        left -= 1;
        left > 0
    });
    assert!(answer.is_none() && left == 0);
}

#[test]
fn locked_files_need_the_password() {
    for name in ["fechado-rc4.pdf", "fechado-aes.pdf", "fechado-aes256.pdf"] {
        assert!(matches!(open(name, ""), Err(Failure::Password)), "{name}");
        assert!(matches!(open(name, "lua"), Err(Failure::Password)), "{name}");
        for password in ["sol", "dono"] {
            let book = open(name, password).unwrap_or_else(|_| panic!("{name} com {password}"));
            assert!(text(&book, 0).between(0, 99).starts_with("Primeira"), "{name}");
            assert_eq!(book.title().as_deref(), Some("Três páginas"), "{name}");
        }
    }
    assert!(text(&good("aberto-aes256.pdf"), 2).between(0, 99).starts_with("Terceira"));
}

#[test]
fn text_comes_out_in_lines_and_words() {
    for name in ["tres.pdf", "juntas.pdf"] {
        let text = text(&good(name), 0);
        assert_eq!(text.between(0, 999), "Primeira página\ncom ação e coração\ne outra linha", "{name}");
        assert_eq!(text.plain(), "primeira pagina com acao e coracao e outra linha");
        let at = text.plain().find("acao").unwrap();
        assert_eq!(text.word(at + 1), (at, at + 4));
        // Um retângulo por linha, por ordem de cima para baixo.
        let areas = text.areas(0, usize::MAX);
        assert_eq!(areas.len(), 3);
        assert!(areas.windows(2).all(|pair| pair[0][1] < pair[1][1]));
        // O meio da letra leva a ela.
        let area = text.letters[at].area;
        assert_eq!(text.nearest(area[0] + 0.1, (area[1] + area[3]) / 2.0), Some((at, 0.0)));
    }
}

#[test]
fn chapters_and_links_lead_somewhere() {
    let book = good("juntas.pdf");
    let chapters: Vec<(String, Option<usize>)> = book.chapters().into_iter().map(|chapter| (chapter.title, chapter.goal.map(|goal| goal.page))).collect();
    assert_eq!(chapters, [("Princípio".into(), Some(0)), ("Meio".into(), Some(1)), ("Fim".into(), Some(2))]);
    let links = book.links(&book.pages[0]);
    assert_eq!(links[0].aim, Aim::Address("https://example.com/a?b=c".into()));
    assert_eq!(links[1].aim, Aim::Inside(Goal { page: 2, top: Some(150.0) }));
}

#[test]
fn a_file_cut_short_still_opens() {
    let whole = data("tres.pdf");
    // Sem a lista do fim, procuram-se as páginas pelo ficheiro fora.
    let end = whole.windows(4).rposition(|four| four == b"xref").unwrap();
    let book = Book::open(whole[..end - 20].to_vec(), b"").unwrap_or_else(|_| panic!("não abriu"));
    assert_eq!(book.pages.len(), 3);
    assert!(text(&book, 1).between(0, 99).starts_with("Segunda"));
    assert!(matches!(Book::open(b"isto nao e nada".to_vec(), b""), Err(Failure::Broken)));
    assert!(matches!(Book::open(Vec::new(), b""), Err(Failure::Broken)));
}

/// Estraga ficheiros ao acaso, mas sempre da mesma maneira: podem não abrir, mas não podem fazer
/// o leitor rebentar nem ficar preso.
#[test]
fn broken_files_do_no_harm() {
    let rounds: u64 = std::env::var("VOLTAS").ok().and_then(|text| text.parse().ok()).unwrap_or(12);
    let folder = std::env::var("PASTA").unwrap_or("tests/pdfs".into());
    let mut names: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| name.ends_with(".pdf")).collect();
    names.sort();
    let mut seed = std::env::var("SEMENTE").ok().and_then(|text| text.parse().ok()).unwrap_or(0x9e37_79b9_7f4a_7c15u64);
    let mut random = |limit: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % limit.max(1) as u64) as usize
    };
    for _ in 0..rounds {
        for name in &names {
            let mut data = std::fs::read(format!("{folder}/{name}")).unwrap();
            for _ in 0..1 + random(12) {
                let at = random(data.len());
                match random(4) {
                    0 => data[at] = random(256) as u8,
                    1 => data[at] = b"0123456789<>[]()/ "[random(18)],
                    2 => data.truncate(at.max(10)),
                    _ => {
                        let from = random(data.len());
                        let long = random(40).min(data.len() - from.max(at));
                        data.copy_within(from..from + long, at);
                    }
                }
            }
            if let Ok(path) = std::env::var("ESTRAGADO") {
                std::fs::write(path, &data).unwrap();
            }
            let start = std::time::Instant::now();
            let Ok(book) = Book::open(data, b"sol") else { continue };
            let mut desk = Desk::new();
            book.chapters();
            for page in book.pages.iter().take(2) {
                let (width, height) = press::size(page);
                let size = ((width / 3.0).clamp(1.0, 400.0) as i32, (height / 3.0).clamp(1.0, 400.0) as i32);
                let _ = press::print(&book, &mut desk, page, size, (0, 0, size.0, size.1), &mut |_| true);
                Text::new(&press::read(&book, &mut desk, page));
                book.links(page);
            }
            assert!(start.elapsed().as_secs() < 10, "{name} demorou demais");
        }
    }
}
