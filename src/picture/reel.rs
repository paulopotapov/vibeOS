//! Imagens que se mexem: GIF, WebP e PNG com várias dentro, que se veem umas a seguir às
//! outras. Só se guarda a que se está a ver, e cada uma lê-se quando chega a vez dela.

use alloc::vec::Vec;

use super::{gif, png, webp, Picture};

/// O que se faz ao sítio de uma imagem antes de vir a seguinte.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum After {
    #[default]
    Keep,
    Clear,
    /// Volta ao que estava antes dela.
    Restore,
}

/// Uma das imagens, que pode mudar só um bocado da folha.
#[derive(Clone, Debug)]
pub struct Shot {
    /// Onde fica na folha: x, y, largura e altura.
    pub area: [usize; 4],
    /// Os milésimos que se vê.
    pub wait: u32,
    pub after: After,
    /// Pinta-se por cima do que lá está, em vez de o apagar.
    pub is_over: bool,
    /// Onde está no ficheiro.
    pub at: usize,
    pub end: usize,
    /// Nas GIF, a cor que não se vê.
    pub clear: Option<u8>,
}

/// Tudo o que o ficheiro diz antes de se lerem os pontos.
#[derive(Default)]
pub struct Script {
    pub width: usize,
    pub height: usize,
    /// Quantas vezes se vê do princípio ao fim. Com zero nunca para.
    pub plays: u32,
    pub shots: Vec<Shot>,
}

impl Script {
    fn read(data: &[u8], most: usize) -> Option<Self> {
        match data {
            [b'G', b'I', b'F', ..] => gif::shots(data, most),
            [b'R', b'I', b'F', b'F', ..] => webp::shots(data, most),
            [0x89, b'P', b'N', b'G', ..] => png::shots(data, most),
            _ => None,
        }
    }
}

/// A folha onde se vão pondo.
struct Board {
    picture: Picture,
    limit: usize,
    /// O que é preciso desfazer antes da próxima, e o que estava lá.
    last: Option<([usize; 4], After)>,
    old: Vec<u32>,
}

impl Board {
    fn new(script: &Script, limit: usize) -> Option<Self> {
        Some(Self { picture: Picture::new(script.width, script.height, limit)?, limit, last: None, old: Vec::new() })
    }

    /// Cada linha do bocado que cabe mesmo na folha.
    fn rows(&mut self, [x, y, w, h]: [usize; 4]) -> impl Iterator<Item = &mut [u32]> {
        let width = self.picture.width;
        let (left, right) = (x.min(width), x.saturating_add(w).min(width));
        self.picture.pixels.chunks_exact_mut(width).skip(y).take(h).map(move |row| &mut row[left..right])
    }

    fn put(&mut self, data: &[u8], shot: &Shot) -> Option<()> {
        let read = match data[0] {
            b'G' => gif::shot,
            b'R' => webp::shot,
            _ => png::shot,
        };
        let dots = read(data, shot, self.limit);
        match self.last.take() {
            Some((area, After::Clear)) => self.rows(area).for_each(|row| row.fill(0)),
            Some((area, After::Restore)) => {
                let old = core::mem::take(&mut self.old);
                let mut rest = &old[..];
                self.rows(area).for_each(|row| {
                    let (part, after) = rest.split_at(row.len());
                    row.copy_from_slice(part);
                    rest = after;
                });
            }
            _ => {}
        }
        if shot.after == After::Restore {
            self.old = self.rows(shot.area).flat_map(|row| row.iter().copied()).collect();
        }
        self.last = Some((shot.area, shot.after));
        for (row, dots) in self.rows(shot.area).zip(dots?.chunks_exact(shot.area[2])) {
            for (old, new) in row.iter_mut().zip(dots) {
                *old = if shot.is_over { over(*old, *new) } else { *new };
            }
        }
        Some(())
    }
}

/// Um ponto por cima de outro, que também pode deixar ver o que está por trás.
fn over(old: u32, new: u32) -> u32 {
    let (above, below) = (new >> 24, old >> 24);
    if above == 255 || below == 0 {
        return if above == 0 { old } else { new };
    }
    if above == 0 {
        return old;
    }
    // O que ainda se vê do de baixo.
    let below = (below * (255 - above) + 127) / 255;
    let all = above + below;
    [16, 8, 0].into_iter().fold(all << 24, |dot, shift| dot | (((new >> shift & 255) * above + (old >> shift & 255) * below + all / 2) / all) << shift)
}

/// Só a primeira, para quem quer uma imagem parada.
pub fn first(data: &[u8], limit: usize) -> Option<Picture> {
    let script = Script::read(data, 1)?;
    let mut board = Board::new(&script, limit)?;
    board.put(data, script.shots.first()?)?;
    Some(board.picture)
}

pub struct Reel {
    data: Vec<u8>,
    script: Script,
    board: Board,
    next: usize,
    played: u32,
}

#[allow(dead_code)]
impl Reel {
    /// Nada se for uma imagem parada. Antes do primeiro `advance` a folha está vazia.
    pub fn open(data: &[u8], limit: usize) -> Option<Self> {
        let script = Script::read(data, usize::MAX)?;
        if script.shots.len() < 2 {
            return None;
        }
        let board = Board::new(&script, limit)?;
        Some(Self { data: data.to_vec(), script, board, next: 0, played: 0 })
    }

    /// Passa à imagem seguinte, e diz quantos milésimos ela se vê. Nada se já acabou.
    pub fn advance(&mut self) -> Option<u32> {
        if self.next == self.script.shots.len() {
            self.played += 1;
            if self.script.plays > 0 && self.played >= self.script.plays {
                self.played = self.script.plays - 1;
                return None;
            }
            self.next = 0;
            // Cada volta começa com a folha limpa.
            self.board.last = None;
            self.board.picture.pixels.fill(0);
        }
        let shot = &self.script.shots[self.next];
        self.next += 1;
        // Uma estragada deixa a folha como estava.
        let _ = self.board.put(&self.data, shot);
        // Os outros navegadores também não acreditam em tempos destes, que muitas trazem por engano.
        Some(if shot.wait <= 10 { 100 } else { shot.wait })
    }

    pub fn picture(&self) -> &Picture {
        &self.board.picture
    }

    pub fn len(&self) -> usize {
        self.script.shots.len()
    }
}
