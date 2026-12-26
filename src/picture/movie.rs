//! Escreve um GIF que se mexe, uma imagem de cada vez. De cada uma só se guarda o que mudou, com
//! as cores que mais lhe convêm: um GIF não leva mais de 256 de cada vez.

use alloc::vec;
use alloc::vec::Vec;

/// As cores de uma imagem. A que sobra diz "fica como estava".
const MOST: usize = 255;
/// Uma casa da tabela das cores que ainda não se sabe.
const UNKNOWN: u8 = 255;
/// O tamanho da tabela onde a compressão procura.
const CODES: usize = 1 << 13;
const NONE: u32 = !0;

/// O que somar a cada ponto, num quadrado de oito por oito que se repete: vai de -3 a 3.
const fn noise(x: usize, y: usize) -> i8 {
    let (mut value, mut at) = (0, 0);
    while at < 3 {
        let (x, y) = (x >> at & 1, y >> at & 1);
        value |= ((x ^ y) << 1 | y) << (2 * (2 - at));
        at += 1;
    }
    ((2 * value as i32 - 63) / 16) as i8
}

/// O que `movie.s` precisa de saber para dar nomes às cores, por esta ordem.
#[repr(C)]
struct Names {
    table: *mut u8,
    colors: *const u32,
    planes: *const u8,
    noise: [i8; 8],
    count: u32,
    clear: u32,
}

/// Como vai a compressão, também pela ordem de `movie.s`.
#[repr(C)]
struct Pack {
    out: *mut u8,
    bits: u64,
    codes: *mut u32,
    count: u32,
    width: u32,
    next: u32,
    prefix: u32,
    clear: u32,
}

pub struct Movie {
    width: usize,
    height: usize,
    out: Vec<u8>,
    /// O que se vê agora, com as cores certas.
    last: Vec<u32>,
    /// Onde se escreve quanto dura a última imagem, e quando começou, em centésimos.
    open: Option<(usize, u64)>,
    /// De cada cor arredondada: quantos pontos há, e a última certa.
    shades: Vec<[u32; 2]>,
    table: Vec<u8>,
    codes: Vec<u32>,
    names: Vec<u8>,
}

/// A memória que gasta, sem contar com o que já está escrito.
pub fn cost(width: usize, height: usize) -> usize {
    width * height * 7 + (1 << 20)
}

