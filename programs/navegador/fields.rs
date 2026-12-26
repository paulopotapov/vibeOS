//! O que os campos de um formulário sabem fazer além de guardar texto: os números com um
//! mínimo, um máximo e um passo, as datas e as horas, as cores, e as linhas das caixas de texto.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::css::values;
use super::html::Document;
use super::maths;
use super::page::{field, value, Field, Values};

/// Que parte do tempo se escolhe num campo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Date,
    Month,
    Week,
    Time,
    /// O dia e a hora.
    Both,
}

/// Uma das partes de uma data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Year,
    Month,
    Day,
    Week,
    Hour,
    Minute,
    Second,
}

/// Uma data ou uma hora, talvez ainda por acabar de escrever.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    parts: [Option<u32>; 7],
}

const DAY: f64 = 86_400_000.0;
pub const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/// Quantos dias passaram desde 1 de janeiro de 1970. As contas começam o ano em março, para o
/// dia 29 de fevereiro ficar no fim.
pub fn days(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let (era, inside) = (year.div_euclid(400), year.rem_euclid(400));
    let month = (i64::from(month) + 9) % 12;
    let place = (153 * month + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + inside * 365 + inside / 4 - inside / 100 + place - 719_468
}

/// O ano, o mês e o dia de um número de dias desde 1970.
pub fn date(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (era * 400 + year + i64::from(month <= 2), month as u32, day as u32)
}

pub fn month_length(year: i64, month: u32) -> u32 {
    let next = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    (days(next.0, next.1, 1) - days(year, month, 1)) as u32
}

/// O dia da semana, com a segunda-feira a zero.
pub fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// A segunda-feira da semana 1: a primeira que tem quatro dias desse ano.
fn first_week(year: i64) -> i64 {
    let fourth = days(year, 1, 4);
    fourth - weekday(fourth)
}

/// O ano e o número da semana deste dia.
pub fn week(day: i64) -> (i64, u32) {
    // Quem manda no ano da semana é a quinta-feira dela.
    let (year, ..) = date(day - weekday(day) + 3);
    (year, ((day - first_week(year)) / 7) as u32 + 1)
}

/// A segunda-feira desta semana.
pub fn week_start(year: i64, week: u32) -> i64 {
    first_week(year) + 7 * (i64::from(week) - 1)
}

fn week_count(year: i64) -> u32 {
    ((first_week(year + 1) - first_week(year)) / 7) as u32
}

impl When {
    pub fn read(kind: &str) -> Option<Self> {
        Some(match kind {
            "date" => When::Date,
            "month" => When::Month,
            "week" => When::Week,
            "time" => When::Time,
            "datetime-local" => When::Both,
            _ => return None,
        })
    }

    pub fn has_calendar(self) -> bool {
        self != When::Time
    }

    pub fn has_clock(self) -> bool {
        matches!(self, When::Time | When::Both)
    }

    /// Quanto vale um passo, e de quantos em quantos se anda se ninguém disser.
    fn step(self) -> (f64, f64) {
        match self {
            When::Date => (DAY, 1.0),
            When::Month => (1.0, 1.0),
            When::Week => (7.0 * DAY, 1.0),
            When::Time | When::Both => (1000.0, 60.0),
        }
    }
}

impl Unit {
    /// O menor e o maior, e quantos algarismos se escrevem.
    fn range(self) -> (u32, u32, usize) {
        match self {
            Unit::Year => (1, 9999, 4),
            Unit::Month => (1, 12, 2),
            Unit::Day => (1, 31, 2),
            Unit::Week => (1, 53, 2),
            Unit::Hour => (0, 23, 2),
            Unit::Minute | Unit::Second => (0, 59, 2),
        }
    }

    fn blank(self) -> &'static str {
        match self {
            Unit::Year => "aaaa",
            Unit::Month => "mm",
            Unit::Day => "dd",
            _ => "--",
        }
    }
}

impl Moment {
    pub fn get(&self, unit: Unit) -> Option<u32> {
        self.parts[unit as usize]
    }

    pub fn set(&mut self, unit: Unit, value: Option<u32>) {
        self.parts[unit as usize] = value;
    }

