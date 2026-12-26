//! As ordens que chegam do terminal: `abrir`, `ler`, `clicar 3`, `escrever 5 ténis`. Fazem-se
//! como se fosse a pessoa, à vista dela, e responde-se com o que aconteceu a seguir.

use super::dom;
use super::editable;
use super::fields::When;
use super::*;

/// Quanto se espera, em milésimos, para ver o que uma ação faz: pelo menos isto...
const LEAST: u64 = 150;
/// ... até isto se só houver temporizadores a andar...
const CALM: u64 = 2_500;
/// ... e até isto se a página ainda andar a buscar coisas.
const MOST: u64 = 10_000;
/// Um temporizador que ainda demora mais do que isto já não é por causa do que se fez.
const SOON: u64 = 600;
/// Quanto tempo fica marcado aquilo em que se mexeu.
const GLOW: u64 = 1_200;
/// Quantas linhas do que mudou se dizem.
const MAX_LINES: usize = 8;

/// Uma ordem já cumprida, à espera de se ver no que deu.
pub struct Pending {
    /// O que se fez: `carreguei no botão 3 "Comprar"`. Vazio se só se quer ler.
    deed: String,
    /// Uma mudança que já se espera e não é preciso dizer.
    expected: String,
    /// Como a página estava antes.
    before: String,
    address: String,
    scroll: i32,
    visits: u32,
    /// Desde quando se está à espera, e de que página.
    since: u64,
    seen: u32,
    /// Onde ficou o PDF, se a página pediu para se guardar.
    pub saved: String,
}

type Outcome<T> = Result<T, String>;

/// A mesma frase, para ir a seguir a outra coisa.
fn inline(text: &str) -> String {
    let mut letters = text.trim().trim_end_matches('.').chars();
    letters.next().map_or(String::new(), |first| first.to_lowercase().chain(letters).collect())
}

/// `o botão 3`, `a caixa 9`. Com `lead`, junta-se: `no botão 3`.
fn with_article(called: &str, lead: &str) -> String {
    let is_she = ["caixa", "opção", "escolha", "lista", "barra", "cor", "data", "hora"].iter().any(|kind| called.starts_with(kind));
    format!("{lead}{} {called}", if is_she { "a" } else { "o" })
}

impl Browser {
    /// Põe em dia os números das coisas da página.
    pub fn number_things(&mut self) {
        let known: Vec<usize> = {
            let document = &self.page.document;
            document.inside(0).into_iter().filter(|node| document.nodes[*node].is_known).collect()
        };
        let heard = self.clickable(known);
        let page = &mut self.page;
        page.numbers.update(&page.document, &page.layout, &heard);
    }

    fn clean_text(&mut self) -> String {
        self.number_things();
        let page = &self.page;
        reader::read(&page.document, &page.values, &page.layout, &page.numbers)
    }

    fn address(&self) -> &str {
        &self.page.trail[self.page.step]
    }

    /// A página toda, como uma IA a lê.
    pub fn whole_text(&mut self) -> String {
        let text = self.clean_text();
        let address = if self.address().is_empty() { "(início)" } else { self.address() };
        format!("PÁGINA: {}\nENDEREÇO: {address}\n\n{text}", self.page.title)
    }

    /// Cumpre a próxima ordem, se houver alguma e a anterior já tiver resposta.
    pub fn obey(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let Some(order) = system::order() else { return };
        let (name, rest) = order.split_once(' ').unwrap_or((&order, ""));
        self.status.clear();
        self.said.clear();
        self.is_old = true;
        if let "numeros" | "números" = name {
            return match rest.trim() {
                "" | "sim" | "nao" | "não" => {
                    self.shows_numbers = if rest.is_empty() { !self.shows_numbers } else { rest.trim() == "sim" };
                    system::answer(Ok(if self.shows_numbers { "Os números estão à vista na página." } else { "Os números estão escondidos." }));
                }
                _ => system::answer(Err("usa numeros, numeros sim ou numeros nao")),
            };
        }
        if name == "pdf" {
            let name = Some(rest.trim()).filter(|name| !name.is_empty());
            return match self.print(name) {
                Ok((path, sheets)) => system::answer(Ok(&super::print::saved(&path, sheets))),
                Err(reason) => system::answer(Err(&reason)),
            };
        }
        let mut pending = Pending {
            deed: String::new(),
            expected: String::new(),
            before: self.clean_text(),
            address: self.address().to_string(),
            scroll: self.page.scroll,
            visits: self.visits,
            since: 0,
            seen: 0,
            saved: String::new(),
        };
        match self.carry_out(name, rest.trim(), &mut pending) {
            Ok(()) => {
                (pending.since, pending.seen) = (system::time(), self.visits);
                self.pending = Some(pending);
            }
            Err(reason) => system::answer(Err(&reason)),
        }
    }

