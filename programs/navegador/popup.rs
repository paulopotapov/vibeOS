//! Os balões que se abrem por cima da página para escolher uma opção, um dia, uma hora ou uma cor.

use super::css::dots;
use super::fields::{self, Limits, Moment, Unit, When, MONTHS};
use super::forms::CHOSEN;
use super::page::{Area, Dress, Row};
use super::*;

const PAPER: u32 = 0xffffff;
const INK: u32 = 0x23262f;
const SOFT: u32 = 0x8b91a7;
const FAINT: u32 = 0xc3c8d6;
const LINE: u32 = 0xe3e6ee;
/// O tamanho de um dia no calendário, da barra de cima, dos nomes dos dias e da de baixo.
const CELL: (i32, i32) = (34, 28);
const HEAD: i32 = 38;
const NAMES: i32 = 22;
const FOOT: i32 = 34;
const PAD: i32 = 8;
/// Uma coluna de horas ou de minutos.
const COLUMN: i32 = 52;
const HOUR: i32 = 28;
const HOURS_SHOWN: i32 = 8;
/// O quadrado das cores e a barra ao lado.
const SQUARE: (i32, i32) = (200, 140);
const STRIP: i32 = 18;
/// Quantas opções se veem de uma vez.
const MAX_ROWS: usize = 12;

/// O balão que está aberto.
pub struct Popup {
    /// O campo de que é, e onde está na janela.
    pub node: usize,
    pub area: Area,
    kind: Kind,
}

enum Kind {
    List {
        rows: Vec<Row>,
        /// O valor que cada linha põe no campo.
        values: Vec<String>,
        at: Option<usize>,
        skip: usize,
        step: i32,
        /// São só ideias para um campo onde se escreve.
        is_hint: bool,
    },
    Moment(Dial),
    Colors { wheel: (f32, f32, f32), grip: Option<Grip>, hex: String },
}

struct Dial {
    when: When,
    moment: Moment,
    limits: Limits,
    /// O mês que se está a ver, e se em vez dos dias se veem os meses do ano.
    year: i64,
    month: u32,
    shows_months: bool,
    /// Hoje, e as horas que são.
    now: Moment,
    today: i64,
    /// A primeira hora e o primeiro minuto que se veem.
    skips: [i32; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Square,
    Strip,
}

/// O que aconteceu com um clique ou uma tecla num balão.
pub enum Outcome {
    Nothing,
    /// O campo fica com isto, e o balão continua aberto ou não.
    Pick(String, bool),
    /// Só mudou o que se vê nele.
    Draw,
    Close,
}

fn has(area: Area, x: i32, y: i32) -> bool {
    area.has(x, y)
}

impl Dial {
    fn new(when: When, text: &str, limits: Limits, seconds: u64) -> Self {
        let today = (seconds / 86_400) as i64;
        let count = if when == When::Month { 0.0 } else { seconds as f64 * 1000.0 };
        let mut now = Moment::from_count(if when == When::Time { When::Time } else { When::Both }, count).unwrap_or_default();
        now.set(Unit::Second, None);
        let mut dial = Dial { when, moment: Moment::default(), limits, year: 0, month: 1, shows_months: when == When::Month, now, today, skips: [0; 2] };
        dial.follow(text);
        dial
    }