    /// Lê o que as páginas escrevem: `2026-12-26`, `2026-W52`, `10:30`, `2026-12-26T10:30`.
    pub fn read(when: When, text: &str) -> Option<Self> {
        let mut out = Moment::default();
        let mut number = |unit: Unit, text: &str| {
            let (least, most, size) = unit.range();
            let is_whole = (text.len() == size || unit == Unit::Year && text.len() > size) && text.bytes().all(|byte| byte.is_ascii_digit());
            let value = text.parse().ok().filter(|value| is_whole && (least..=most).contains(value))?;
            out.set(unit, Some(value));
            Some(value)
        };
        let (day, time) = match when {
            When::Both => text.split_once(['T', ' '])?,
            When::Time => ("", text),
            _ => (text, ""),
        };
        if when.has_calendar() {
            let (year, rest) = day.split_once('-')?;
            let year = i64::from(number(Unit::Year, year)?);
            match when {
                When::Week => _ = number(Unit::Week, rest.strip_prefix('W')?).filter(|week| *week <= week_count(year))?,
                When::Month => _ = number(Unit::Month, rest)?,
                _ => {
                    let (month, day) = rest.split_once('-')?;
                    let month = number(Unit::Month, month)?;
                    number(Unit::Day, day).filter(|day| *day <= month_length(year, month))?;
                }
            }
        }
        if when.has_clock() {
            let (hour, rest) = time.split_once(':')?;
            number(Unit::Hour, hour)?;
            let (minute, second) = rest.split_once(':').map_or((rest, None), |(minute, second)| (minute, Some(second)));
            number(Unit::Minute, minute)?;
            if let Some(second) = second {
                // Os milésimos não se mostram.
                number(Unit::Second, second.split('.').next()?)?;
            }
        }
        Some(out)
    }

    /// Como vai para a página. Nada se ainda falta alguma coisa, ou se esse dia não existe.
    pub fn write(&self, when: When) -> String {
        let whole = || {
            let mut out = String::new();
            if when.has_calendar() {
                let year = self.get(Unit::Year)?;
                out = match when {
                    When::Week => format!("{year:04}-W{:02}", self.get(Unit::Week)?),
                    When::Month => format!("{year:04}-{:02}", self.get(Unit::Month)?),
                    _ => format!("{year:04}-{:02}-{:02}", self.get(Unit::Month)?, self.get(Unit::Day)?),
                };
            }
            if when.has_clock() {
                let start = if when == When::Both { "T" } else { "" };
                out.push_str(&format!("{start}{:02}:{:02}", self.get(Unit::Hour)?, self.get(Unit::Minute)?));
                if let Some(second) = self.get(Unit::Second).filter(|second| *second > 0) {
                    out.push_str(&format!(":{second:02}"));
                }
            }
            Some(out)
        };
        whole().filter(|text| Self::read(when, text).is_some()).unwrap_or_default()
    }

    /// Como se mostra a quem está a olhar: cada bocado, e de que parte é.
    pub fn show(&self, when: When, has_seconds: bool) -> Vec<(String, Option<Unit>)> {
        let mut out: Vec<(String, Option<Unit>)> = Vec::new();
        let sign = |out: &mut Vec<_>, text: &str| out.push((text.to_string(), None));
        let part = |out: &mut Vec<_>, unit: Unit| {
            let text = self.get(unit).map_or(unit.blank().to_string(), |value| format!("{value:0size$}", size = unit.range().2));
            out.push((text, Some(unit)));
        };
        match when {
            When::Week => {
                sign(&mut out, "Semana ");
                part(&mut out, Unit::Week);
                sign(&mut out, ", ");
                part(&mut out, Unit::Year);
            }
            When::Time => {}
            _ => {
                if when != When::Month {
                    part(&mut out, Unit::Day);
                    sign(&mut out, "/");
                }
                part(&mut out, Unit::Month);
                sign(&mut out, "/");
                part(&mut out, Unit::Year);
            }
        }
        if when == When::Both {
            sign(&mut out, ", ");
        }
        if when.has_clock() {
            part(&mut out, Unit::Hour);
            sign(&mut out, ":");
            part(&mut out, Unit::Minute);
            if has_seconds {
                sign(&mut out, ":");
                part(&mut out, Unit::Second);
            }
        }
        out
    }

    /// As partes que se podem escrever, da esquerda para a direita.
    pub fn units(when: When, has_seconds: bool) -> Vec<Unit> {
        Moment::default().show(when, has_seconds).into_iter().filter_map(|(_, unit)| unit).collect()
    }