    fn carry_out(&mut self, name: &str, rest: &str, pending: &mut Pending) -> Outcome<()> {
        match name {
            "ler" => {}
            "abrir" => {
                let place = understand(rest).ok_or("esse endereço não está bem escrito")?;
                self.open(place, None, "");
                pending.deed = String::from("abri a página");
            }
            "voltar" | "avancar" | "avançar" => {
                let is_back = name == "voltar";
                if !self.can_travel(is_back) {
                    return Err(format!("não há nenhuma página para {}", if is_back { "trás" } else { "a frente" }));
                }
                self.travel(is_back);
                pending.deed = String::from(if is_back { "voltei atrás" } else { "andei para a frente" });
            }
            _ => {
                let (number, text) = rest.split_once(' ').unwrap_or((rest, ""));
                let number = number.parse().map_err(|_| format!("falta o número: usa {name} <número>, e ler para os ver"))?;
                let node = self.find_number(number)?;
                let (called, title) = (self.page.numbers.call(&self.page.document, node), reader::name(&self.page.document, node));
                let title = if title.is_empty() { title } else { format!(" \"{title}\"") };
                // Depois de lhe mexer, a página já pode ser outra.
                let field = page::field(&self.page.document, node);
                self.come_near(node);
                pending.scroll = self.page.scroll;
                self.glow = Some((node, system::time() + GLOW));
                match name {
                    "clicar" => self.press_thing(node)?,
                    "escrever" => self.fill(node, text.trim())?,
                    _ => self.send(node)?,
                }
                pending.deed = match (name, field) {
                    ("clicar", _) => format!("carreguei {}{title}", with_article(&called, "n")),
                    ("escrever", Some(Field::Choice | Field::List)) => format!("escolhi \"{}\" {}{title}", text.trim(), with_article(&called, "n")),
                    ("escrever", Some(Field::Range | Field::Color | Field::Moment(_))) => format!("pus {} {}{title}", text.trim(), with_article(&called, "n")),
                    ("escrever", _) => format!("escrevi {}{title}", with_article(&called, "n")),
                    _ => format!("carreguei em Enter {}{title}", with_article(&called, "n")),
                };
                if name == "escrever" {
                    pending.expected = format!("[{called}");
                }
            }
        }
        Ok(())
    }

    /// A coisa com este número, se ainda se vir e se puder usar.
    fn find_number(&self, number: u32) -> Outcome<usize> {
        let page = &self.page;
        let node = page.numbers.node(number).ok_or_else(|| {
            let what = if page.numbers.was_given(number) { "o que tinha" } else { "não há nada com" };
            let end = if page.numbers.was_given(number) { " já não está na página" } else { "" };
            format!("{what} o número {number}{end}; usa ler para ver os números")
        })?;
        let called = with_article(&page.numbers.call(&page.document, node), "");
        if page.numbers.parts(&page.document, &page.layout, node).is_empty() {
            return Err(format!("{called} já não está à vista na página"));
        }
        if page::modal(&page.document).is_some_and(|modal| !page.document.is_inside(node, modal)) {
            return Err(format!("{called} está por trás da janela que a página abriu"));
        }
        if page::field(&page.document, node).is_some() && page.document.is_disabled(node) {
            return Err(format!("{called} está {}", if called.starts_with('a') { "desligada" } else { "desligado" }));
        }
        Ok(node)
    }

    /// Anda com a página até isto se ver bem.
    fn come_near(&mut self, node: usize) {
        let page = &self.page;
        let Some(y) = page.numbers.parts(&page.document, &page.layout, node).first().map(|item| item.y) else { return };
        let view = self.window.height - BAR;
        if !(page.scroll + 20..page.scroll + view - 60).contains(&y) {
            self.page.scroll = y - view / 3;
            self.scroll_by(0);
        }
        self.draw();
    }

    /// Um clique no meio da coisa, tal como o da pessoa.
    fn press_thing(&mut self, node: usize) -> Outcome<()> {
        let page = &self.page;
        // Num leitor de música, o que se quer é o botão de tocar.
        let is_player = page.document.nodes[node].name == "audio";
        let middle = page.numbers.parts(&page.document, &page.layout, node).first().map(|item| (if is_player { item.x + 28 } else { item.x + item.w / 2 }, item.y + item.h.min(40) / 2));
        let (x, y) = middle.ok_or("já não está à vista na página")?;
        let y = y - self.page.scroll + BAR;
        let pressed = self.click(x, y);
        // O que um clique faz pode ser ao carregar, nas páginas sem programas, ou ao largar.
        let next = if self.pressed.is_some() { self.release_page(x, y) } else { pressed };
        // Ninguém fica a arrastar o rato.
        (self.dragging, self.selecting, self.selection, self.active) = (None, false, None, None);
        self.follow_up(next);
        Ok(())
    }

