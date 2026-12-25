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

impl Date {
    /// Para o nome de um ficheiro: por ordem alfabética ficam por ordem de tempo.
    pub fn stamp(&self) -> String {
        let (day, month, year) = date(self.0 / 86_400);
        let seconds = self.0 % 86_400;
        alloc::format!("{year}-{month:02}-{day:02}-{:02}{:02}{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (day, month, year) = date(self.0 / 86_400);
        let seconds = self.0 % 86_400;
        write!(f, "{day:02}/{month:02}/{year} {:02}:{:02}:{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60)
    }
}