impl Movie {
    pub fn new(width: usize, height: usize) -> Self {
        let mut out = Vec::from(*b"GIF89a");
        for size in [width, height] {
            out.extend((size as u16).to_le_bytes());
        }
        // Cada imagem traz as cores dela, e o filme volta sempre ao princípio.
        out.extend([0x70, 0, 0]);
        out.extend(*b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0");
        Self {
            width,
            height,
            out,
            last: vec![NONE; width * height],
            open: None,
            shades: vec![[0; 2]; 1 << 16],
            table: vec![UNKNOWN; 1 << 16],
            codes: vec![NONE; CODES],
            names: Vec::new(),
        }
    }

    /// Quantos bytes já tem.
    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// O que se vê a partir de agora num bocado: (x, y, largura) e os pontos dele, 0x00RRGGBB.
    /// `time` é em milésimos. Se for igual ao que já lá estava, não faz nada.
    pub fn add(&mut self, (left, top, wide): (usize, usize, usize), dots: &[u32], time: u64) {
        assert!(wide > 0 && left + wide <= self.width && top + dots.len().div_ceil(wide) <= self.height);
        // Só o retângulo que mudou mesmo.
        let mut area: Option<[usize; 4]> = None;
        for (y, row) in dots.chunks_exact(wide).enumerate() {
            let (from, to) = edges(row, &self.last[(top + y) * self.width + left..][..wide]);
            if from < to {
                let [x0, y0, x1, _] = area.unwrap_or([from, y, to, y]);
                area = Some([x0.min(from), y0, x1.max(to), y + 1]);
            }
        }
        let Some([x0, y0, x1, y1]) = area else { return };
        let (w, h) = (x1 - x0, y1 - y0);
        let width = self.width;
        let start = (top + y0) * width + left + x0;
        let rows = || dots.chunks_exact(wide).skip(y0).take(h).map(|row| &row[x0..x1]);
        self.names.clear();
        self.names.resize(w * h, 0);

        let mut few = Few::new();
        let is_few = rows().zip(self.last[start..].chunks(width)).all(|(row, last)| few.learn(row, last));
        let (colors, clear) = if is_few {
            let clear = few.colors.len() as u8;
            for ((row, last), out) in rows().zip(self.last[start..].chunks(width)).zip(self.names.chunks_exact_mut(w)) {
                few.name(out, row, last, clear);
            }
            (few.colors, clear)
        } else {
            self.shades.fill([0; 2]);
            rows().zip(self.last[start..].chunks(width)).for_each(|(row, last)| count(row, last, &mut self.shades));
            let colors = choose(&self.shades);
            self.table.fill(UNKNOWN);
            // As que faltam para oito repetem a primeira, e nunca ganham.
            let mut planes = vec![0u8; 3 * 256];
            for at in 0..256 {
                let color = colors.get(at).unwrap_or(&colors[0]);
                (0..3).for_each(|plane| planes[plane * 256 + at] = (color >> (16 - 8 * plane)) as u8);
            }
            let mut all = colors.clone();
            all.resize(256, NONE);
            for (y, ((row, last), out)) in rows().zip(self.last[start..].chunks(width)).zip(self.names.chunks_exact_mut(w)).enumerate() {
                let noise = core::array::from_fn(|x| noise((left + x0 + x) % 8, (top + y0 + y) % 8));
                let names = Names { table: self.table.as_mut_ptr(), colors: all.as_ptr(), planes: planes.as_ptr(), noise, count: colors.len().next_multiple_of(8) as u32, clear: MOST as u32 };
                name(out, row, last, &names);
            }
            (colors, MOST as u8)
        };
        rows().zip(self.last[start..].chunks_mut(width)).for_each(|(row, last)| last[..w].copy_from_slice(row));
        self.write([left + x0, top + y0, w, h], &colors, clear, time / 10);
    }

    fn write(&mut self, area: [usize; 4], colors: &[u32], clear: u8, now: u64) {
        self.close(now);
        self.out.extend([0x21, 0xf9, 4, 1 << 2 | 1]);
        self.open = Some((self.out.len(), now));
        self.out.extend([0, 0, clear, 0, 0x2c]);
        for size in area {
            self.out.extend((size as u16).to_le_bytes());
        }
        // Quantos bits são precisos para o número de cada cor.
        let depth = usize::from(clear).ilog2() + 1;
        self.out.push(0x80 | depth as u8 - 1);
        for at in 0..1 << depth {
            self.out.extend_from_slice(&colors.get(at).copied().unwrap_or(0).to_be_bytes()[1..]);
        }
        let depth = depth.max(2);
        self.out.push(depth as u8);
        let clear = 1 << depth;
        self.codes.fill(NONE);
        let mut pack = Pack { out: core::ptr::null_mut(), bits: clear, codes: self.codes.as_mut_ptr(), count: depth + 1, width: depth + 1, next: clear as u32 + 2, prefix: NONE, clear: clear as u32 };
        let mut block = Vec::new();
        for names in self.names.chunks(16_384) {
            pack_part(&mut pack, names, &mut block);
        }
        // O último bocado, e o código do fim.
        for code in [pack.prefix, clear as u32 + 1] {
            pack.bits |= u64::from(code) << pack.count;
            pack.count += pack.width;
            pack.width += u32::from(pack.next >> pack.width == 1 && pack.width < 12);
        }
        block.extend_from_slice(&pack.bits.to_le_bytes()[..pack.count.div_ceil(8) as usize]);
        // O dobro de cada vez era memória a mais num filme comprido.
        let size = block.len() + block.len() / 255 + 2;
        if self.out.capacity() - self.out.len() < size {
            self.out.reserve_exact(size + self.out.len() / 4);
        }
        for part in block.chunks(255) {
            self.out.push(part.len() as u8);
            self.out.extend_from_slice(part);
        }
        self.out.push(0);
    }

    /// Diz quanto durou a última imagem.
    fn close(&mut self, now: u64) {
        if let Some((at, since)) = self.open.take() {
            let time = now.saturating_sub(since).clamp(2, 0xffff) as u16;
            self.out[at..at + 2].copy_from_slice(&time.to_le_bytes());
        }
    }

    /// O ficheiro. A última imagem fica pelo menos um segundo, antes de voltar tudo ao princípio.
    pub fn finish(mut self, time: u64) -> Vec<u8> {
        let now = self.open.map_or(0, |(_, since)| (time / 10).max(since + 100));
        self.close(now);
        self.out.push(0x3b);
        self.out
    }
}

/// Poucas cores: cabem todas e nenhuma muda.
struct Few {
    colors: Vec<u32>,
    /// A cor e o número dela, ou `NONE`.
    places: [(u32, u8); 512],
}

impl Few {
    fn new() -> Self {
        Self { colors: Vec::new(), places: [(NONE, 0); 512] }
    }

