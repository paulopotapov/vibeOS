//! O leitor de PDF fora da VM: passa páginas a imagens e a texto, para se poderem comparar
//! com as de outros leitores.
//!
//! Página a contar do zero; o tamanho é em pontos por polegada, ou a largura, como em 924px.
//!
//!     pdf-host ficheiro.pdf página tamanho saída.ppm [palavra-passe]
//!     pdf-host ficheiro.pdf texto

extern crate alloc;

#[path = "../src/crypto/hash.rs"]
#[allow(dead_code)]
mod hash;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
#[path = "../programs/pdf/mod.rs"]
#[allow(dead_code)]
mod pdf;
#[path = "../src/picture/mod.rs"]
#[allow(dead_code)]
mod picture;
#[path = "../programs/navegador/shapes.rs"]
#[allow(dead_code)]
mod shapes;
#[path = "../src/search.rs"]
#[allow(dead_code)]
mod search;
#[path = "../programs/pdf/faces.rs"]
mod faces;
#[cfg(test)]
mod pdfs;

use pdf::book::{Book, Failure};
use pdf::press;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let data = std::fs::read(&arguments[0]).expect("não consegui ler o ficheiro");
    let password = arguments.get(4).map_or("", |password| password);
    let book = match Book::open(data, password.as_bytes()) {
        Ok(book) => book,
        Err(failure) => {
            println!("{}", match failure {
                Failure::Broken => "estragado",
                Failure::Password => "palavra-passe",
                Failure::Lock => "fechadura",
            });
            std::process::exit(3);
        }
    };
    let mut desk = press::Desk::new();
    if arguments[1] == "texto" {
        println!("{} páginas, título {:?}", book.pages.len(), book.title());
        for chapter in book.chapters() {
            println!("{}{} {:?}", "  ".repeat(chapter.level), chapter.title, chapter.goal);
        }
        for page in &book.pages {
            let text = pdf::text::Text::new(&press::read(&book, &mut desk, page));
            println!("{}", text.between(0, usize::MAX));
            for link in book.links(page) {
                println!("-> {:?} {:?}", link.area, link.aim);
            }
        }
        return;
    }
    let page = &book.pages[arguments[1].parse::<usize>().unwrap()];
    let (width, height) = press::size(page);
    let (width, height) = match arguments[2].strip_suffix("px") {
        Some(wide) => {
            let wide: f32 = wide.parse().unwrap();
            (wide as i32, (height * wide / width).round() as i32)
        }
        None => {
            let scale = arguments[2].parse::<f32>().unwrap() / 72.0;
            ((width * scale - 0.01).ceil() as i32, (height * scale - 0.01).ceil() as i32)
        }
    };
    let start = std::time::Instant::now();
    let paper = press::print(&book, &mut desk, page, (width, height), (0, 0, width, height), &mut |_| true).expect("não coube na memória");
    eprintln!("{width}x{height} em {:?}", start.elapsed());
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    out.extend(paper.dots.iter().flat_map(|dot| [(dot >> 16) as u8, (dot >> 8) as u8, *dot as u8]));
    std::fs::write(&arguments[3], out).unwrap();
}