    /// Passa a mostrar o que o campo tem.
    fn follow(&mut self, text: &str) {
        self.moment = Moment::read(self.when, text).unwrap_or_default();
        let near = |value: Option<f64>| value.filter(|_| self.when != When::Month);
        // Sem nada escolhido, começa-se em hoje, ou no dia mais perto que se pode escolher.
        let day = match self.when {
            When::Week => self.moment.count(When::Week).map(|count| (count / 86_400_000.0) as i64 + 3),
            When::Date | When::Both => self.moment.get(Unit::Year).zip(self.moment.get(Unit::Month)).zip(self.moment.get(Unit::Day)).map(|((year, month), day)| fields::days(year.into(), month, day)),
            When::Month => self.moment.get(Unit::Year).zip(self.moment.get(Unit::Month)).map(|(year, month)| fields::days(year.into(), month, 1)),
            When::Time => None,
        };
        let held = |day: i64| {
            let day = near(self.limits.least).map_or(day, |least| day.max((least / 86_400_000.0) as i64));
            near(self.limits.most).map_or(day, |most| day.min((most / 86_400_000.0) as i64))
        };
        let (year, month, _) = fields::date(day.unwrap_or_else(|| if self.when.has_calendar() { held(self.today) } else { self.today }));
        (self.year, self.month) = (year, month);
        let hour = self.moment.get(Unit::Hour).or(self.now.get(Unit::Hour)).unwrap_or(0) as i32;
        let minute = self.moment.get(Unit::Minute).unwrap_or(0) as i32;
        self.skips = [(hour - 3).clamp(0, 24 - HOURS_SHOWN), (minute - 3).clamp(0, 60 - HOURS_SHOWN)];
    }

    fn size(&self) -> (i32, i32) {
        let calendar = if self.when.has_calendar() { 7 * CELL.0 } else { 0 };
        let clock = if self.when.has_clock() { 2 * COLUMN + if calendar > 0 { PAD } else { 0 } } else { 0 };
        let tall = if self.when.has_calendar() { HEAD + NAMES + 6 * CELL.1 } else { HOURS_SHOWN * HOUR + PAD };
        (calendar + clock + 2 * PAD, tall + FOOT)
    }

    /// O primeiro dia que se vê: a segunda-feira antes do dia 1.
    fn first(&self) -> i64 {
        let start = fields::days(self.year, self.month, 1);
        start - fields::weekday(start)
    }

    fn allows(&self, moment: &Moment) -> bool {
        let of_day = |limit: f64| if self.when == When::Both { maths::floor(limit / 86_400_000.0) * 86_400_000.0 } else { limit };
        let when = if self.when == When::Both { When::Date } else { self.when };
        let Some(count) = moment.count(when) else { return false };
        self.limits.least.is_none_or(|least| count >= of_day(least)) && self.limits.most.is_none_or(|most| count <= most)
    }

