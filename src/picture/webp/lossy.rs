//! WebP com perdas: uma fotografia, guardada como a primeira imagem de um filme VP8
//! (RFC 6386). Cada quadrado de 16 por 16 adivinha-se pelos vizinhos já feitos, e o que
//! falta para ficar certo vem como uma soma de ondas.

use alloc::vec::Vec;

use super::guess::{self, Edges, LINE};
use super::smooth::{self, Strength};
use super::tables::{AC, CHANGES, DC, MODES, TOKENS};

/// Os pontos de uma das três partes da imagem: a luz, e as duas da cor.
pub struct Plane {
    pub dots: Vec<u8>,
    pub line: usize,
}

/// A imagem antes de ter vermelho, verde e azul. As cores têm metade dos pontos de lado.
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub planes: [Plane; 3],
    /// Até que linha se conseguiu ler: as que chegam cortadas não têm o resto.
    pub done: usize,
}

/// Lê bits que quase sempre se adivinham: quanto mais certo o palpite, menos ele gasta.
struct Coins<'a> {
    data: &'a [u8],
    at: usize,
    /// O número que se está a ler, com `spare` bits abaixo dos oito que contam.
    value: u64,
    spare: i32,
    range: u32,
}

impl<'a> Coins<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0, value: 0, spare: -8, range: 255 }
    }

    /// `chance` em 256 é a sorte de sair falso.
    #[inline(always)]
    fn flip(&mut self, chance: u8) -> bool {
        if self.spare < 0 {
            self.fill();
        }
        let split = 1 + ((self.range - 1) * u32::from(chance) >> 8);
        let line = u64::from(split) << self.spare;
        let is_true = self.value >= line;
        if is_true {
            self.value -= line;
            self.range -= split;
        } else {
            self.range = split;
        }
        let shift = self.range.leading_zeros() - 24;
        self.range <<= shift;
        self.spare -= shift as i32;
        is_true
    }

    #[cold]
    fn fill(&mut self) {
        while self.spare < 40 {
            self.value = self.value << 8 | u64::from(self.data.get(self.at).copied().unwrap_or(0));
            self.at += 1;
            self.spare += 8;
        }
    }

    fn is_past_the_end(&self) -> bool {
        self.at as i32 * 8 - self.spare > self.data.len() as i32 * 8 + 16
    }

    fn bit(&mut self) -> bool {
        self.flip(128)
    }

    fn number(&mut self, bits: u32) -> i32 {
        (0..bits).fold(0, |value, _| value << 1 | i32::from(self.bit()))
    }

    /// O número e depois o sinal.
    fn signed(&mut self, bits: u32) -> i32 {
        let value = self.number(bits);
        if self.bit() { -value } else { value }
    }

    /// Um número que pode não vir.
    fn maybe(&mut self, bits: u32) -> i32 {
        if self.bit() { self.signed(bits) } else { 0 }
    }
}

/// Quanto vale cada degrau de cada género de quadrado: o primeiro número e os outros.
#[derive(Clone, Copy, Default)]
struct Steps {
    light: [i32; 2],
    average: [i32; 2],
    color: [i32; 2],
}

type Chances = [[[[u8; 11]; 3]; 8]; 4];

struct Header {
    /// A imagem pode ter quatro zonas com qualidades diferentes.
    steps: [Steps; 4],
    levels: [i32; 4],
    zones: Option<[u8; 3]>,
    is_simple: bool,
    sharpness: i32,
    /// O que se soma ao alisar: a todos, e aos quadrados adivinhados aos bocados.
    level_changes: [i32; 2],
    chances: Chances,
    /// A sorte de um quadrado trazer ondas, se os puder haver sem elas.
    full: Option<u8>,
}