    fn place(&self, color: u32) -> usize {
        let mut at = (color.wrapping_mul(0x9e37_79b1) >> 23) as usize;
        while self.places[at].0 != color && self.places[at].0 != NONE {
            at = (at + 1) % 512;
        }
        at
    }

    /// Junta as cores que mudaram. Falso se já não couberem.
    fn learn(&mut self, row: &[u32], last: &[u32]) -> bool {
        let mut before = NONE;
        for (color, last) in row.iter().zip(last) {
            if color == last || *color == before {
                continue;
            }
            before = *color;
            let at = self.place(*color);
            if self.places[at].0 == NONE {
                if self.colors.len() == MOST {
                    return false;
                }
                self.places[at] = (*color, self.colors.len() as u8);
                self.colors.push(*color);
            }
        }
        true
    }

    fn name(&self, out: &mut [u8], row: &[u32], last: &[u32], clear: u8) {
        let mut before = (NONE, 0);
        for (out, (color, last)) in out.iter_mut().zip(row.iter().zip(last)) {
            if color != last && *color != before.0 {
                before = self.places[self.place(*color)];
            }
            *out = if color == last { clear } else { before.1 };
        }
    }
}

/// Umas quantas cores parecidas, que vão ficar todas iguais: de onde a onde, na lista.
struct Group {
    from: usize,
    to: usize,
    /// Por onde se parte: a cor (16, 8 ou 0) e o meio dela.
    shift: u32,
    middle: u32,
    /// Quanto se perde por estarem juntas.
    loss: u64,
}

impl Group {
    fn new(all: &[[u32; 2]], from: usize, to: usize) -> Self {
        let mut best = Self { from, to, shift: 0, middle: 0, loss: 0 };
        let count: u64 = all[from..to].iter().map(|[count, _]| u64::from(*count)).sum();
        for shift in [8, 16, 0] {
            let (mut sum, mut squares) = (0u64, 0u64);
            for [count, color] in &all[from..to] {
                let part = u64::from(color >> shift & 255);
                sum += u64::from(*count) * part;
                squares += u64::from(*count) * part * part;
            }
            let loss = squares - sum * sum / count;
            if loss > best.loss {
                best = Self { shift, middle: (sum / count) as u32, loss, ..best };
            }
        }
        best
    }