    fn turn(&mut self, by: i64) {
        if self.shows_months {
            self.year += by;
        } else {
            let months = self.year * 12 + i64::from(self.month) - 1 + by;
            (self.year, self.month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
        }
        self.year = self.year.clamp(1, 9999);
    }

    /// Junta um dia ou uma hora ao que já lá está.
    fn choose(&mut self, moment: Moment) -> Outcome {
        for unit in [Unit::Year, Unit::Month, Unit::Day, Unit::Week, Unit::Hour, Unit::Minute] {
            if let Some(value) = moment.get(unit) {
                self.moment.set(unit, Some(value));
            }
        }
        // Escolhida uma metade, a outra não pode ficar por dizer.
        if self.when.has_clock() {
            let usual = if moment.get(Unit::Minute).is_some() { self.now.get(Unit::Hour) } else { Some(self.now.get(Unit::Hour).unwrap_or(0)) };
            self.moment.set(Unit::Hour, self.moment.get(Unit::Hour).or(usual));
            self.moment.set(Unit::Minute, self.moment.get(Unit::Minute).or(Some(0)));
        }
        if self.when == When::Both && self.moment.get(Unit::Day).is_none() {
            for unit in [Unit::Year, Unit::Month, Unit::Day] {
                self.moment.set(unit, self.now.get(unit));
            }
        }
        Outcome::Pick(self.moment.write(self.when), self.when.has_clock())
    }

    /// As setas andam pelos dias do calendário, ou pelos meses se forem eles que se veem.
    fn walk(&mut self, key: Key) -> Option<Outcome> {
        if !self.when.has_calendar() {
            return None;
        }
        let (row, sheet) = if self.when == When::Month { (3, 12) } else { (7, 0) };
        let (days, months) = match key {
            Key::Left => (-1, 0),
            Key::Right => (1, 0),
            Key::Up => (-row, 0),
            Key::Down => (row, 0),
            Key::PageUp => (-sheet, -1),
            Key::PageDown => (sheet, 1),
            _ => return None,
        };
        let get = |unit: Unit| self.moment.get(unit);
        let old = match self.when {
            When::Month => get(Unit::Year).zip(get(Unit::Month)).map(|(year, month)| (i64::from(year), month, 1)),
            When::Week => self.moment.count(When::Week).map(|count| fields::date((count / 86_400_000.0) as i64)),
            _ => get(Unit::Year).zip(get(Unit::Month)).zip(get(Unit::Day)).map(|((year, month), day)| (i64::from(year), month, day)),
        };
        let next = match old {
            // Sem nada escolhido, começa-se em hoje.
            None => self.today,
            Some((year, month, day)) => {
                let months = year * 12 + i64::from(month) - 1 + if self.when == When::Month { days } else { months };
                let (year, month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
                let days = if self.when == When::Month { 0 } else if self.when == When::Week { days.signum() * 7 } else { days };
                fields::days(year, month, day.min(fields::month_length(year, month))) + days
            }
        };
        let moment = Moment::of_day(self.when, next).filter(|moment| self.allows(moment));
        Some(match moment.map(|moment| self.choose(moment)) {
            Some(Outcome::Pick(text, _)) => Outcome::Pick(text, true),
            _ => Outcome::Draw,
        })
    }

    /// Agora mesmo, ou hoje, arredondado ao que o campo tem.
    fn now(&mut self) -> Outcome {
        let mut now = if self.when.has_calendar() { Moment::of_day(self.when, self.today).unwrap_or_default() } else { Moment::default() };
        if self.when.has_clock() {
            now.set(Unit::Hour, self.now.get(Unit::Hour));
            now.set(Unit::Minute, self.now.get(Unit::Minute));
        }
        self.moment = now;
        Outcome::Pick(now.write(self.when), false)
    }

    /// Onde começam as horas, a contar do canto do balão.
    fn clock_at(&self) -> i32 {
        if self.when.has_calendar() { PAD + 7 * CELL.0 + PAD } else { PAD }
    }

    fn press(&mut self, x: i32, y: i32, (w, h): (i32, i32)) -> Outcome {
        if y >= h - FOOT {
            return if x < w / 2 { self.now() } else { Outcome::Pick(String::new(), false) };
        }
        if self.when.has_clock() && x >= self.clock_at() {
            let column = ((x - self.clock_at()) / COLUMN).clamp(0, 1) as usize;
            let value = self.skips[column] + (y - PAD) / HOUR;
            if y < PAD || value >= [24, 60][column] {
                return Outcome::Nothing;
            }
            let mut moment = Moment::default();
            moment.set([Unit::Hour, Unit::Minute][column], Some(value as u32));
            return self.choose(moment);
        }
        if !self.when.has_calendar() {
            return Outcome::Nothing;
        }
        if y < HEAD {
            match x {
                _ if x < PAD + 34 => self.turn(-1),
                _ if x >= PAD + 7 * CELL.0 - 34 => self.turn(1),
                _ if self.when != When::Month => self.shows_months ^= true,
                _ => return Outcome::Nothing,
            }
            return Outcome::Draw;
        }
        if self.shows_months {
            let Some(month) = month_at(x, y) else { return Outcome::Nothing };
            if self.when == When::Month {
                let mut moment = Moment::default();
                moment.set(Unit::Year, u32::try_from(self.year).ok());
                moment.set(Unit::Month, Some(month));
                return if self.allows(&moment) { self.choose(moment) } else { Outcome::Nothing };
            }
            (self.month, self.shows_months) = (month, false);
            return Outcome::Draw;
        }
        let (column, row) = ((x - PAD) / CELL.0, (y - HEAD - NAMES).div_euclid(CELL.1));
        if x < PAD || !(0..7).contains(&column) || !(0..6).contains(&row) {
            return Outcome::Nothing;
        }
        let day = self.first() + i64::from(row * 7 + column);
        match Moment::of_day(self.when, day).filter(|moment| self.allows(moment)) {
            Some(moment) => self.choose(moment),
            None => Outcome::Nothing,
        }
    }

    fn draw(&self, window: &Window, Area { x, y, w, h }: Area, pointer: (i32, i32)) {
        let is_over = |area: Area| has(area, pointer.0, pointer.1);
        let centered = |area: Area, text: &str, color: u32, bold: bool| {
            let wide = text.chars().count() as i32 * 7;
            window.styled(area.x + (area.w - wide) / 2, area.y + (area.h - 14) / 2 - 1, 14, color, bold, text);
        };
        if self.when.has_calendar() {
            let wide = 7 * CELL.0;
            for (x, sign) in [(x + PAD, "<"), (x + PAD + wide - 30, ">")] {
                let area = Area { x, y: y + 6, w: 30, h: 26 };
                window.rounded(area.x, area.y, area.w, area.h, if is_over(area) { CHOSEN } else { 0xf1f2f7 });
                centered(area, sign, INK, true);
            }
            let title = if self.shows_months { self.year.to_string() } else { format!("{} {}", MONTHS[self.month as usize - 1], self.year) };
            centered(Area { x: x + PAD, y: y + 6, w: wide, h: 26 }, &title, INK, true);
        }
        if self.when.has_calendar() && self.shows_months {
            for (at, name) in MONTHS.iter().enumerate() {
                let area = month_area(at as i32, x, y);
                let mut moment = Moment::default();
                moment.set(Unit::Year, u32::try_from(self.year).ok());
                moment.set(Unit::Month, Some(at as u32 + 1));
                let is_on = self.moment.get(Unit::Month) == Some(at as u32 + 1) && self.moment.get(Unit::Year).map(i64::from) == Some(self.year);
                let is_free = self.when != When::Month || self.allows(&moment);
                if is_on || is_free && is_over(area) {
                    window.rounded(area.x + 2, area.y + 2, area.w - 4, area.h - 4, if is_on { ACCENT } else { CHOSEN });
                }
                centered(area, &name[..name.char_indices().nth(3).map_or(name.len(), |(at, _)| at)], if is_on { PAPER } else if is_free { INK } else { FAINT }, false);
            }
        } else if self.when.has_calendar() {
            for (at, name) in ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"].iter().enumerate() {
                let area = Area { x: x + PAD + at as i32 * CELL.0, y: y + HEAD, w: CELL.0, h: NAMES };
                window.styled(area.x + (area.w - 18) / 2, area.y + 4, 12, SOFT, false, name);
            }
            let chosen = Moment::read(self.when, &self.moment.write(self.when));
            for at in 0..42 {
                let day = self.first() + i64::from(at);
                let (_, month, date) = fields::date(day);
                let area = Area { x: x + PAD + at % 7 * CELL.0, y: y + HEAD + NAMES + at / 7 * CELL.1, w: CELL.0, h: CELL.1 };
                let Some(moment) = Moment::of_day(self.when, day) else { continue };
                let same = |unit: Unit| moment.get(unit) == self.moment.get(unit);
                let is_on = if self.when == When::Week { chosen.is_some() && same(Unit::Week) && same(Unit::Year) } else { same(Unit::Day) && same(Unit::Month) && same(Unit::Year) };
                let is_free = self.allows(&moment);
                // Numa semana, escolhe-se a linha toda.
                let is_near = if self.when == When::Week { is_over(Area { x: x + PAD, w: 7 * CELL.0, ..area }) } else { is_over(area) };
                if is_on || is_near && is_free {
                    window.rounded(area.x + 2, area.y + 1, area.w - 4, area.h - 2, if is_on { ACCENT } else { CHOSEN });
                }
                if day == self.today {
                    window.panel((area.x + 2, area.y + 1), (area.w - 4, area.h - 2), (8, 0), 1, 0xff00_0000 | ACCENT, None);
                }
                centered(area, &date.to_string(), if is_on { PAPER } else if !is_free || month != self.month { FAINT } else { INK }, day == self.today);
            }
        }
        if self.when.has_clock() {
            if self.when.has_calendar() {
                window.fill(x + self.clock_at() - PAD / 2, y + PAD, 1, h - FOOT - PAD, LINE);
            }
            for (column, unit) in [Unit::Hour, Unit::Minute].into_iter().enumerate() {
                for row in 0..(h - FOOT - PAD) / HOUR {
                    let value = self.skips[column] + row;
                    if value >= [24, 60][column] {
                        break;
                    }
                    let area = Area { x: x + self.clock_at() + column as i32 * COLUMN, y: y + PAD + row * HOUR, w: COLUMN, h: HOUR };
                    let is_on = self.moment.get(unit) == Some(value as u32);
                    if is_on || is_over(area) {
                        window.rounded(area.x + 3, area.y + 1, area.w - 6, area.h - 2, if is_on { ACCENT } else { CHOSEN });
                    }
                    centered(area, &format!("{value:02}"), if is_on { PAPER } else { INK }, false);
                }
            }
        }
        window.fill(x + 1, y + h - FOOT, w - 2, 1, LINE);
        let names = [if self.when.has_calendar() && !self.when.has_clock() { "Hoje" } else { "Agora" }, "Limpar"];
        for (at, name) in names.iter().enumerate() {
            let wide = name.len() as i32 * 7 + 16;
            let area = Area { x: if at == 0 { x + PAD } else { x + w - PAD - wide }, y: y + h - FOOT + 4, w: wide, h: FOOT - 8 };
            if is_over(area) {
                window.rounded(area.x, area.y, area.w, area.h, CHOSEN);
            }
            centered(area, name, 0x4a3fd0, true);
        }
    }
}

/// O sítio de um mês, quando se veem os doze.
fn month_area(at: i32, x: i32, y: i32) -> Area {
    let (w, h) = (7 * CELL.0 / 3, (NAMES + 6 * CELL.1) / 4);
    Area { x: x + PAD + at % 3 * w, y: y + HEAD + at / 3 * h, w, h }
}

fn month_at(x: i32, y: i32) -> Option<u32> {
    (0..12).find(|at| has(month_area(*at, 0, 0), x, y)).map(|at| at as u32 + 1)
}

impl Popup {
    /// Põe um balão deste tamanho ao pé do campo: por baixo ou, se não couber, por cima.
    fn place((w, h): (i32, i32), field: Area, window: &Window) -> Area {
        let below = field.y + field.h + 2;
        let room = window.height - 4;
        let y = if below + h <= room || field.y - h - 2 < BAR { below.min(room - h).max(BAR + 2) } else { field.y - h - 2 };
        Area { x: field.x.min(window.width - SCROLL - w - 2).max(2), y, w: w.min(window.width - 4), h }
    }