    /// Põe este texto num campo, letra a letra, ou escolhe a opção que tem este nome.
    fn fill(&mut self, node: usize, text: &str) -> Outcome<()> {
        let document = &self.page.document;
        if editable::is_host(document, node) {
            return self.fill_rich(node, text);
        }
        match page::field(document, node) {
            Some(Field::Choice) => {
                let options = page::options(document, node);
                let is_it = |(label, value): &&(String, String)| label.to_lowercase() == text.to_lowercase() || value == text;
                match options.iter().find(is_it) {
                    Some((_, value)) => self.put(node, value.clone(), None),
                    None => {
                        let all: Vec<&str> = options.iter().map(|(label, _)| &label[..]).collect();
                        return Err(format!("não há a opção \"{text}\"; há {}", all.join(", ")));
                    }
                }
            }
            Some(Field::List) => {
                // Aqui podem dizer-se várias, com vírgulas no meio.
                let rows: Vec<_> = page::rows(document, node).into_iter().filter(|row| row.option.is_some()).collect();
                let wanted: Vec<String> = text.split(',').map(|name| name.trim().to_lowercase()).filter(|name| !name.is_empty()).collect();
                if let Some(name) = wanted.iter().find(|name| !rows.iter().any(|row| row.label.trim().to_lowercase() == **name)) {
                    let all: Vec<&str> = rows.iter().map(|row| row.label.trim()).collect();
                    return Err(format!("não há a opção \"{name}\"; há {}", all.join(", ")));
                }
                for row in &rows {
                    let is_wanted = wanted.contains(&row.label.trim().to_lowercase());
                    let Some(option) = row.option.filter(|_| !row.is_off) else { continue };
                    if page::value(&self.page.document, &self.page.values, option).on != is_wanted {
                        self.tick_option(node, option, is_wanted);
                    }
                }
            }
            Some(kind @ (Field::Range | Field::Color | Field::Moment(_))) => {
                let tidy = fields::tidy(document, node, text);
                // Uma barra tem sempre um valor, e por isso o que não presta não se nota.
                let is_wrong = if kind == Field::Range { fields::number(text).is_none() } else if kind == Field::Color { fields::color(text).is_none() } else { tidy.is_empty() && !text.is_empty() };
                if is_wrong {
                    let like = match kind {
                        Field::Range => "50",
                        Field::Color => "#ff8800",
                        Field::Moment(When::Date) => "2026-12-31",
                        Field::Moment(When::Month) => "2026-12",
                        Field::Moment(When::Week) => "2026-W52",
                        Field::Moment(When::Time) => "18:30",
                        _ => "2026-12-31T18:30",
                    };
                    return Err(format!("\"{text}\" não serve; escreve como {like}"));
                }
                self.focus_on(Focus::Field(node));
                self.tell();
                self.put(node, tidy, None);
                self.conclude(node);
                self.begin_entry(node);
            }
            Some(Field::Text | Field::Secret | Field::Area | Field::Number) if page::is_writable(document, node) => {
                self.focus_on(Focus::Field(node));
                self.tell();
                if !page::value(&self.page.document, &self.page.values, node).text.is_empty() {
                    self.put(node, String::new(), None);
                    self.focus_on(Focus::Field(node));
                }
                for letter in text.chars() {
                    // A página pode ter mudado de campo a meio, como fazem as que pedem um código.
                    if !matches!(self.focus, Focus::Field(_)) {
                        break;
                    }
                    self.has_shift = letter.is_uppercase();
                    self.key(Key::Char(letter));
                    self.lift(Key::Char(letter));
                }
            }
            Some(Field::Text | Field::Secret | Field::Area | Field::Number) => return Err(String::from("esse campo é só para ler")),
            _ => return Err(String::from("aí não se escreve; usa clicar")),
        }
        Ok(())
    }

    /// Escreve num `contenteditable` como a pessoa: tudo escolhido, e depois letra a letra.
    fn fill_rich(&mut self, node: usize, text: &str) -> Outcome<()> {
        self.focus = Focus::Page;
        self.script(|machine, bridge| {
            let node = dom::wrap(machine, node);
            dom::ask(machine, bridge, "rewrite", &[node])
        });
        if self.page.script.is_none() {
            return Err(String::from("aí não se escreve"));
        }
        let keys = text.chars().map(Key::Char).chain(Some(Key::Delete).filter(|_| text.is_empty()));
        for key in keys {
            self.has_shift = matches!(key, Key::Char(letter) if letter.is_uppercase());
            self.key(key);
            self.lift(key);
        }
        Ok(())
    }