fn read_header(coins: &mut Coins) -> (Header, u32) {
    // Que cores são e se é preciso cortar as que passam: não muda nada.
    coins.number(2);
    let (mut qualities, mut levels, mut zones, mut is_absolute) = ([0; 4], [0; 4], None, false);
    if coins.bit() {
        let (has_zones, has_values) = (coins.bit(), coins.bit());
        if has_values {
            is_absolute = coins.bit();
            qualities = [(); 4].map(|_| coins.maybe(7));
            levels = [(); 4].map(|_| coins.maybe(6));
        }
        if has_zones {
            zones = Some([(); 3].map(|_| if coins.bit() { coins.number(8) as u8 } else { 255 }));
        }
    }
    let is_simple = coins.bit();
    let level = coins.number(6);
    let sharpness = coins.number(3);
    let mut level_changes = [0; 2];
    if coins.bit() && coins.bit() {
        // As outras são para as imagens seguintes de um filme.
        let all = [(); 8].map(|_| coins.maybe(6));
        level_changes = [all[0], all[4]];
    }
    let parts = coins.number(2) as u32;
    let quality = coins.number(7);
    let [light, average, average_waves, color, color_waves] = [(); 5].map(|_| coins.maybe(4));
    let steps = qualities.map(|own| {
        let quality = if is_absolute { own } else { quality + own };
        let step = |table: &[u16; 128], change: i32| i32::from(table[(quality + change).clamp(0, 127) as usize]);
        Steps {
            light: [step(&DC, light), step(&AC, 0)],
            average: [2 * step(&DC, average), (step(&AC, average_waves) * 155 / 100).max(8)],
            color: [step(&DC, color).min(132), step(&AC, color_waves)],
        }
    });
    if level == 0 {
        // Não é para alisar nada.
        (levels, level_changes) = ([0; 4], [0; 2]);
    } else if !is_absolute {
        levels = levels.map(|own| level + own);
    }
    // Se as sortes ficam para a imagem seguinte: não há.
    coins.bit();
    let mut chances = TOKENS;
    let changes = CHANGES.iter().flatten().flatten().flatten();
    for (chance, change) in chances.iter_mut().flatten().flatten().flatten().zip(changes) {
        if coins.flip(*change) {
            *chance = coins.number(8) as u8;
        }
    }
    let full = if coins.bit() { Some(coins.number(8) as u8) } else { None };
    (Header { steps, levels, zones, is_simple, sharpness, level_changes, chances, full }, parts)
}

/// Lê as ondas de um quadrado de 4 por 4, a começar na onda `from`. `near` é quantos
/// dos dois vizinhos trazem ondas. Diz quantas posições leu.
fn read_waves(coins: &mut Coins, chances: &[[[u8; 11]; 3]; 8], near: usize, from: usize, steps: [i32; 2], out: &mut [i16; 16]) -> usize {
    const BANDS: [usize; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
    const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
    let (mut near, mut can_end) = (near, true);
    for at in from..16 {
        let chance = &chances[BANDS[at]][near];
        if can_end && !coins.flip(chance[0]) {
            return at;
        }
        if !coins.flip(chance[1]) {
            // Depois de um zero vem sempre mais alguma coisa.
            (near, can_end) = (0, false);
            continue;
        }
        can_end = true;
        let value = if !coins.flip(chance[2]) {
            near = 1;
            1
        } else {
            near = 2;
            let mut flip = |at: usize| coins.flip(chance[at]);
            // Os maiores vêm em grupos: onde o grupo começa, e a sorte de cada bit do resto.
            let (base, bits): (i32, &[u8]) = if !flip(3) {
                if !flip(4) { (2, &[]) } else { (3 + i32::from(flip(5)), &[]) }
            } else if !flip(6) {
                if !flip(7) { (5, &[159]) } else { (7, &[165, 145]) }
            } else if !flip(8) {
                if !flip(9) { (11, &[173, 148, 140]) } else { (19, &[176, 155, 140, 135]) }
            } else if !flip(10) {
                (35, &[180, 157, 141, 134, 130])
            } else {
                (67, &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129])
            };
            base + bits.iter().fold(0, |value, chance| value << 1 | i32::from(coins.flip(*chance)))
        };
        let value = if coins.bit() { -value } else { value };
        out[ZIGZAG[at]] = (value * steps[usize::from(at > 0)]) as i16;
    }
    16
}

/// As médias dos 16 quadrados de um bloco também vêm como ondas.
fn spread_averages(input: &[i16; 16], waves: &mut [[i16; 16]; 25]) {
    let turn = |[a, b, c, d]: [i32; 4]| {
        let (outer, inner, less, far) = (a + d, b + c, b - c, a - d);
        [outer + inner, less + far, outer - inner, far - less]
    };
    let mut middle = [0; 16];
    for x in 0..4 {
        let column = turn([0, 4, 8, 12].map(|y| i32::from(input[x + y])));
        (0..4).for_each(|y| middle[4 * y + x] = column[y]);
    }
    for y in 0..4 {
        let row = turn([0, 1, 2, 3].map(|x| middle[4 * y + x]));
        (0..4).for_each(|x| waves[4 * y + x][0] = (row[x] + 3 >> 3) as i16);
    }
}

/// O que se sabe dos quadrados feitos por cima, ou à esquerda: como se adivinharam os
/// quatro bocados da ponta, e quais trazem ondas (4 de luz, 2 e 2 de cor, e as médias).
#[derive(Clone, Copy, Default)]
struct Beside {
    modes: [u8; 4],
    waves: [bool; 9],
}

