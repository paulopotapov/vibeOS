//! O que está escrito numa página, letra a letra e pela ordem em que se lê. Um PDF só diz onde
//! está cada bocado: os espaços e as linhas novas têm de se adivinhar pelas distâncias.

use alloc::string::String;
use alloc::vec::Vec;

use super::press::Word;
use crate::search::plain;

#[derive(Clone, Copy, Debug)]
pub struct Letter {
    pub letter: char,
    /// Esquerda, cima, direita, baixo, em pontos da página.
    pub area: [f32; 4],
    pub line: u32,
}

#[derive(Default)]
pub struct Text {
    pub letters: Vec<Letter>,
}

impl Text {
    pub fn new(words: &[Word]) -> Text {
        let mut letters: Vec<Letter> = Vec::with_capacity(words.len());
        let (mut line, mut before): (u32, Option<&Word>) = (0, None);
        for word in words {
            if let Some(last) = before {
                // As letras a fingir de grossas escrevem-se duas vezes, quase no mesmo sítio.
                let tall = (last.area[3] - last.area[1]).max(last.area[2] - last.area[0]).max(1.0);
                if last.text == word.text && word.text.trim() != "" && (0..4).all(|at| (last.area[at] - word.area[at]).abs() < 0.08 * tall) {
                    continue;
                }
                match gap(last, word) {
                    Gap::None => {}
                    Gap::Space => {
                        let is_spaced = letters.last().is_some_and(|letter| letter.letter == ' ') || word.text.starts_with(' ');
                        if !is_spaced {
                            let (a, b) = (last.area, word.area);
                            letters.push(Letter { letter: ' ', area: [a[2].min(b[2]), a[1].min(b[1]), b[0].max(a[0]), a[3].max(b[3])], line });
                        }
                    }
                    Gap::Line => {
                        letters.push(Letter { letter: '\n', area: [last.area[2], last.area[1], last.area[2], last.area[3]], line });
                        line += 1;
                    }
                }
            }
            // As que valem por várias (como o "fi" junto) repartem o sítio.
            let count = word.text.chars().count().max(1) as f32;
            for (at, letter) in word.text.chars().enumerate() {
                let [left, top, right, low] = word.area;
                let wide = (right - left) / count;
                let letter = if letter.is_whitespace() { ' ' } else { letter };
                letters.push(Letter { letter, area: [left + wide * at as f32, top, left + wide * (at + 1) as f32, low], line });
            }
            before = Some(word);
        }
        Text { letters }
    }

    /// Sem acentos e em minúsculas, para procurar. Fica com tantas letras como tem.
    pub fn plain(&self) -> String {
        self.letters.iter().map(|letter| if letter.letter == '\n' { ' ' } else { plain(letter.letter) }).collect()
    }

    pub fn between(&self, from: usize, to: usize) -> String {
        self.letters.get(from..to.min(self.letters.len())).unwrap_or(&[]).iter().map(|letter| letter.letter).collect()
    }

    /// Os retângulos que tapam estas letras, um por cada linha.
    pub fn areas(&self, from: usize, to: usize) -> Vec<[f32; 4]> {
        let mut out: Vec<(u32, [f32; 4])> = Vec::new();
        for letter in self.letters.get(from..to.min(self.letters.len())).unwrap_or(&[]).iter().filter(|letter| letter.letter != '\n') {
            let own = letter.area;
            match out.last_mut() {
                Some((line, area)) if *line == letter.line => *area = [area[0].min(own[0]), area[1].min(own[1]), area[2].max(own[2]), area[3].max(own[3])],
                _ => out.push((letter.line, own)),
            }
        }
        out.into_iter().map(|(_, area)| area).collect()
    }

    /// O sítio entre letras mais perto deste ponto, e a que distância fica.
    pub fn nearest(&self, x: f32, y: f32) -> Option<(usize, f32)> {
        let away = |value: f32, low: f32, high: f32| (low - value).max(value - high).max(0.0);
        let mut best: Option<(usize, f32)> = None;
        for (at, letter) in self.letters.iter().enumerate().filter(|(_, letter)| letter.letter != '\n') {
            let [left, top, right, low] = letter.area;
            // A linha certa conta mais do que a letra certa.
            let far = away(x, left, right) + 4.0 * away(y, top, low);
            if best.is_none_or(|(_, least)| far < least) {
                best = Some((at + usize::from(x > (left + right) / 2.0), far));
            }
        }
        best
    }

    /// A palavra onde está esta letra.
    pub fn word(&self, at: usize) -> (usize, usize) {
        let is_word = |at: usize| self.letters.get(at).is_some_and(|letter| letter.letter.is_alphanumeric() || letter.letter == '_');
        let at = if is_word(at) { at } else { at.saturating_sub(1) };
        let from = (0..at).rev().take_while(|at| is_word(*at)).last().unwrap_or(at);
        (from, (at..self.letters.len()).take_while(|at| is_word(*at)).last().map_or(at, |last| last + 1))
    }
}

enum Gap {
    None,
    Space,
    Line,
}

fn gap(last: &Word, next: &Word) -> Gap {
    let middle = |word: &Word| ((word.area[0] + word.area[2]) / 2.0, (word.area[1] + word.area[3]) / 2.0);
    let ((ax, ay), (bx, by)) = (middle(last), middle(next));
    let (wx, wy) = last.way;
    // Ao longo da escrita, e para o lado dela.
    let (along, aside) = ((bx - ax) * wx + (by - ay) * wy, (bx - ax) * wy - (by - ay) * wx);
    let long = |word: &Word| (word.area[2] - word.area[0]) * wx.abs() + (word.area[3] - word.area[1]) * wy.abs();
    let tall = |word: &Word| (word.area[2] - word.area[0]) * wy.abs() + (word.area[3] - word.area[1]) * wx.abs();
    let high = tall(last).min(tall(next)).max(0.1);
    let turned = wx * next.way.0 + wy * next.way.1 < 0.9;
    let free = along - (long(last) + long(next)) / 2.0;
    if turned || aside.abs() > 0.6 * high.max(tall(last).max(tall(next)) * 0.7) || free < -1.5 * high {
        Gap::Line
    } else if free > 0.17 * high {
        Gap::Space
    } else {
        Gap::None
    }
}