    /// O número com que se fazem contas, igual ao do `valueAsNumber`.
    pub fn count(&self, when: When) -> Option<f64> {
        let year = || self.get(Unit::Year).map(i64::from);
        let day = match when {
            When::Time => 0.0,
            When::Month => return Some(((year()? - 1970) * 12 + i64::from(self.get(Unit::Month)?) - 1) as f64),
            When::Week => week_start(year()?, self.get(Unit::Week)?) as f64,
            _ => days(year()?, self.get(Unit::Month)?, self.get(Unit::Day)?) as f64,
        };
        let clock = if when.has_clock() { (self.get(Unit::Hour)? * 3600 + self.get(Unit::Minute)? * 60 + self.get(Unit::Second).unwrap_or(0)) * 1000 } else { 0 };
        Some(day * DAY + f64::from(clock))
    }

    pub fn from_count(when: When, count: f64) -> Option<Self> {
        let mut out = Moment::default();
        if when == When::Month {
            let months = maths::floor(count) as i64;
            out.set(Unit::Year, u32::try_from(months.div_euclid(12) + 1970).ok());
            out.set(Unit::Month, Some(months.rem_euclid(12) as u32 + 1));
            return Some(out);
        }
        let day = maths::floor(count / DAY) as i64;
        let seconds = maths::floor((count - day as f64 * DAY) / 1000.0) as u32;
        if when.has_calendar() {
            out = Self::of_day(when, day)?;
        }
        if when.has_clock() {
            out.set(Unit::Hour, Some(seconds / 3600));
            out.set(Unit::Minute, Some(seconds / 60 % 60));
            out.set(Unit::Second, Some(seconds % 60));
        }
        Some(out)
    }

    /// Só a parte do calendário, a partir de um dia.
    pub fn of_day(when: When, day: i64) -> Option<Self> {
        let mut out = Moment::default();
        let (year, month, date) = date(day);
        if when == When::Week {
            let (year, week) = week(day);
            out.set(Unit::Year, Some(u32::try_from(year).ok()?));
            out.set(Unit::Week, Some(week));
            return Some(out);
        }
        out.set(Unit::Year, Some(u32::try_from(year).ok()?));
        out.set(Unit::Month, Some(month));
        if when != When::Month {
            out.set(Unit::Day, Some(date));
        }
        Some(out)
    }

    /// Sobe ou desce uma parte, e dá a volta no fim. Uma por escrever começa no que é agora.
    pub fn turn(&mut self, unit: Unit, by: i32, now: &Moment) {
        let (least, most, _) = unit.range();
        let next = match self.get(unit) {
            Some(value) => {
                let size = (most - least + 1) as i32;
                ((value - least) as i32 + by).rem_euclid(size) as u32 + least
            }
            None if unit == Unit::Year => now.get(unit).unwrap_or(2000),
            None if by > 0 => least,
            None => most,
        };
        self.set(unit, Some(next));
    }
}

/// Uma data a ser escrita com o teclado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typing {
    pub moment: Moment,
    /// A parte onde se está, a contar da esquerda, e quantos algarismos já lá se escreveram.
    pub at: usize,
    pub count: usize,
}

impl Typing {
    pub fn new(when: When, text: &str) -> Self {
        Self { moment: Moment::read(when, text).unwrap_or_default(), at: 0, count: 0 }
    }

    /// Escreve um algarismo. Quando a parte está cheia passa à seguinte.
    pub fn digit(&mut self, units: &[Unit], digit: u32) {
        let Some(unit) = units.get(self.at).copied() else { return };
        let (_, most, size) = unit.range();
        let old = if self.count == 0 { 0 } else { self.moment.get(unit).unwrap_or(0) };
        let mut value = old * 10 + digit;
        if value > most {
            value = digit;
        }
        self.count += 1;
        self.moment.set(unit, Some(value));
        if self.count >= size || value * 10 > most {
            self.settle(units);
            self.step(units, 1);
        }
    }

    /// Um zero não é um dia nem um mês.
    pub fn settle(&mut self, units: &[Unit]) {
        let Some(unit) = units.get(self.at).copied() else { return };
        let (least, ..) = unit.range();
        self.moment.set(unit, self.moment.get(unit).map(|value| value.max(least)));
        self.count = 0;
    }

    pub fn step(&mut self, units: &[Unit], by: isize) {
        self.count = 0;
        self.at = self.at.saturating_add_signed(by).min(units.len().saturating_sub(1));
    }
}