    pub fn list(node: usize, field: Area, dress: &Dress, rows: Vec<Row>, values: Vec<String>, at: Option<usize>, is_hint: bool, window: &Window) -> Self {
        let step = dots(dress.line).max(dress.size) + 8;
        let longest = rows.iter().map(|row| dots(dress.set.width(&row.label)) + if row.is_inner { 14 } else { 0 }).max().unwrap_or(0);
        let shown = rows.len().min(MAX_ROWS).min(((window.height - BAR - 16) / step).max(1) as usize);
        let bar = if rows.len() > shown { 10 } else { 0 };
        let area = Self::place(((longest + 24 + bar).max(field.w), shown as i32 * step + 8), field, window);
        let skip = at.map_or(0, |at| at.saturating_sub(shown / 2)).min(rows.len() - shown);
        Popup { node, area, kind: Kind::List { rows, values, at, skip, step, is_hint } }
    }

    pub fn moment(node: usize, field: Area, when: When, text: &str, limits: Limits, window: &Window) -> Self {
        let dial = Dial::new(when, text, limits, system::local(system::date()));
        Popup { node, area: Self::place(dial.size(), field, window), kind: Kind::Moment(dial) }
    }

    pub fn colors(node: usize, field: Area, text: &str, window: &Window) -> Self {
        let wheel = fields::to_wheel(fields::color(text).unwrap_or(0));
        let size = (SQUARE.0 + STRIP + 3 * PAD, SQUARE.1 + 3 * PAD + 26);
        Popup { node, area: Self::place(size, field, window), kind: Kind::Colors { wheel, grip: None, hex: String::new() } }
    }