/// Desfaz o bocado "VP8 " de um ficheiro. As linhas que faltarem ficam por fazer.
pub fn decode(data: &[u8], limit: usize) -> Option<Photo> {
    let ([a, b, c, 0x9d, 0x01, 0x2a, w0, w1, h0, h1], rest) = data.split_first_chunk::<10>()? else { return None };
    let tag = u32::from_le_bytes([*a, *b, *c, 0]);
    let (width, height) = (usize::from(u16::from_le_bytes([*w0, *w1]) & 0x3fff), usize::from(u16::from_le_bytes([*h0, *h1]) & 0x3fff));
    // Só a primeira imagem de um filme se lê sozinha, e tem de ser para se ver.
    if tag & 1 != 0 || tag >> 4 & 1 == 0 || !(1..=limit).contains(&(width * height)) {
        return None;
    }
    let (first, rest) = rest.split_at_checked((tag >> 5) as usize)?;
    let mut coins = Coins::new(first);
    let (header, parts) = read_header(&mut coins);
    // As ondas podem vir em várias partes: uma linha de blocos em cada, à vez.
    let count = 1usize << parts;
    let (sizes, mut rest) = rest.split_at_checked(3 * (count - 1))?;
    let mut waves_from = Vec::new();
    for size in sizes.chunks_exact(3) {
        let size = u32::from_le_bytes([size[0], size[1], size[2], 0]) as usize;
        let (part, after) = rest.split_at(size.min(rest.len()));
        waves_from.push(Coins::new(part));
        rest = after;
    }
    waves_from.push(Coins::new(rest));

    let (columns, rows) = (width.div_ceil(16), height.div_ceil(16));
    let plane = |size: usize| {
        let mut dots = Vec::new();
        dots.try_reserve_exact(columns * rows * size * size).ok()?;
        dots.resize(columns * rows * size * size, 0);
        Some(Plane { dots, line: columns * size })
    };
    let mut photo = Photo { width, height, planes: [plane(16)?, plane(8)?, plane(8)?], done: 0 };
    let mut strengths = Vec::new();
    let mut above = Vec::new();
    above.resize(columns, Beside::default());
    for row in 0..rows {
        let mut left = Beside::default();
        let from = &mut waves_from[row % count];
        for column in 0..columns {
            let zone = header.zones.map_or(0, |[first, low, high]| if coins.flip(first) { 2 + usize::from(coins.flip(high)) } else { usize::from(coins.flip(low)) });
            let is_empty = header.full.is_some_and(|chance| coins.flip(chance));
            let up = &mut above[column];
            // Um bloco adivinha-se inteiro, ou em 16 bocados, cada um à sua maneira.
            let mut whole = None;
            let mut modes = [0; 16];
            if coins.flip(145) {
                let mode = if coins.flip(156) { if coins.flip(128) { guess::SLOPE } else { guess::ACROSS } } else if coins.flip(163) { guess::DOWN } else { guess::FLAT };
                whole = Some(mode);
                (up.modes, left.modes) = ([mode; 4], [mode; 4]);
            } else {
                for at in 0..16 {
                    let mode = read_mode(&mut coins, &MODES[usize::from(up.modes[at % 4])][usize::from(left.modes[at / 4])]);
                    modes[at] = mode;
                    (up.modes[at % 4], left.modes[at / 4]) = (mode, mode);
                }
            }
            let color_mode = if !coins.flip(142) {
                guess::FLAT
            } else if !coins.flip(114) {
                guess::DOWN
            } else if !coins.flip(183) {
                guess::ACROSS
            } else {
                guess::SLOPE
            };

            let mut waves = [[0i16; 16]; 25];
            let mut has_waves = false;
            if is_empty {
                // As médias de um bloco feito aos bocados não existem: ficam como estavam.
                let keep = |beside: &mut Beside| beside.waves = core::array::from_fn(|at| at == 8 && whole.is_none() && beside.waves[8]);
                keep(up);
                keep(&mut left);
            } else {
                let steps = header.steps[zone];
                let (mut kind, mut first) = (3, 0);
                if whole.is_some() {
                    let mut averages = [0; 16];
                    let near = usize::from(up.waves[8]) + usize::from(left.waves[8]);
                    let read = read_waves(from, &header.chances[1], near, 0, steps.average, &mut averages);
                    (up.waves[8], left.waves[8]) = (read > 0, read > 0);
                    if read > 0 {
                        spread_averages(&averages, &mut waves);
                    }
                    (kind, first) = (0, 1);
                }
                for at in 0..24 {
                    // Onde ficam os vizinhos: a luz tem quatro por lado, e as cores dois.
                    let (x, y, kind, first, steps) = match at {
                        0..=15 => (at % 4, at / 4, kind, first, steps.light),
                        _ => (4 + (at - 16) / 4 * 2 + at % 2, 4 + (at - 16) / 4 * 2 + at / 2 % 2, 2, 0, steps.color),
                    };
                    let near = usize::from(up.waves[x]) + usize::from(left.waves[y]);
                    let read = read_waves(from, &header.chances[kind], near, first, steps, &mut waves[at]);
                    (up.waves[x], left.waves[y]) = (read > first, read > first);
                    has_waves |= read > 1 || waves[at][0] != 0;
                }
            }

            let edges = Edges { row, column, columns };
            draw(&mut photo, &edges, whole, &modes, color_mode, &waves);
            let change = header.level_changes[0] + if whole.is_none() { header.level_changes[1] } else { 0 };
            strengths.push(Strength::new((header.levels[zone] + change).clamp(0, 63), header.sharpness, has_waves || whole.is_none()));
        }
        if coins.is_past_the_end() || waves_from[row % count].is_past_the_end() {
            break;
        }
        photo.done = (16 * (row + 1)).min(height);
    }
    if photo.done == 0 {
        return None;
    }
    // Só se alisa no fim, que os vizinhos adivinham-se por alisar.
    strengths.truncate(photo.done.div_ceil(16) * columns);
    smooth::blocks(&mut photo.planes, &strengths, columns, header.is_simple);
    Some(photo)
}

