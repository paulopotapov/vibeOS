//! O que a pessoa faz com os campos dos formulários: escrever, arrastar, escolher, andar com as
//! setas e abrir os balões.

use super::css::dots;
use super::editable;
use super::fields::{self, Moment, Typing};
use super::forms;
use super::page::Dress;
use super::popup::{Outcome, Popup};
use super::*;

/// Quanto se espera com o rato numa seta até ela se repetir, e de quanto em quanto tempo.
const HOLD: u64 = 400;
const REPEAT: u64 = 60;

/// Onde se vai num campo, além do que está escrito nele.
#[derive(Default)]
pub struct Entry {
    /// A data que se está a escrever, e em que campo.
    typing: Option<(usize, Typing)>,
    /// O cursor numa caixa de texto grande, em bytes desde o princípio.
    pub caret: usize,
    /// A que distância da borda ele estava antes de subir ou descer.
    aim: Option<f32>,
    grip: Option<Grip>,
}

/// Aquilo em que se carregou, enquanto não se larga.
enum Grip {
    /// Uma barra, e a que distância do meio do que se agarra se carregou.
    Range(usize, i32),
    /// Uma seta de um campo de números, e quando se repete.
    Arrow(usize, f64, u64),
    Area(usize),
}

impl Entry {
    pub fn typing(&self, node: usize) -> Option<&Typing> {
        self.typing.as_ref().filter(|(own, _)| *own == node).map(|(_, typing)| typing)
    }
}

