//! Lê ficheiros .wav e passa-os aos 48 000 valores por segundo que o vibeOS toca.

use super::system::abi::SOUND_RATE;

pub struct Wav<'a> {
    data: &'a [u8],
    /// Bytes de um valor, e de um instante com todos os lados.
    size: usize,
    frame: usize,
    channels: usize,
    is_float: bool,
    rate: u32,
}

impl<'a> Wav<'a> {
    pub fn open(file: &'a [u8]) -> Option<Self> {
        if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
            return None;
        }
        let half = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
        let word = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
        let mut format = None;
        let mut at = 12;
        loop {
            let (name, size) = (file.get(at..at + 4)?, word(at + 4)? as usize);
            let start = at + 8;
            match name {
                b"fmt " => {
                    let kind = match half(start)? {
                        // O formato verdadeiro vem mais à frente.
                        0xfffe if size >= 26 => half(start + 24)?,
                        kind => kind,
                    };
                    let (channels, rate, bits) = (half(start + 2)? as usize, word(start + 4)?, half(start + 14)?);
                    let good = matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32));
                    if !good || !(1..=8).contains(&channels) || !(1_000..=400_000).contains(&rate) {
                        return None;
                    }
                    format = Some((channels, rate, usize::from(bits / 8), kind == 3));
                }
                b"data" => {
                    let (channels, rate, size_of_one, is_float) = format?;
                    // Quem grava em direto nem sempre volta atrás para escrever o tamanho.
                    let data = &file[start..start.saturating_add(size).min(file.len())];
                    let frame = channels * size_of_one;
                    return (data.len() >= frame).then_some(Self { data, size: size_of_one, frame, channels, is_float, rate });
                }
                _ => {}
            }
            at = start.checked_add(size.checked_add(size % 2)?)?;
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Quantos lados tem, e quantas amostras cada um.
    pub fn sides(&self) -> usize {
        self.channels.min(2)
    }

    pub fn length(&self) -> usize {
        self.data.len() / self.frame
    }

    /// Os dois lados de uma amostra, tal como está no ficheiro.
    pub fn pair(&self, index: usize) -> [i32; 2] {
        [0, 1].map(|channel| self.value(index, channel))
    }

    pub fn milliseconds(&self) -> u64 {
        (self.data.len() / self.frame) as u64 * 1_000 / u64::from(self.rate)
    }

    fn value(&self, index: usize, channel: usize) -> i32 {
        let at = index * self.frame + channel.min(self.channels - 1) * self.size;
        let bytes = &self.data[at..at + self.size];
        match *bytes {
            [a] => (i32::from(a) - 128) << 8,
            [a, b] => i16::from_le_bytes([a, b]).into(),
            [_, b, c] => i16::from_le_bytes([b, c]).into(),
            [a, b, c, d] if self.is_float => (f32::from_le_bytes([a, b, c, d]) * 32_767.0) as i32,
            [_, _, c, d] => i16::from_le_bytes([c, d]).into(),
            _ => 0,
        }
    }

    /// O som no instante número `index`, já à velocidade certa. `None` depois do fim.
    pub fn sample(&self, index: u64) -> Option<[i16; 2]> {
        // O instante no ficheiro, com 16 bits para o que fica entre dois valores.
        let place = (index * u64::from(self.rate) << 16) / u64::from(SOUND_RATE);
        let (first, part) = ((place >> 16) as usize, (place & 0xffff) as i64);
        let last = self.data.len() / self.frame - 1;
        if first > last {
            return None;
        }
        let next = (first + 1).min(last);
        Some([0, 1].map(|channel| {
            let (a, b) = (i64::from(self.value(first, channel)), i64::from(self.value(next, channel)));
            (a + ((b - a) * part >> 16)).clamp(-32_768, 32_767) as i16
        }))
    }
}