/// O que um campo de números deixa: o menor, o maior, o passo (nada se for qualquer um) e de
/// onde se contam os passos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub step: Option<f64>,
    pub base: f64,
}

/// Um número como as páginas o escrevem.
pub fn number(text: &str) -> Option<f64> {
    let is_right = text.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'+' | b'e' | b'E')) && !text.starts_with('+') && !text.ends_with('.');
    text.parse::<f64>().ok().filter(|value| is_right && value.is_finite())
}

/// O número que está num campo, seja ele de números ou de datas.
pub fn count(kind: Field, text: &str) -> Option<f64> {
    match kind {
        Field::Moment(when) => Moment::read(when, text)?.count(when),
        _ => number(text.trim()),
    }
}

/// O contrário: como se escreve um número neste campo. `like` são os que decidem as casas.
pub fn text_of(kind: Field, value: f64, like: &[f64]) -> String {
    match kind {
        Field::Moment(when) => Moment::from_count(when, value).map_or(String::new(), |moment| moment.write(when)),
        _ => {
            let places = like.iter().map(|one| one.to_string().split_once('.').map_or(0, |(_, rest)| rest.len())).max().unwrap_or(0);
            let text = format!("{value:.places$}", places = places.min(15));
            if text.trim_start_matches(['-', '0', '.']).is_empty() { String::from("0") } else { trimmed(text) }
        }
    }
}