    /// O campo mudou por outro lado.
    pub fn follow(&mut self, text: &str) {
        match &mut self.kind {
            Kind::Moment(dial) if dial.moment.write(dial.when) != text => dial.follow(text),
            Kind::Colors { wheel, .. } if fields::color(text) != Some(fields::from_wheel(*wheel)) => *wheel = fields::to_wheel(fields::color(text).unwrap_or(0)),
            _ => {}
        }
    }

    pub fn is_hint(&self) -> bool {
        matches!(self.kind, Kind::List { is_hint: true, .. })
    }

    pub fn is_colors(&self) -> bool {
        matches!(self.kind, Kind::Colors { .. })
    }

    pub fn is_held(&self) -> bool {
        matches!(self.kind, Kind::Colors { grip: Some(_), .. })
    }

    pub fn has(&self, x: i32, y: i32) -> bool {
        has(self.area, x, y)
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let Kind::List { rows, skip, step, .. } = &self.kind else { return None };
        let at = *skip + usize::try_from((y - self.area.y - 4).div_euclid(*step)).ok()?;
        (at < rows.len() && y < self.area.y + self.area.h - 4).then_some(at)
    }

    pub fn press(&mut self, x: i32, y: i32) -> Outcome {
        let row = self.row_at(y);
        let area = self.area;
        match &mut self.kind {
            Kind::List { rows, values, .. } => match row.filter(|at| !rows[*at].is_off) {
                Some(at) => Outcome::Pick(values[at].clone(), false),
                None => Outcome::Nothing,
            },
            Kind::Moment(dial) => dial.press(x - area.x, y - area.y, (area.w, area.h)),
            Kind::Colors { grip, .. } => {
                let (x, y) = (x - area.x, y - area.y);
                *grip = match (x, y) {
                    _ if y > PAD + SQUARE.1 + PAD / 2 => None,
                    _ if x < PAD + SQUARE.0 + PAD / 2 => Some(Grip::Square),
                    _ => Some(Grip::Strip),
                };
                self.drag(x + area.x, y + area.y)
            }
        }
    }