/// O sítio certo mais perto deste, entre duas letras.
fn between(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Um número de letras como o JavaScript as conta, e o contrário.
fn units_before(text: &str, at: usize) -> usize {
    text[..between(text, at)].encode_utf16().count()
}

fn bytes_before(text: &str, units: usize) -> usize {
    let mut count = 0;
    text.char_indices().find(|(_, letter)| {
        count += letter.len_utf16();
        count > units
    }).map_or(text.len(), |(at, _)| at)
}

impl Browser {
    fn kind_of(&self, node: usize) -> Option<Field> {
        page::field(&self.page.document, node)
    }

    fn text_of(&self, node: usize) -> String {
        page::value(&self.page.document, &self.page.values, node).text
    }

    /// Onde está um campo na janela, e o aspeto dele.
    fn field_look(&self, node: usize) -> Option<(Area, &Dress)> {
        self.page.layout.items.iter().find_map(|item| match &item.kind {
            Kind::Field(dress) if item.node == Some(node) => Some((Area { x: item.x, y: item.y - self.page.scroll + BAR, w: item.w, h: item.h }, &**dress)),
            _ => None,
        })
    }

    /// O cursor chegou a este campo: começa-se do que ele tem.
    pub fn begin_entry(&mut self, node: usize) {
        let text = self.text_of(node);
        self.entry.aim = None;
        match self.kind_of(node) {
            Some(Field::Moment(when)) if self.entry.typing(node).is_none_or(|typing| typing.moment.write(when) != text) => {
                self.entry.typing = Some((node, Typing::new(when, &text)));
            }
            Some(Field::Area) => self.entry.caret = text.len(),
            _ => {}
        }
        if self.popup.as_ref().is_some_and(|popup| popup.node != node) {
            self.close_popup();
        }
    }

    /// Carregou-se num campo. Falso se não havia nada para fazer com isso.
    pub fn grab(&mut self, node: usize, x: i32, y: i32) -> bool {
        let Some(kind) = self.kind_of(node) else { return false };
        if self.page.document.is_disabled(node) {
            return true;
        }
        let Some((area, dress)) = self.field_look(node) else { return false };
        let dress = dress.clone();
        let room = forms::room_of(&dress, area);
        let can_write = page::takes_keys(&self.page.document, node);
        if can_write && self.focus != Focus::Field(node) {
            self.focus_on(Focus::Field(node));
        }
        match kind {
            Field::Number if can_write && !dress.is_bare && x >= forms::arrows_of(&dress, area).x => {
                let by = if y < area.y + area.h / 2 { 1.0 } else { -1.0 };
                self.entry.grip = Some(Grip::Arrow(node, by, system::time() + HOLD));
                self.step(node, by);
            }
            Field::Text | Field::Secret | Field::Number if can_write => {
                let text = if kind == Field::Secret { "•".repeat(self.line.text().chars().count()) } else { self.line.text().to_string() };
                let (start, _) = forms::line_start(&dress, room, &text, Some(self.line.after_cursor()));
                let count = text.chars().count();
                self.line.place(count - dress.set.nearest(&text, (x - start) as f32).min(count));
                if kind == Field::Text {
                    self.offer_ideas(node, true);
                }
            }
            Field::Area if can_write => {
                self.entry.caret = self.caret_at(node, x, y);
                self.entry.aim = None;
                self.entry.grip = Some(Grip::Area(node));
            }
            Field::Range => {
                let part = fields::part(&self.page.document, &self.page.values, node).unwrap_or(0.0);
                let (_, thumb) = forms::range_parts(&dress, area, part);
                let middle = thumb.x + thumb.w / 2;
                let away = if (thumb.x..thumb.x + thumb.w).contains(&x) { x - middle } else { 0 };
                self.entry.grip = Some(Grip::Range(node, away));
                self.slide(node, x - away);
            }
            Field::Choice | Field::Color => {
                let is_open = self.popup.as_ref().is_some_and(|popup| popup.node == node);
                if is_open { self.close_popup() } else { self.open_popup(node) }
            }
            Field::List => {
                let rows = page::rows(&self.page.document, node);
                let shown = (room.h / forms::list_step(&dress)).max(1) as usize;
                let skip = (self.page.rolls.get(&node).copied().unwrap_or(0).max(0) as usize).min(rows.len().saturating_sub(shown));
                let at = skip + ((y - room.y) / forms::list_step(&dress)).max(0) as usize;
                if let Some(option) = rows.get(at).filter(|row| !row.is_off).and_then(|row| row.option) {
                    self.mark_option(node, option);
                }
            }
            Field::Moment(when) if can_write => {
                let pieces = self.entry.typing(node).map_or(Moment::default(), |typing| typing.moment).show(when, forms::has_seconds(&self.page.document, node, &self.text_of(node)));
                let spots = forms::moment_spots(&dress, &pieces);
                // A parte da data mais perto do rato.
                let away = |(from, to): (i32, i32)| (room.x + from - x).max(x - room.x - to).max(0);
                let units = pieces.iter().zip(&spots).filter(|((_, unit), _)| unit.is_some()).map(|(_, spot)| away(*spot)).enumerate();
                // Longe das letras, como no calendário pequenino, começa-se pela primeira.
                let at = units.min_by_key(|(_, away)| *away).filter(|(_, away)| *away < area.h).map_or(0, |(at, _)| at);
                if let Some((_, typing)) = &mut self.entry.typing {
                    (typing.at, typing.count) = (at, 0);
                }
                if self.popup.is_none() {
                    self.open_popup(node);
                }
            }
            _ => return false,
        }
        self.is_old = true;
        true
    }

    /// O rato anda com o botão em baixo. Falso se não se agarrou nada num campo.
    pub fn drag_entry(&mut self, x: i32, y: i32) -> bool {
        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.is_held()) {
            let outcome = popup.drag(x, y);
            self.take_outcome(outcome);
            return true;
        }
        match self.entry.grip {
            Some(Grip::Range(node, away)) => self.slide(node, x - away),
            Some(Grip::Area(node)) => self.entry.caret = self.caret_at(node, x, y),
            Some(Grip::Arrow(..)) => {}
            None => return false,
        }
        self.is_old = true;
        true
    }

    /// Largou-se o botão.
    pub fn drop_entry(&mut self) {
        if let Some(popup) = &mut self.popup {
            popup.release();
        }
        if let Some(Grip::Range(node, _) | Grip::Arrow(node, ..)) = self.entry.grip.take() {
            self.conclude(node);
        }
    }

    /// Repete a seta em que se está a carregar. Devolve quanto falta para a próxima vez.
    pub fn repeat_entry(&mut self) -> u64 {
        let Some(Grip::Arrow(node, by, next)) = self.entry.grip else { return u64::MAX };
        let now = system::time();
        if now < next {
            return next - now;
        }
        self.entry.grip = Some(Grip::Arrow(node, by, now + REPEAT));
        self.step(node, by);
        self.is_old = true;
        REPEAT
    }

    /// Leva o que se agarra numa barra para debaixo do rato.
    fn slide(&mut self, node: usize, x: i32) {
        let Some((area, dress)) = self.field_look(node) else { return };
        let ((_, first), (_, last)) = (forms::range_parts(dress, area, 0.0), forms::range_parts(dress, area, 1.0));
        let start = first.x + first.w / 2;
        let part = (f64::from(x - start) / f64::from((last.x - first.x).max(1))).clamp(0.0, 1.0);
        let limits = fields::limits(&self.page.document, node);
        let (least, most) = (limits.least.unwrap_or(0.0), limits.most.unwrap_or(100.0));
        let mut value = limits.hold(least + (most - least) * part);
        if limits.step.is_none() {
            // Um valor qualquer não precisa de mais casas do que as que se veem.
            value = maths::round(value * 1e4) / 1e4;
        }
        self.change(node, limits.text(Field::Range, value));
    }

    /// Escreve isto no campo, se for diferente do que lá está.
    fn change(&mut self, node: usize, text: String) {
        if text != self.text_of(node) {
            self.put(node, text, None);
            self.is_old = true;
        }
    }

    /// Anda tantos passos num campo de números.
    fn step(&mut self, node: usize, by: f64) {
        if let Some(text) = fields::stepped(&self.page.document, &self.page.values, node, by) {
            self.change(node, text);
            if self.focus == Focus::Field(node) {
                self.line = Line::with_text(&self.text_of(node));
            }
        }
    }

    /// Escolhe uma opção numa lista aberta na página. Se se podem escolher várias, tira-a se já
    /// lá estava.
    fn mark_option(&mut self, list: usize, option: usize) {
        if self.page.document.nodes[list].attribute("multiple").is_none() {
            let text = page::option_value(&self.page.document, option);
            return self.change(list, text);
        }
        let on = !page::value(&self.page.document, &self.page.values, option).on;
        self.tick_option(list, option, on);
        self.is_old = true;
    }

    // As caixas de texto grandes.

    /// Entre que letras fica este sítio da janela.
    fn caret_at(&self, node: usize, x: i32, y: i32) -> usize {
        let Some((area, dress)) = self.field_look(node) else { return 0 };
        let text = self.text_of(node);
        let (rows, shown) = forms::area_rows(dress, area, &text);
        let room = forms::room_of(dress, area);
        let skip = (self.page.rolls.get(&node).copied().unwrap_or(0).max(0) as usize).min(rows.len().saturating_sub(shown));
        let row = (skip as i32 + (y - room.y).div_euclid(dots(dress.line).max(1))).clamp(0, rows.len() as i32 - 1) as usize;
        self.spot_in(dress, room, &text, rows[row], x)
    }

    fn spot_in(&self, dress: &Dress, room: Area, text: &str, (from, to): (usize, usize), x: i32) -> usize {
        let line = &text[from..to];
        let (start, _) = forms::line_start(dress, room, line, None);
        let count = dress.set.nearest(line, (x - start) as f32);
        let at = line.char_indices().nth(count).map_or(line.len(), |(at, _)| at);
        // Depois do espaço que ficou no fim já é a linha de baixo.
        let is_wrapped = to < text.len() && !text[to..].starts_with('\n');
        from + if is_wrapped && at == line.len() { between(line, at.saturating_sub(1)) } else { at }
    }

    /// Põe à vista a linha onde está o cursor.
    fn show_caret(&mut self, node: usize) {
        let Some((area, dress)) = self.field_look(node) else { return };
        let text = self.text_of(node);
        let (rows, shown) = forms::area_rows(dress, area, &text);
        let row = fields::row_of(&rows, self.entry.caret) as i32;
        let skip = self.page.rolls.get(&node).copied().unwrap_or(0);
        self.page.rolls.insert(node, skip.clamp((row + 1 - shown as i32).max(0), row));
    }

    /// Uma tecla numa caixa de texto grande.
    fn write_area(&mut self, node: usize, key: Key) {
        let text = self.text_of(node);
        let caret = between(&text, self.entry.caret);
        let before = |at: usize| text[..at].chars().next_back().map_or(at, |letter| at - letter.len_utf8());
        let after = |at: usize| text[at..].chars().next().map_or(at, |letter| at + letter.len_utf8());
        let rows = || self.field_look(node).map(|(area, dress)| (forms::area_rows(dress, area, &text), forms::room_of(dress, area), dress));
        let has_room = |letter: char| {
            let most = self.page.document.nodes[node].attribute("maxlength").and_then(|most| most.trim().parse::<usize>().ok());
            most.is_none_or(|most| text.encode_utf16().count() + letter.len_utf16() <= most)
        };
        let mut aim = None;
        let (from, to, new) = match key {
            Key::Char(letter) if has_room(letter) => (caret, caret, Some(letter)),
            Key::Enter if has_room('\n') => (caret, caret, Some('\n')),
            Key::Backspace => (before(caret), caret, None),
            Key::Delete => (caret, after(caret), None),
            _ => {
                let next = match key {
                    Key::Left => before(caret),
                    Key::Right => after(caret),
                    Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End => {
                        let Some(((rows, shown), room, dress)) = rows() else { return };
                        let row = fields::row_of(&rows, caret);
                        let (from, to) = rows[row];
                        let x = self.entry.aim.unwrap_or_else(|| dress.set.width(&text[from..caret]));
                        let line = |row: usize| self.spot_in(dress, room, &text, rows[row], room.x + dots(x));
                        match key {
                            Key::Home => from,
                            Key::End => if to < text.len() && !text[to..].starts_with('\n') { before(to) } else { to },
                            _ => {
                                aim = Some(x);
                                let by = if matches!(key, Key::Up | Key::Down) { 1 } else { shown };
                                match key {
                                    Key::Up | Key::PageUp if row == 0 => 0,
                                    Key::Up | Key::PageUp => line(row.saturating_sub(by)),
                                    _ if row + 1 == rows.len() => text.len(),
                                    _ => line((row + by).min(rows.len() - 1)),
                                }
                            }
                        }
                    }
                    _ => return,
                };
                (self.entry.caret, self.entry.aim) = (next, aim);
                return self.show_caret(node);
            }
        };
        self.entry.aim = None;
        if from == to && new.is_none() {
            return;
        }
        let mut out = String::with_capacity(text.len() + 4);
        out.push_str(&text[..from]);
        out.extend(new);
        self.entry.caret = out.len();
        out.push_str(&text[to..]);
        self.put(node, out, new);
        self.show_caret(node);
    }

    // As datas.

    fn write_moment(&mut self, node: usize, when: fields::When, key: Key) {
        let units = Moment::units(when, forms::has_seconds(&self.page.document, node, &self.text_of(node)));
        if self.entry.typing(node).is_none() {
            self.begin_entry(node);
        }
        let now = Moment::from_count(fields::When::Both, system::local(system::date()) as f64 * 1000.0).unwrap_or_default();
        let Some((_, typing)) = &mut self.entry.typing else { return };
        let old = typing.moment;
        let unit = units.get(typing.at).copied();
        match key {
            Key::Char(digit) if digit.is_ascii_digit() => typing.digit(&units, digit as u32 - '0' as u32),
            Key::Char('/' | '-' | ':' | '.' | ',') if typing.count > 0 => {
                typing.settle(&units);
                typing.step(&units, 1);
            }
            Key::Char(' ') => return self.open_popup(node),
            Key::Left => typing.step(&units, -1),
            Key::Right => typing.step(&units, 1),
            Key::Home => (typing.at, typing.count) = (0, 0),
            Key::End => typing.step(&units, units.len() as isize),
            Key::Up | Key::Down => {
                if let Some(unit) = unit {
                    // As semanas não estão no que é agora.
                    typing.moment.turn(unit, if key == Key::Up { 1 } else { -1 }, &now);
                    typing.count = 0;
                }
            }
            Key::Backspace | Key::Delete => {
                if let Some(unit) = unit {
                    if typing.moment.get(unit).is_none() && key == Key::Backspace {
                        typing.step(&units, -1);
                    } else {
                        typing.moment.set(unit, None);
                    }
                    typing.count = 0;
                }
            }
            _ => return,
        }
        let moment = typing.moment;
        self.is_old = true;
        if moment != old {
            self.change(node, moment.write(when));
            self.conclude(node);
        }
    }

    /// Uma tecla no campo onde se está. Falso se for para ele a tratar como texto.
    pub fn write_entry(&mut self, node: usize, key: Key) -> bool {
        let Some(kind) = self.kind_of(node) else { return false };
        match kind {
            Field::Area => self.write_area(node, key),
            Field::Moment(when) => self.write_moment(node, when, key),
            Field::Number => match key {
                Key::Up => self.step(node, 1.0),
                Key::Down => self.step(node, -1.0),
                // Quem escreve em português põe uma vírgula.
                Key::Char(',') => return self.write_entry(node, Key::Char('.')),
                Key::Char(letter) => {
                    let has = |sign: char| self.line.text().contains(sign);
                    return !(letter.is_ascii_digit() || letter == '-' || letter == '.' && !has('.') || matches!(letter, 'e' | 'E') && !has('e') && !has('E'));
                }
                _ => return false,
            },
            Field::Range => {
                let limits = fields::limits(&self.page.document, node);
                let (least, most) = (limits.least.unwrap_or(0.0), limits.most.unwrap_or(100.0));
                let step = limits.step.unwrap_or((most - least) / 100.0);
                let page = maths::floor(((most - least) / 10.0 / step).max(1.0));
                let now = fields::number(&self.text_of(node)).unwrap_or(least);
                let aim = match key {
                    Key::Right | Key::Up => now + step,
                    Key::Left | Key::Down => now - step,
                    Key::PageUp => now + step * page,
                    Key::PageDown => now - step * page,
                    Key::Home => least,
                    Key::End => most,
                    _ => return true,
                };
                self.change(node, limits.text(Field::Range, limits.hold(aim)));
                self.conclude(node);
            }
            Field::Color => {
                if matches!(key, Key::Char(' ')) {
                    self.open_popup(node);
                }
            }
            Field::Choice | Field::List => {
                if key == Key::Char(' ') && kind == Field::Choice {
                    self.open_popup(node);
                    return true;
                }
                let rows: Vec<page::Row> = page::rows(&self.page.document, node).into_iter().filter(|row| !row.is_off).collect();
                let at = rows.iter().position(|row| row.option.is_some_and(|option| page::is_chosen(&self.page.document, &self.page.values, option)));
                let next = match key {
                    Key::Down | Key::Right => at.map_or(0, |at| (at + 1).min(rows.len().saturating_sub(1))),
                    Key::Up | Key::Left => at.map_or(0, |at| at.saturating_sub(1)),
                    Key::Home => 0,
                    Key::End => rows.len().saturating_sub(1),
                    Key::Char(letter) => {
                        let start = letter.to_lowercase().collect::<String>();
                        let from = at.map_or(0, |at| at + 1);
                        let found = (from..rows.len()).chain(0..from).find(|row| rows.get(*row).is_some_and(|row| row.label.to_lowercase().starts_with(&start)));
                        let Some(found) = found else { return true };
                        found
                    }
                    _ => return true,
                };
                let is_many = self.page.document.nodes[node].attribute("multiple").is_some();
                if let Some(option) = rows.get(next).and_then(|row| row.option).filter(|_| !is_many) {
                    self.change(node, page::option_value(&self.page.document, option));
                }
            }
            _ => return false,
        }
        true
    }

    // Os balões.

    fn open_popup(&mut self, node: usize) {
        let Some(kind) = self.kind_of(node) else { return };
        let text = self.text_of(node);
        let document = &self.page.document;
        let popup = {
            let Some((area, dress)) = self.field_look(node) else { return };
            match kind {
                Field::Choice => {
                    let rows = page::rows(document, node);
                    if rows.is_empty() {
                        return;
                    }
                    let values = rows.iter().map(|row| row.option.map_or(String::new(), |option| page::option_value(document, option))).collect();
                    let at = rows.iter().position(|row| row.option.is_some_and(|option| page::is_chosen(document, &self.page.values, option)));
                    Popup::list(node, area, dress, rows, values, at, false, &self.window)
                }
                Field::Moment(when) => Popup::moment(node, area, when, &text, fields::limits(document, node), &self.window),
                Field::Color => Popup::colors(node, area, &text, &self.window),
                _ => return,
            }
        };
        self.popup = Some(popup);
        self.is_old = true;
    }

    /// Para quem não larga o campo por carregar nele: abre o que ele tem para mostrar.
    pub fn show_choices(&mut self, node: usize) -> bool {
        if !matches!(self.kind_of(node), Some(Field::Choice | Field::Color | Field::Moment(_))) || !page::takes_keys(&self.page.document, node) {
            return false;
        }
        self.open_popup(node);
        true
    }

    /// As ideias que a página dá para um campo (`<datalist>`), das que condizem com o que lá está.
    pub fn offer_ideas(&mut self, node: usize, shows_all: bool) {
        let document = &self.page.document;
        let list = document.nodes[node].attribute("list").and_then(|name| (0..document.nodes.len()).find(|other| document.nodes[*other].name == "datalist" && document.nodes[*other].attribute("id") == Some(name) && document.is_inside(*other, 0)));
        let Some(list) = list else { return };
        let text = self.text_of(node).to_lowercase();
        let mut rows = page::rows(document, list);
        for row in &mut rows {
            let value = row.option.map_or(String::new(), |option| page::option_value(document, option));
            if row.label.is_empty() {
                row.label = value;
            } else if row.label != value {
                row.label = format!("{value}  ({})", row.label);
            }
        }
        rows.retain(|row| row.option.is_some() && (shows_all && text.is_empty() || row.label.to_lowercase().contains(&text)));
        let values: Vec<String> = rows.iter().map(|row| row.option.map_or(String::new(), |option| page::option_value(document, option))).collect();
        // Já lá está uma das ideias: não há mais nada para dizer.
        let popup = if rows.is_empty() || values.iter().any(|value| value.to_lowercase() == text) { None } else { self.field_look(node).map(|(area, dress)| Popup::list(node, area, dress, rows, values, None, true, &self.window)) };
        self.popup = popup;
        self.is_old = true;
    }

    pub fn close_popup(&mut self) {
        if let Some(popup) = self.popup.take() {
            self.is_old = true;
            if popup.is_colors() {
                self.conclude(popup.node);
            }
        }
    }

    pub fn take_outcome(&mut self, outcome: Outcome) {
        let Some(node) = self.popup.as_ref().map(|popup| popup.node) else { return };
        self.is_old = true;
        match outcome {
            Outcome::Nothing | Outcome::Draw => {}
            Outcome::Close => self.close_popup(),
            Outcome::Pick(text, stays) => {
                let is_live = self.popup.as_ref().is_some_and(Popup::is_colors);
                if !stays {
                    self.popup = None;
                }
                self.change(node, text);
                if !is_live || !stays {
                    self.conclude(node);
                }
                if self.focus == Focus::Field(node) {
                    self.focus_on(Focus::Field(node));
                }
            }
        }
    }

    /// O balão segue o que o campo passou a ter, e fecha-se se o campo desaparecer.
    pub fn check_popup(&mut self) {
        let Some(node) = self.popup.as_ref().map(|popup| popup.node) else { return };
        if self.kind_of(node).is_none() || self.field_look(node).is_none() || self.page.document.is_disabled(node) {
            self.popup = None;
            self.is_old = true;
            return;
        }
        let text = self.text_of(node);
        if let Some(popup) = &mut self.popup {
            popup.follow(&text);
        }
    }

    pub fn draw_popup(&self) {
        if let Some(popup) = &self.popup {
            let dress = self.field_look(popup.node).map(|(_, dress)| dress);
            popup.draw(&self.window, &self.painter(), dress, self.pointer.unwrap_or((-1, -1)));
        }
    }

    /// A roda do rato por cima de um balão, ou de um campo que tem mais do que se vê.
    pub fn wheel_entry(&mut self, by: i32) -> bool {
        let Some((x, y)) = self.pointer else { return false };
        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.has(x, y)) {
            popup.wheel(x, by);
            popup.point(y);
            self.is_old = true;
            return true;
        }
        self.close_popup();
        if y < BAR {
            return false;
        }
        let Some(node) = page::at(&self.page.document, &self.page.layout, x, y - BAR + self.page.scroll) else { return false };
        let Some((area, dress)) = self.field_look(node) else { return false };
        let (count, shown) = match self.kind_of(node) {
            Some(Field::Area) => {
                let (rows, shown) = forms::area_rows(dress, area, &self.text_of(node));
                (rows.len(), shown)
            }
            Some(Field::List) => (page::rows(&self.page.document, node).len(), (forms::room_of(dress, area).h / forms::list_step(dress)).max(1) as usize),
            _ => return false,
        };
        let most = count.saturating_sub(shown) as i32;
        let old = self.page.rolls.get(&node).copied().unwrap_or(0).clamp(0, most);
        let new = (old - by * 3).clamp(0, most);
        // Chegado ao fim, a roda volta a ser da página.
        if new != old {
            self.page.rolls.insert(node, new);
            self.is_old = true;
        }
        new != old
    }

    // Os programas da página também sabem onde está o cursor.

    /// Onde está o cursor no campo onde se escreve, como o JavaScript o conta.
    pub fn caret_units(&self) -> Option<(usize, usize)> {
        let Focus::Field(node) = self.focus else { return None };
        match self.kind_of(node)? {
            Field::Area => Some((node, units_before(&self.text_of(node), self.entry.caret))),
            Field::Text | Field::Secret => {
                let text = self.line.text();
                let count = text.chars().count() - self.line.after_cursor();
                Some((node, text.chars().take(count).map(char::len_utf16).sum()))
            }
            _ => None,
        }
    }

    /// Um programa pôs o cursor noutro sítio.
    pub fn move_caret(&mut self, node: usize, units: usize) {
        if self.focus != Focus::Field(node) {
            return;
        }
        let text = self.text_of(node);
        let at = bytes_before(&text, units);
        if self.is_area() {
            self.entry.caret = at;
            self.show_caret(node);
        } else if text == self.line.text() {
            self.line.place(text[at..].chars().count());
        }
        self.is_old = true;
    }

    /// Se há um `contenteditable` com o cursor, copiar, cortar e colar são da página.
    pub fn write_rich(&mut self, key: Key) -> bool {
        let is_clip = matches!(key, Key::Ctrl('c' | 'x' | 'v'));
        let is_there = self.page.marked.is_some_and(|marked| editable::is_editable(&self.page.document, marked.focus.0));
        if !is_clip || self.focus != Focus::Page || !is_there || self.page.script.is_none() {
            return false;
        }
        if self.offer(key) {
            let (kind, text) = match key {
                Key::Ctrl('v') => ("paste", system::clipboard()),
                Key::Ctrl('x') => ("cut", String::new()),
                _ => ("copy", String::new()),
            };
            self.script(|machine, bridge| dom::ask(machine, bridge, "clip", &[kind.into(), text[..].into()]));
        }
        true
    }

    /// Faz o cursor de um `contenteditable` piscar. Diz quanto falta para a próxima vez.
    pub fn blink(&mut self) -> u64 {
        const HALF: u64 = 530;
        let Some(marked) = self.page.marked.filter(|marked| marked.is_caret && self.focus == Focus::Page) else { return u64::MAX };
        let passed = system::time().saturating_sub(marked.since);
        let is_on = passed / HALF % 2 == 0;
        if is_on != self.blink {
            self.blink = is_on;
            let (node, offset) = marked.focus;
            let document = &self.page.document;
            let found = (node < document.nodes.len()).then(|| editable::caret(document, &self.page.layout, node, offset)).flatten();
            if let Some(found) = found {
                let area = Area { y: found.area.y - self.page.scroll + BAR, w: 3, ..found.area };
                let view = Area { x: 0, y: BAR, w: self.window.width, h: self.window.height - BAR };
                let area = area.meet(view);
                if area.w > 0 && area.h > 0 {
                    self.wet = Some(self.wet.map_or(area, |wet| wet.join(area)));
                }
            }
        }
        HALF - passed % HALF
    }
}