fn read_mode(coins: &mut Coins, chances: &[u8; 9]) -> u8 {
    let mut flip = |at: usize| coins.flip(chances[at]);
    if !flip(0) {
        return guess::FLAT;
    }
    if !flip(1) {
        return guess::SLOPE;
    }
    if !flip(2) {
        return guess::DOWN;
    }
    if !flip(3) {
        return if !flip(4) { guess::ACROSS } else { 5 + u8::from(flip(5)) };
    }
    if !flip(6) {
        return 4;
    }
    if !flip(7) { 7 } else { 8 + u8::from(flip(8)) }
}

/// Faz um bloco: adivinha e depois corrige com as ondas.
fn draw(photo: &mut Photo, edges: &Edges, whole: Option<u8>, modes: &[u8; 16], color_mode: u8, waves: &[[i16; 16]; 25]) {
    let [light, colors @ ..] = &mut photo.planes;
    let mut work = edges.gather(light, 16);
    if let Some(mode) = whole {
        guess::block(&mut work, 16, mode, edges);
    }
    for (at, waves) in waves[..16].iter().enumerate() {
        let start = LINE * (1 + at / 4 * 4) + 1 + at % 4 * 4;
        if whole.is_none() {
            guess::small(&mut work, start, modes[at]);
        }
        if has_any(waves) {
            add_waves(&mut work, start, waves);
        }
    }
    edges.put(light, 16, &work);
    for (plane, waves) in colors.iter_mut().zip(waves[16..24].chunks_exact(4)) {
        let mut work = edges.gather(plane, 8);
        guess::block(&mut work, 8, color_mode, edges);
        for (at, waves) in waves.iter().enumerate().filter(|(_, waves)| has_any(waves)) {
            add_waves(&mut work, LINE * (1 + at / 2 * 4) + 1 + at % 2 * 4, waves);
        }
        edges.put(plane, 8, &work);
    }
}

fn has_any(waves: &[i16; 16]) -> bool {
    waves.iter().any(|wave| *wave != 0)
}

/// Transforma as ondas em diferenças, e soma-as ao que se adivinhou.
#[cfg(target_os = "none")]
fn add_waves(work: &mut guess::Work, start: usize, waves: &[i16; 16]) {
    unsafe extern "C" {
        fn photo_waves(dots: *mut u8, line: usize, waves: *const i16);
    }
    let square = &mut work[start..start + 3 * LINE + 4];
    unsafe { photo_waves(square.as_mut_ptr(), LINE, waves.as_ptr()) }
}

/// O mesmo que `photo.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn add_waves(work: &mut guess::Work, start: usize, waves: &[i16; 16]) {
    // A raiz de dois vezes o cosseno e o seno de 22,5 graus, em 65536 avos.
    let cos = |value: i32| value + (value * 20_091 >> 16);
    let sin = |value: i32| value * 35_468 >> 16;
    let turn = |[a, b, c, d]: [i32; 4]| {
        let (even, odd) = ((a + c, a - c), (cos(b) + sin(d), sin(b) - cos(d)));
        [even.0 + odd.0, even.1 + odd.1, even.1 - odd.1, even.0 - odd.0]
    };
    // As contas são em 16 bits, e numa imagem estragada podem dar a volta.
    let mut middle = [0i16; 16];
    for x in 0..4 {
        let column = turn([0, 4, 8, 12].map(|y| i32::from(waves[x + y])));
        (0..4).for_each(|y| middle[4 * y + x] = column[y] as i16);
    }
    for y in 0..4 {
        let row = turn([0, 1, 2, 3].map(|x| i32::from(middle[4 * y + x])));
        for (dot, change) in work[start + LINE * y..][..4].iter_mut().zip(row) {
            *dot = (i32::from(*dot) + (i32::from(change as i16) + 4 >> 3)).clamp(0, 255) as u8;
        }
    }
}