/// Sem os zeros que sobram depois da vírgula.
fn trimmed(text: String) -> String {
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

pub fn limits(document: &Document, node: usize) -> Limits {
    let element = &document.nodes[node];
    let kind = field(document, node).unwrap_or(Field::Text);
    let read = |name: &str| element.attribute(name).and_then(|text| count(kind, text));
    let (scale, usual) = if let Field::Moment(when) = kind { when.step() } else { (1.0, 1.0) };
    let step = match element.attribute("step").map(str::trim) {
        Some(any) if any.eq_ignore_ascii_case("any") => None,
        step => Some(step.and_then(number).filter(|step| *step > 0.0).unwrap_or(usual) * scale),
    };
    let (mut least, mut most) = (read("min"), read("max"));
    if kind == Field::Range {
        let from = least.unwrap_or(0.0);
        (least, most) = (Some(from), Some(most.unwrap_or(100.0).max(from)));
    }
    let base = least.or_else(|| read("value")).unwrap_or(0.0);
    Limits { least, most, step, base }
}

impl Limits {
    /// O passo certo mais perto, sem sair do que se pode.
    pub fn hold(&self, value: f64) -> f64 {
        let mut value = value;
        if let Some(least) = self.least {
            value = value.max(least);
        }
        if let Some(most) = self.most.filter(|most| self.least.is_none_or(|least| *most >= least)) {
            value = value.min(most);
        }
        let Some(step) = self.step else { return value };
        let near = self.base + maths::floor((value - self.base) / step + 0.5) * step;
        // Pode não haver um passo certo mesmo no fim.
        match self.most {
            Some(most) if near > most + step * 1e-9 => near - step,
            _ => near,
        }
    }

    pub fn is_on_step(&self, value: f64) -> bool {
        let Some(step) = self.step else { return true };
        let steps = (value - self.base) / step;
        let away = steps - maths::floor(steps + 0.5);
        away.abs() < 1e-7
    }

    /// Tantos passos para cima ou para baixo. Um valor fora do passo acerta-se primeiro.
    pub fn moved(&self, value: f64, count: f64) -> f64 {
        let step = self.step.unwrap_or(1.0);
        let aim = if self.is_on_step(value) || self.step.is_none() {
            value + count * step
        } else {
            let steps = (value - self.base) / step;
            let start = if count > 0.0 { maths::floor(steps) } else { -maths::floor(-steps) };
            self.base + (start + count) * step
        };
        // Nunca anda para o lado contrário do que se pediu.
        let held = self.hold(aim);
        if (held - value) * count < 0.0 { value } else { held }
    }

    pub fn text(&self, kind: Field, value: f64) -> String {
        // Sem passo, tantas casas quantas o número tem.
        text_of(kind, value, &[self.step.unwrap_or(value), self.base])
    }
}

/// O valor depois de tantos passos, ou nada se o campo não anda aos passos.
pub fn stepped(document: &Document, values: &Values, node: usize, by: f64) -> Option<String> {
    let kind = field(document, node)?;
    if !matches!(kind, Field::Number | Field::Range | Field::Moment(_)) {
        return None;
    }
    let limits = limits(document, node);
    let now = count(kind, &value(document, values, node).text).unwrap_or(0.0);
    Some(limits.text(kind, limits.moved(now, by)))
}

/// O que se escreveu num campo, já como ele o guarda.
pub fn tidy(document: &Document, node: usize, text: &str) -> String {
    match field(document, node) {
        Some(Field::Number) => Some(text).filter(|text| number(text).is_some()).unwrap_or("").to_string(),
        Some(Field::Range) => {
            let limits = limits(document, node);
            let (least, most) = (limits.least.unwrap_or(0.0), limits.most.unwrap_or(100.0));
            limits.text(Field::Range, limits.hold(number(text.trim()).unwrap_or(least + (most - least) / 2.0)))
        }
        // Também servem as cores com nome.
        Some(Field::Color) => format!("#{:06x}", color(text).or_else(|| Some(values::color(text.trim(), 0)? & 0xff_ffff)).unwrap_or(0)),
        // Fica como foi escrita, se for uma data das que há.
        Some(Field::Moment(when)) => Moment::read(when, text).map_or(String::new(), |_| if when == When::Both { text.replace(' ', "T") } else { text.to_string() }),
        _ => text.to_string(),
    }
}

/// `#rrggbb`.
pub fn color(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#').filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    u32::from_str_radix(digits, 16).ok()
}

/// A que altura do caminho vai uma barra, de zero a um. Nada se ninguém sabe.
pub fn part(document: &Document, values: &Values, node: usize) -> Option<f64> {
    let element = &document.nodes[node];
    let read = |name: &str| element.attribute(name).and_then(|text| number(text.trim()));
    match field(document, node)? {
        Field::Range => {
            let Limits { least, most, .. } = limits(document, node);
            let (least, most) = (least?, most?);
            let now = number(&value(document, values, node).text)?;
            Some(if most > least { (now - least) / (most - least) } else { 0.0 })
        }
        Field::Bar => {
            let most = read("max").filter(|most| *most > 0.0).unwrap_or(1.0);
            read("value").map(|now| (now / most).clamp(0.0, 1.0))
        }
        Field::Gauge => {
            let (least, most, now) = gauge(document, node);
            Some(if most > least { (now - least) / (most - least) } else { 0.0 })
        }
        _ => None,
    }
}

fn gauge(document: &Document, node: usize) -> (f64, f64, f64) {
    let read = |name: &str| document.nodes[node].attribute(name).and_then(|text| number(text.trim()));
    let least = read("min").unwrap_or(0.0);
    let most = read("max").unwrap_or(1.0).max(least);
    (least, most, read("value").unwrap_or(0.0).clamp(least, most))
}

/// Se um `<meter>` está bem (0), assim-assim (1) ou mal (2).
pub fn mood(document: &Document, node: usize) -> u8 {
    let read = |name: &str| document.nodes[node].attribute(name).and_then(|text| number(text.trim()));
    let (least, most, now) = gauge(document, node);
    let low = read("low").unwrap_or(least).clamp(least, most);
    let high = read("high").unwrap_or(most).clamp(low, most);
    let best = read("optimum").unwrap_or((least + most) / 2.0).clamp(least, most);
    let zone = |value: f64| if value < low { 0 } else if value > high { 2 } else { 1i32 };
    match zone(best) {
        // Se o melhor é estar no meio, sair de lá é só assim-assim.
        1 => u8::from(zone(now) != 1),
        best => (zone(now) - best).unsigned_abs() as u8,
    }
}

/// Se o que está num campo é o que a página pede, até onde se sabe sem lhe correr os programas.
pub fn is_right(document: &Document, values: &Values, node: usize) -> bool {
    let element = &document.nodes[node];
    let Some(kind) = field(document, node) else { return true };
    if matches!(kind, Field::Hidden | Field::Submit | Field::Button | Field::Bar | Field::Gauge) || document.is_disabled(node) {
        return true;
    }
    let now = value(document, values, node);
    let is_blank = match kind {
        Field::Check => !now.on,
        Field::Radio => {
            let of = |node: usize| (document.form(node), document.nodes[node].attribute("name"));
            !document.inside(0).into_iter().any(|other| field(document, other) == Some(Field::Radio) && of(other) == of(node) && value(document, values, other).on)
        }
        _ => now.text.is_empty(),
    };
    if is_blank {
        return element.attribute("required").is_none();
    }
    let length = now.text.chars().count();
    let size = |name: &str| element.attribute(name).and_then(|text| text.trim().parse::<usize>().ok());
    match kind {
        Field::Number | Field::Range | Field::Moment(_) => {
            let limits = limits(document, node);
            let Some(now) = count(kind, &now.text) else { return false };
            is_within(&limits, now) && limits.is_on_step(now)
        }
        Field::Text => {
            let is_kind = match &element.attribute("type").unwrap_or("").to_ascii_lowercase()[..] {
                "email" => now.text.split_once('@').is_some_and(|(name, place)| !name.is_empty() && !place.is_empty() && !place.contains('@') && !now.text.contains(' ')),
                "url" => now.text.split_once(':').is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())),
                _ => true,
            };
            is_kind && size("minlength").is_none_or(|least| length >= least)
        }
        Field::Secret | Field::Area => size("minlength").is_none_or(|least| length >= least),
        _ => true,
    }
}