    fn send(&mut self, node: usize) -> Outcome<()> {
        if editable::is_host(&self.page.document, node) {
            self.focus = Focus::Page;
            self.script(|machine, bridge| {
                let node = dom::wrap(machine, node);
                dom::ask(machine, bridge, "enter", &[node])
            });
            self.has_shift = false;
            self.key(Key::Enter);
            self.lift(Key::Enter);
            return Ok(());
        }
        if !page::is_writable(&self.page.document, node) {
            return Err(String::from("isso não é um campo de escrever; usa clicar"));
        }
        self.focus_on(Focus::Field(node));
        self.tell();
        let next = if self.is_area() { self.submit_from(node, None) } else { self.key(Key::Enter) };
        self.lift(Key::Enter);
        self.follow_up(next);
        Ok(())
    }

    /// Quanto se pode dormir sem deixar ninguém à espera de uma resposta, ou uma marca acesa.
    pub fn nap(&self) -> u64 {
        const LOOK: u64 = 25;
        let glow = self.glow.map_or(u64::MAX, |(_, end)| end.saturating_sub(system::time()));
        if self.pending.is_some() { glow.min(LOOK) } else { glow }
    }

    /// Quanto falta para guardar o que os sites pediram.
    pub fn rest(&self) -> u64 {
        self.unsaved.iter().map(|(_, when)| when.saturating_sub(system::time())).min().unwrap_or(u64::MAX)
    }

    /// Responde à ordem que está à espera, se já se vê no que ela deu.
    pub fn report(&mut self) {
        if self.glow.is_some_and(|(_, end)| end <= system::time()) {
            (self.glow, self.is_old) = (None, true);
        }
        let Some(mut pending) = self.pending.take() else { return };
        let waited = system::time().saturating_sub(pending.since);
        let is_done = self.trip.is_none() && !self.wants_print
            && match self.pace() {
                None => true,
                Some(_) if waited >= MOST => true,
                Some((is_busy, _)) if is_busy || waited < LEAST && !pending.deed.is_empty() => false,
                // Para ler, basta o que lá está.
                Some(_) if pending.deed.is_empty() => true,
                Some((_, due)) => waited >= CALM || due.is_none_or(|due| due > system::time() + SOON),
            };
        if !is_done {
            // Se a página passou a ser outra, é essa que se espera que assente.
            if pending.seen != self.visits {
                (pending.since, pending.seen) = (system::time(), self.visits);
            }
            self.pending = Some(pending);
            return;
        }
        let result = self.outcome(&pending);
        system::answer(result.as_ref().map(|text| &text[..]).map_err(|text| &text[..]));
        self.obey();
    }

    /// O que se diz a quem deu a ordem.
    fn outcome(&mut self, pending: &Pending) -> Outcome<String> {
        if pending.deed.is_empty() {
            return Ok(self.whole_text());
        }
        let is_new = pending.visits != self.visits;
        if let Some(problem) = self.page.problem.as_ref().filter(|_| is_new) {
            return Err(inline(problem));
        }
        let said = if self.said.is_empty() { String::new() } else { format!("\nA página diz: \"{}\"", self.said) };
        if is_new || pending.address != self.address() {
            let title = if self.page.title.is_empty() { self.address() } else { &self.page.title };
            return Ok(format!("Abriu \"{title}\"\n{}{said}", self.address()).trim_end().to_string());
        }
        if !self.status.is_empty() && self.said.is_empty() && pending.saved.is_empty() {
            return Err(inline(&self.status));
        }
        let after = self.clean_text();
        let (old, new) = reader::differences(&pending.before, &after);
        let is_news = |line: &&&str| pending.expected.is_empty() || !line.contains(&pending.expected[..]);
        let lines: Vec<String> = new.iter().filter(is_news).map(|line| format!("+ {}", line.trim_start_matches("- "))).chain(old.iter().filter(is_news).map(|line| format!("- {}", line.trim_start_matches("- ")))).collect();
        let mut deed = pending.deed.chars();
        let mut text: String = deed.next().into_iter().flat_map(char::to_uppercase).chain(deed).collect();
        text.push('.');
        if !lines.is_empty() {
            text.push_str(" Mudou na página:");
            lines.iter().take(MAX_LINES).for_each(|line| text.push_str(&format!("\n{line}")));
            if lines.len() > MAX_LINES {
                text.push_str(&format!("\n... e mais {} linhas; usa ler para ver tudo", lines.len() - MAX_LINES));
            }
        } else if self.page.scroll != pending.scroll {
            text.push_str(" A página saltou para outro sítio.");
        } else if pending.expected.is_empty() && said.is_empty() && pending.saved.is_empty() {
            text.push_str(match self.focus {
                Focus::Field(_) => " O cursor ficou lá.",
                _ => " Não mudou nada na página.",
            });
        }
        if !pending.saved.is_empty() {
            text = format!("{text} {}", pending.saved);
        }
        Ok(text + &said)
    }
}
