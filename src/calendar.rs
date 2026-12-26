//! Data e hora: o relógio PL031 da máquina conta segundos desde 1970, sempre no
//! fuso UTC. Aqui transformam-se em dia, mês e ano.

use alloc::string::String;
use core::fmt;

pub struct Date(pub u64);

/// Dia, mês e ano de um número de dias desde 1 de janeiro de 1970. As contas
/// começam o ano em março, para o dia 29 de fevereiro ficar no fim.
fn date(days: u64) -> (u64, u64, u64) {
    let days = days + 719_468; // Desde 1 de março do ano zero.
    let (era, day) = (days / 146_097, days % 146_097); // 400 anos certos.
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (day, month, era * 400 + year + u64::from(month <= 2))
}

/// Quantas horas se somam a UTC.
pub struct Zone {
    pub name: &'static str,
    hours: i64,
    /// Mais uma entre o último domingo de março e o último de outubro, como na Europa.
    has_summer: bool,
}

const fn zone(name: &'static str, hours: i64, has_summer: bool) -> Zone {
    Zone { name, hours, has_summer }
}

/// A primeira é a de quem não escolheu nenhuma.
pub const ZONES: [Zone; 8] = [
    zone("Portugal", 0, true),
    zone("Açores", -1, true),
    zone("Espanha e França", 1, true),
    zone("Angola", 1, false),
    zone("Moçambique", 2, false),
    zone("Cabo Verde", -1, false),
    zone("Brasília", -3, false),
    zone("UTC", 0, false),
];

impl Zone {
    /// Os segundos de UTC passados para a hora daqui.
    pub fn local(&self, seconds: u64) -> u64 {
        seconds.saturating_add_signed((self.hours + i64::from(self.has_summer && is_summer(seconds))) * 3_600)
    }
}

/// Na Europa toda, a hora muda ao mesmo tempo: à uma da manhã de UTC.
fn is_summer(seconds: u64) -> bool {
    let hours = seconds / 3_600;
    let (day, month, _) = date(hours.saturating_sub(1) / 24);
    // 1970 começou numa quinta-feira; o domingo é o dia zero.
    let weekday = (hours.saturating_sub(1) / 24 + 4) % 7;
    // Num mês de 31 dias, já passou o último domingo?
    let after_last_sunday = day + 7 - weekday > 31;
    match month {
        4..=9 => true,
        3 => after_last_sunday,
        10 => !after_last_sunday,
        _ => false,
    }
}

impl Date {
    /// Para o nome de um ficheiro: por ordem alfabética ficam por ordem de tempo.
    pub fn stamp(&self) -> String {
        let (day, month, year) = date(self.0 / 86_400);
        let seconds = self.0 % 86_400;
        alloc::format!("{year}-{month:02}-{day:02}-{:02}{:02}{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60)
    }
}

impl Date {
    /// Como os .zip escrevem as datas: a hora em baixo e o dia em cima, de dois em dois
    /// segundos e desde 1980.
    pub fn dos(&self) -> u32 {
        let (day, month, year) = date(self.0 / 86_400);
        if year < 1980 {
            return 1 << 16 | 1 << 21;
        }
        let seconds = self.0 % 86_400;
        let time = seconds / 3_600 << 11 | seconds / 60 % 60 << 5 | seconds % 60 / 2;
        ((((year - 1980) & 127) << 9 | month << 5 | day) << 16 | time) as u32
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (day, month, year) = date(self.0 / 86_400);
        let seconds = self.0 % 86_400;
        write!(f, "{day:02}/{month:02}/{year} {:02}:{:02}:{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60)
    }
}