fn is_within(limits: &Limits, now: f64) -> bool {
    limits.least.is_none_or(|least| now >= least) && limits.most.is_none_or(|most| now <= most)
}

/// Se um número ou uma data está entre o menor e o maior que a página aceita.
pub fn is_in_range(document: &Document, values: &Values, node: usize) -> Option<bool> {
    let kind = field(document, node).filter(|kind| matches!(kind, Field::Number | Field::Range | Field::Moment(_)))?;
    let limits = limits(document, node);
    // Sem limites não há dentro nem fora.
    limits.least.or(limits.most)?;
    Some(count(kind, &value(document, values, node).text).is_none_or(|now| is_within(&limits, now)))
}

/// Parte um texto em linhas que cabem: de que letra a que letra (em bytes) vai cada uma. As
/// palavras não se partem, a não ser que uma só não caiba.
pub fn rows(text: &str, room: f32, wraps: bool, width: &dyn Fn(&str) -> f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let mut from = start;
        // Não vale a pena medir o que de certeza já não cabe.
        let most = (room / 2.0).max(8.0) as usize;
        while wraps && from < end {
            let probe = text[from..end].char_indices().nth(most).map_or(end, |(at, _)| from + at);
            if probe == end && width(&text[from..end]) <= room {
                break;
            }
            // O maior bocado que cabe, à procura pelo meio.
            let ends: Vec<usize> = text[from..probe].char_indices().skip(1).map(|(at, _)| from + at).chain([probe]).collect();
            let fits = ends.partition_point(|at| width(&text[from..*at]) <= room);
            let most = ends[fits.max(1) - 1];
            // Um espaço que já não cabe fica no fim da linha, e não se vê.
            let next = text[most..].chars().next();
            let cut = match text[from..most].rfind(' ') {
                _ if next == Some(' ') => most + 1,
                Some(space) => from + space + 1,
                None => most,
            };
            out.push((from, cut));
            from = cut;
        }
        out.push((from, end));
        start = end + 1;
    }
    out
}

/// Em que linha está o cursor, que se conta em bytes.
pub fn row_of(rows: &[(usize, usize)], cursor: usize) -> usize {
    rows.iter().rposition(|(from, _)| *from <= cursor).unwrap_or(0)
}

/// A cor (0 a 360), a força (0 a 1) e a luz (0 a 1) de uma cor.
pub fn to_wheel(color: u32) -> (f32, f32, f32) {
    let [red, green, blue] = [16, 8, 0].map(|shift| (color >> shift & 255) as f32 / 255.0);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let gap = most - least;
    let hue = if gap <= 0.0 {
        0.0
    } else if most == red {
        60.0 * ((green - blue) / gap)
    } else if most == green {
        60.0 * ((blue - red) / gap + 2.0)
    } else {
        60.0 * ((red - green) / gap + 4.0)
    };
    (if hue < 0.0 { hue + 360.0 } else { hue }, if most > 0.0 { gap / most } else { 0.0 }, most)
}

pub fn from_wheel((hue, force, light): (f32, f32, f32)) -> u32 {
    let channel = |turn: f32| {
        let at = (turn + hue / 60.0) % 6.0;
        let away = at.min(4.0 - at).clamp(0.0, 1.0);
        ((light - light * force * away) * 255.0 + 0.5) as u32
    };
    channel(5.0) << 16 | channel(3.0) << 8 | channel(1.0)
}