    /// A cor de todas: a que mais se vê, se for de longe, ou então a média.
    fn color(&self, all: &[[u32; 2]]) -> u32 {
        let own = &all[self.from..self.to];
        let count: u64 = own.iter().map(|[count, _]| u64::from(*count)).sum();
        let [most, color] = own.iter().copied().max().unwrap_or_default();
        if u64::from(most) * 2 >= count {
            return color;
        }
        let mean = |shift: u32| ((own.iter().map(|[count, color]| u64::from(*count) * u64::from(color >> shift & 255)).sum::<u64>() + count / 2) / count) as u32;
        mean(16) << 16 | mean(8) << 8 | mean(0)
    }
}

/// As 255 cores que melhor servem: parte-se sempre o grupo onde se perde mais.
fn choose(shades: &[[u32; 2]]) -> Vec<u32> {
    let mut all: Vec<[u32; 2]> = shades.iter().copied().filter(|[count, _]| *count > 0).collect();
    let mut groups = vec![Group::new(&all, 0, all.len())];
    while groups.len() < MOST {
        let Some((at, worst)) = groups.iter().enumerate().max_by_key(|(_, group)| group.loss).filter(|(_, group)| group.loss > 0) else { break };
        let (from, to, shift, middle) = (worst.from, worst.to, worst.shift, worst.middle);
        // As mais escuras do que o meio, ou iguais, para o princípio.
        let mut split = from;
        for next in from..to {
            if all[next][1] >> shift & 255 <= middle {
                all.swap(split, next);
                split += 1;
            }
        }
        if split == from || split == to {
            groups[at].loss = 0;
            continue;
        }
        groups[at] = Group::new(&all, from, split);
        groups.push(Group::new(&all, split, to));
    }
    groups.iter().map(|group| group.color(&all)).collect()
}

/// Comprime mais uns números. O que sai vai para `out`.
fn pack_part(pack: &mut Pack, names: &[u8], out: &mut Vec<u8>) {
    // No pior caso são 12 bits de cada vez, e escrevem-se quatro bytes juntos.
    out.reserve(names.len() * 3 / 2 + 16);
    let start = out.len();
    pack.out = unsafe { out.as_mut_ptr().add(start) };
    let first = pack.out as usize;
    crush(pack, names);
    let done = pack.out as usize - first;
    unsafe { out.set_len(start + done) };
}

#[cfg(target_os = "none")]
use fast::{count, crush, edges, name};
#[cfg(not(target_os = "none"))]
use slow::{count, crush, edges, name};

#[cfg(target_os = "none")]
mod fast {
    use super::{Names, Pack};

    core::arch::global_asm!(include_str!("movie.s"), options(raw));

    unsafe extern "C" {
        fn movie_edges(row: *const u32, last: *const u32, count: usize) -> u64;
        fn movie_count(row: *const u32, last: *const u32, count: usize, shades: *mut [u32; 2]);
        fn movie_name(out: *mut u8, row: *const u32, last: *const u32, count: usize, names: *const Names);
        fn movie_pack(pack: *mut Pack, names: *const u8, count: usize);
    }

    pub fn edges(row: &[u32], last: &[u32]) -> (usize, usize) {
        let both = unsafe { movie_edges(row.as_ptr(), last.as_ptr(), row.len().min(last.len())) };
        (both as u32 as usize, (both >> 32) as usize)
    }

    pub fn count(row: &[u32], last: &[u32], shades: &mut [[u32; 2]]) {
        assert_eq!(shades.len(), 1 << 16);
        unsafe { movie_count(row.as_ptr(), last.as_ptr(), row.len().min(last.len()), shades.as_mut_ptr()) };
    }

    pub fn name(out: &mut [u8], row: &[u32], last: &[u32], names: &Names) {
        unsafe { movie_name(out.as_mut_ptr(), row.as_ptr(), last.as_ptr(), out.len().min(row.len()).min(last.len()), names) };
    }

    pub fn crush(pack: &mut Pack, names: &[u8]) {
        unsafe { movie_pack(pack, names.as_ptr(), names.len()) };
    }
}

/// O mesmo que `movie.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
mod slow {
    use super::{Names, Pack, CODES, NONE, UNKNOWN};