    pub fn drag(&mut self, x: i32, y: i32) -> Outcome {
        let area = self.area;
        let Kind::Colors { wheel, grip: Some(grip), hex } = &mut self.kind else { return Outcome::Nothing };
        let part = |at: i32, size: i32| at.clamp(0, size - 1) as f32 / (size - 1) as f32;
        match grip {
            Grip::Square => (wheel.1, wheel.2) = (part(x - area.x - PAD, SQUARE.0), 1.0 - part(y - area.y - PAD, SQUARE.1)),
            Grip::Strip => wheel.0 = part(y - area.y - PAD, SQUARE.1) * 359.9,
        }
        hex.clear();
        Outcome::Pick(format!("#{:06x}", fields::from_wheel(*wheel)), true)
    }

    pub fn release(&mut self) {
        if let Kind::Colors { grip, .. } = &mut self.kind {
            *grip = None;
        }
    }

    /// O rato passa por cima: numa lista, a linha de baixo dele fica marcada.
    pub fn point(&mut self, y: i32) {
        let row = self.row_at(y);
        if let (Kind::List { rows, at, .. }, Some(row)) = (&mut self.kind, row) {
            if !rows[row].is_off {
                *at = Some(row);
            }
        }
    }

    pub fn wheel(&mut self, x: i32, by: i32) {
        let area = self.area;
        match &mut self.kind {
            Kind::List { rows, skip, step, .. } => {
                let shown = ((area.h - 8) / *step) as usize;
                *skip = skip.saturating_add_signed(-by as isize * 2).min(rows.len().saturating_sub(shown));
            }
            Kind::Moment(dial) if dial.when.has_clock() && x - area.x >= dial.clock_at() => {
                let column = ((x - area.x - dial.clock_at()) / COLUMN).clamp(0, 1) as usize;
                let shown = (area.h - FOOT - PAD) / HOUR;
                dial.skips[column] = (dial.skips[column] - by * 3).clamp(0, [24, 60][column] - shown);
            }
            Kind::Moment(dial) => dial.turn(i64::from(-by.signum())),
            Kind::Colors { .. } => {}
        }
    }

    /// Uma tecla. Nada se ela não for para o balão.
    pub fn key(&mut self, key: Key) -> Option<Outcome> {
        if key == Key::Escape {
            return Some(Outcome::Close);
        }
        let area = self.area;
        match &mut self.kind {
            Kind::List { rows, values, at, skip, step, is_hint } => {
                let shown = ((area.h - 8) / *step).max(1) as usize;
                let next = |from: usize, by: isize| {
                    let mut row = from;
                    loop {
                        row = row.checked_add_signed(by).filter(|row| *row < rows.len())?;
                        if !rows[row].is_off {
                            return Some(row);
                        }
                    }
                };
                let old = *at;
                *at = match key {
                    Key::Enter | Key::Tab if at.is_some() && !(*is_hint && key == Key::Tab) => return Some(at.map_or(Outcome::Close, |at| Outcome::Pick(values[at].clone(), false))),
                    Key::Char(' ') if !*is_hint => return Some(at.map_or(Outcome::Close, |at| Outcome::Pick(values[at].clone(), false))),
                    Key::Down => at.map_or_else(|| next(usize::MAX, 1).or_else(|| (0..rows.len()).find(|row| !rows[*row].is_off)), |at| next(at, 1)).or(old),
                    Key::Up => at.and_then(|at| next(at, -1)).or(old),
                    Key::PageDown => (at.unwrap_or(0) + shown..rows.len()).find(|row| !rows[*row].is_off).or_else(|| next(rows.len(), -1)),
                    Key::PageUp => (0..=at.unwrap_or(0).saturating_sub(shown)).rev().find(|row| !rows[*row].is_off).or(old),
                    Key::Home if !*is_hint => (0..rows.len()).find(|row| !rows[*row].is_off),
                    Key::End if !*is_hint => next(rows.len(), -1),
                    Key::Char(letter) if !*is_hint => {
                        // A próxima que começa por esta letra.
                        let starts = |row: &usize| !rows[*row].is_off && rows[*row].label.trim_start().to_lowercase().starts_with(&letter.to_lowercase().collect::<String>()[..]);
                        let from = at.map_or(0, |at| at + 1);
                        (from..rows.len()).chain(0..from.min(rows.len())).find(starts).or(old)
                    }
                    Key::Enter | Key::Tab => return Some(Outcome::Close).filter(|_| !*is_hint),
                    _ => return None,
                };
                if let Some(at) = *at {
                    *skip = (*skip).clamp((at + 1).saturating_sub(shown), at);
                }
                Some(Outcome::Draw)
            }
            Kind::Moment(_) if key == Key::Enter => Some(Outcome::Close),
            Kind::Moment(dial) => dial.walk(key),
            Kind::Colors { wheel, hex, .. } => {
                match key {
                    Key::Enter | Key::Char(' ') => return Some(Outcome::Close),
                    Key::Backspace => _ = hex.pop(),
                    Key::Char(letter) if letter.is_ascii_hexdigit() && hex.len() < 6 => hex.push(letter.to_ascii_lowercase()),
                    Key::Char(_) => {}
                    Key::Left => wheel.1 = (wheel.1 - 0.02).max(0.0),
                    Key::Right => wheel.1 = (wheel.1 + 0.02).min(1.0),
                    Key::Up => wheel.2 = (wheel.2 + 0.02).min(1.0),
                    Key::Down => wheel.2 = (wheel.2 - 0.02).max(0.0),
                    _ => return None,
                }
                let is_moved = matches!(key, Key::Left | Key::Right | Key::Up | Key::Down);
                if is_moved {
                    hex.clear();
                } else if hex.len() == 6 {
                    *wheel = fields::to_wheel(fields::color(&format!("#{hex}")).unwrap_or(0));
                    hex.clear();
                } else {
                    return Some(Outcome::Draw);
                }
                Some(Outcome::Pick(format!("#{:06x}", fields::from_wheel(*wheel)), true))
            }
        }
    }