    pub fn edges(row: &[u32], last: &[u32]) -> (usize, usize) {
        let is_new = |at: &usize| row[*at] != last[*at];
        let count = row.len();
        (0..count).find(is_new).map_or((count, count), |from| (from, (0..count).rev().find(is_new).unwrap() + 1))
    }

    fn short(color: u32) -> usize {
        (color >> 19 & 31) as usize * 2048 + (color >> 10 & 63) as usize * 32 + (color >> 3 & 31) as usize
    }

    pub fn count(row: &[u32], last: &[u32], shades: &mut [[u32; 2]]) {
        for (color, _) in row.iter().zip(last).filter(|(color, last)| color != last) {
            let shade = &mut shades[short(*color)];
            *shade = [shade[0] + 1, *color];
        }
    }

    pub fn name(out: &mut [u8], row: &[u32], last: &[u32], names: &Names) {
        let table = unsafe { core::slice::from_raw_parts_mut(names.table, 1 << 16) };
        let colors = unsafe { core::slice::from_raw_parts(names.colors, 256) };
        let planes = unsafe { core::slice::from_raw_parts(names.planes, 3 * 256) };
        let mut look = |short: usize| {
            if table[short] == UNKNOWN {
                let (red, green, blue) = (short >> 11, short >> 5 & 63, short & 31);
                let color = [red << 3 | red >> 2, green << 2 | green >> 4, blue << 3 | blue >> 2];
                let far = |at: &usize| {
                    let part = |plane: usize| (color[plane] as u32).abs_diff(planes[plane * 256 + at].into()) / 2;
                    let [red, green, blue] = [0, 1, 2].map(|plane| part(plane) * part(plane));
                    red + 2 * green + blue
                };
                table[short] = (0..names.count as usize).min_by_key(far).unwrap_or(0) as u8;
            }
            table[short]
        };
        for (at, (out, (color, last))) in out.iter_mut().zip(row.iter().zip(last)).enumerate() {
            if color == last {
                *out = names.clear as u8;
                continue;
            }
            *out = look(short(*color));
            if colors[usize::from(*out)] != *color {
                let noise = i32::from(names.noise[at % 8]);
                let part = |shift: u32| ((color >> shift & 255) as i32 + noise).clamp(0, 255) as u32;
                *out = look(short(part(16) << 16 | part(8) << 8 | part(0)));
            }
        }
    }

    fn put(pack: &mut Pack, code: u32) {
        pack.bits |= u64::from(code) << pack.count;
        pack.count += pack.width;
        if pack.count >= 32 {
            unsafe {
                pack.out.cast::<u32>().write_unaligned(pack.bits as u32);
                pack.out = pack.out.add(4);
            }
            pack.bits >>= 32;
            pack.count -= 32;
        }
    }

    pub fn crush(pack: &mut Pack, names: &[u8]) {
        let codes = unsafe { core::slice::from_raw_parts_mut(pack.codes, CODES) };
        for name in names {
            let name = u32::from(*name);
            if pack.prefix == NONE {
                pack.prefix = name;
                continue;
            }
            let key = pack.prefix << 8 | name;
            let mut at = (key.wrapping_mul(0x9e37_79b1) >> 19) as usize;
            while codes[at] != NONE && codes[at] >> 12 != key {
                at = (at + 1) % CODES;
            }
            if codes[at] != NONE {
                pack.prefix = codes[at] & 4095;
                continue;
            }
            put(pack, pack.prefix);
            if pack.next >> pack.width != 0 && pack.width < 12 {
                pack.width += 1;
            }
            if pack.next < 4096 {
                codes[at] = key << 12 | pack.next;
                pack.next += 1;
            } else {
                put(pack, pack.clear);
                codes.fill(NONE);
                pack.width = 32 - pack.clear.leading_zeros();
                pack.next = pack.clear + 2;
            }
            pack.prefix = name;
        }
    }
}