    pub fn draw(&self, window: &Window, painter: &Painter<'_>, dress: Option<&Dress>, pointer: (i32, i32)) {
        let Area { x, y, w, h } = self.area;
        // Uma sombra leve, e o papel.
        window.panel((x - 2, y), (w + 4, h + 5), (10, 0), 0, 0x3010_1420, None);
        window.panel((x, y), (w, h), (8, 0), 0, 0xff00_0000 | PAPER, None);
        window.panel((x, y), (w, h), (8, 0), 1, 0xffb9_bfd0, None);
        match &self.kind {
            Kind::List { rows, at, skip, step, .. } => {
                let Some(dress) = dress else { return };
                let shown = ((h - 8) / *step).max(1) as usize;
                let (up, down, _) = dress.set.heights();
                window.clip(x + 1, y + 1, w - 2, h - 2);
                for (index, row) in rows.iter().enumerate().skip(*skip).take(shown) {
                    let top = y + 4 + (index - *skip) as i32 * step;
                    let is_on = *at == Some(index);
                    if is_on {
                        window.rounded(x + 4, top, w - 8 - if rows.len() > shown { 8 } else { 0 }, *step, ACCENT);
                    }
                    let color = if is_on { PAPER } else if row.option.is_none() { SOFT } else if row.is_off { FAINT } else { INK };
                    let middle = top + dots(*step as f32 / 2.0 + (up - down) / 2.0) - dress.size * 3 / 4;
                    painter.text(&dress.set, (x + 12 + if row.is_inner { 14 } else { 0 }, middle), dress.size, color, row.option.is_none(), &row.label);
                }
                if rows.len() > shown {
                    let tall = (h - 8) * shown as i32 / rows.len() as i32;
                    let top = y + 4 + (h - 8 - tall) * *skip as i32 / (rows.len() - shown) as i32;
                    window.panel((x + w - 9, top), (5, tall), (2, 0), 0, 0xffb4_b9c9, None);
                }
                window.clip(0, 0, window.width, window.height);
            }
            Kind::Moment(dial) => dial.draw(window, self.area, pointer),
            Kind::Colors { wheel, hex, .. } => {
                let (left, top) = (x + PAD, y + PAD);
                let mut pixels = Vec::with_capacity((SQUARE.0 * SQUARE.1) as usize);
                for row in 0..SQUARE.1 {
                    let light = 1.0 - row as f32 / (SQUARE.1 - 1) as f32;
                    pixels.extend((0..SQUARE.0).map(|column| fields::from_wheel((wheel.0, column as f32 / (SQUARE.0 - 1) as f32, light))));
                }
                window.pixels(left, top, SQUARE.0, &pixels);
                let strip = left + SQUARE.0 + PAD;
                for row in 0..SQUARE.1 {
                    window.fill(strip, top + row, STRIP, 1, fields::from_wheel((row as f32 * 359.9 / (SQUARE.1 - 1) as f32, 1.0, 1.0)));
                }
                let color = fields::from_wheel(*wheel);
                let (at_x, at_y) = (left + (wheel.1 * (SQUARE.0 - 1) as f32) as i32, top + ((1.0 - wheel.2) * (SQUARE.1 - 1) as f32) as i32);
                window.circle(at_x, at_y, 7, 0x202430);
                window.circle(at_x, at_y, 6, PAPER);
                window.circle(at_x, at_y, 4, color);
                let at = top + (wheel.0 / 359.9 * (SQUARE.1 - 1) as f32) as i32;
                window.panel((strip - 2, at - 3), (STRIP + 4, 7), (3, 0), 2, 0xff20_2430, None);
                let foot = top + SQUARE.1 + PAD;
                window.panel((left, foot), (40, 24), (4, 0), 0, 0xff00_0000 | color, None);
                window.panel((left, foot), (40, 24), (4, 0), 1, 0xffb9_bfd0, None);
                let text = if hex.is_empty() { format!("#{color:06x}") } else { format!("#{hex}") };
                window.styled(left + 52, foot + 4, 16, INK, false, &text);
                if !hex.is_empty() {
                    window.fill(left + 52 + text.len() as i32 * 8, foot + 4, 2, 16, ACCENT);
                }
            }
        }
    }
}
