//! O que quer dizer cada linha de uma nota: títulos, listas, tarefas, ligações e código.
//! Uma nota é um ficheiro de texto normal, com as marcas do Markdown.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Block {
    Text,
    /// A linha com ``` que abre ou fecha um bocado de código.
    Fence,
    Code,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    /// De 1, o maior, a 3.
    Title(u8),
    Item,
    /// Uma tarefa, e se já está feita.
    Task(bool),
    Quote,
    Rule,
    /// Uma imagem sozinha na linha, com o caminho dela.
    Picture(String),
    Fence,
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Look {
    pub bold: bool,
    pub code: bool,
    /// Uma marca, que só se vê na linha que se está a escrever.
    pub faint: bool,
    /// A ligação de que faz parte, em `Line::links`.
    pub link: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    pub letter: char,
    /// O lugar dela no que está escrito.
    pub column: usize,
    pub look: Look,
}

/// Para onde vai uma ligação.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Outra nota, pelo nome.
    Note(String),
    Address(String),
    File(String),
    Pdf(String, usize),
}

#[derive(Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    /// Letras de avanço, onde o texto começa. O que não couber na linha alinha por aqui.
    pub indent: usize,
    pub letters: Vec<Letter>,
    pub links: Vec<Target>,
}

/// O que é cada linha. Um bocado de código que ninguém fechou vai até ao fim.
pub fn blocks(lines: &[String]) -> Vec<Block> {
    let mut inside = false;
    lines
        .iter()
        .map(|line| {
            if line.trim_start().starts_with("```") {
                inside = !inside;
                Block::Fence
            } else if inside {
                Block::Code
            } else {
                Block::Text
            }
        })
        .collect()
}

/// As linhas do bocado de código de que esta faz parte, com as marcas, e a linguagem dele.
pub fn program_at(lines: &[String], blocks: &[Block], line: usize) -> Option<(Range<usize>, String)> {
    // Quantas marcas há até aqui diz se esta abre ou fecha.
    let fences = blocks[..=line].iter().filter(|block| **block == Block::Fence).count();
    if blocks[line] == Block::Text {
        return None;
    }
    let first = match blocks[line] {
        Block::Fence if fences % 2 == 1 => line,
        _ => blocks[..line].iter().rposition(|block| *block == Block::Fence)?,
    };
    let last = blocks[first + 1..].iter().position(|block| *block == Block::Fence).map_or(lines.len(), |count| first + 2 + count);
    let language = lines[first].trim_start().trim_start_matches('`').trim().to_lowercase();
    Some((first..last, language))
}

/// Separa a marca do princípio da linha: o que a linha é, onde acaba a marca e o avanço.
fn start(letters: &[char]) -> (Kind, usize) {
    let spaces = letters.iter().take_while(|letter| **letter == ' ').count();
    let rest = &letters[spaces..];
    let begins = |mark: &str| rest.len() >= mark.len() && rest.iter().zip(mark.chars()).all(|(a, b)| *a == b);
    let level = rest.iter().take_while(|letter| **letter == '#').count();
    if (1..=6).contains(&level) && rest.get(level) == Some(&' ') {
        return (Kind::Title(level.min(3) as u8), spaces + level + 1);
    }
    for (mark, done) in [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true)] {
        if begins(mark) {
            return (Kind::Task(done), spaces + mark.len());
        }
    }
    if begins("> ") {
        return (Kind::Quote, spaces + 2);
    }
    if rest.len() >= 3 && (rest.iter().all(|letter| *letter == '-') || rest.iter().all(|letter| *letter == '*')) {
        return (Kind::Rule, letters.len());
    }
    if begins("- ") || begins("* ") {
        return (Kind::Item, spaces + 2);
    }
    // Quatro espaços também querem dizer código.
    if spaces >= 4 && !rest.is_empty() {
        return (Kind::Code, 0);
    }
    (Kind::Text, 0)
}

/// Lê uma linha. Com `raw` ficam lá as marcas todas, para se poderem mudar.
pub fn read(text: &str, block: Block, raw: bool) -> Line {
    let source: Vec<char> = text.chars().collect();
    let plain = |look: Look, range: Range<usize>| range.map(|column| Letter { letter: source[column], column, look }).collect::<Vec<_>>();
    let code = Look { code: true, ..Look::default() };
    match block {
        Block::Code => return Line { kind: Kind::Code, indent: 0, letters: plain(code, 0..source.len()), links: Vec::new() },
        Block::Fence => {
            let from = if raw { 0 } else { source.len() };
            return Line { kind: Kind::Fence, indent: 0, letters: plain(Look { faint: true, ..code }, from..source.len()), links: Vec::new() };
        }
        Block::Text => {}
    }
    let (kind, mark) = start(&source);
    if kind == Kind::Code {
        return Line { kind, indent: 0, letters: plain(code, 0..source.len()), links: Vec::new() };
    }
    let bold = matches!(kind, Kind::Title(_));
    let mut line = Line { kind, indent: 0, letters: Vec::new(), links: Vec::new() };
    if raw {
        line.letters = plain(Look { faint: true, bold, ..Look::default() }, 0..mark);
    } else {
        // Uma caixa ocupa três letras; o avanço é o que estiver escrito.
        let spaces = source.iter().take_while(|letter| **letter == ' ').count();
        line.indent = match line.kind {
            Kind::Item | Kind::Quote => spaces + 2,
            Kind::Task(_) => spaces + 3,
            _ => 0,
        };
    }
    spans(&source, mark, bold, raw, &mut line);
    if !raw && line.kind == Kind::Text {
        if let Some(path) = picture(&source) {
            line.kind = Kind::Picture(path);
        }
    }
    line
}

/// O caminho de `![texto](caminho)`, se a linha for só isso.
fn picture(source: &[char]) -> Option<String> {
    let text: String = source.iter().collect();
    let (_, path) = text.trim().strip_prefix("![")?.strip_suffix(')')?.split_once("](")?;
    (!path.is_empty() && !path.contains(')')).then(|| path.to_string())
}

fn pdf_reference(source: &[char], at: usize) -> Option<(Range<usize>, Target, usize)> {
    let words = |range: Range<usize>| source[range].iter().collect::<String>();
    for separator in [" — página ", " - página ", "#page="] {
        let Some(middle) = find(source, at, separator).filter(|middle| *middle > at) else { continue };
        let path_end = middle;
        let page_from = middle + separator.chars().count();
        let mut page_end = page_from;
        while source.get(page_end).is_some_and(|letter| letter.is_ascii_digit()) {
            page_end += 1;
        }
        if page_end == page_from {
            continue;
        }
        let path = words(at..path_end).trim().trim_end_matches('#').to_string();
        let page = words(page_from..page_end).parse::<usize>().ok().filter(|page| *page > 0)?;
        if path.to_lowercase().ends_with(".pdf") {
            return Some((at..page_end, Target::Pdf(path, page), page_end));
        }
    }
    None
}

fn find(source: &[char], from: usize, wanted: &str) -> Option<usize> {
    let wanted: Vec<char> = wanted.chars().collect();
    (from..source.len()).find(|at| source[*at..].starts_with(&wanted))
}

/// Para onde vai `[texto](alvo)`.
fn target(text: &str) -> Target {
    let text = text.trim();
    if text.starts_with("http://") || text.starts_with("https://") {
        Target::Address(text.to_string())
    } else {
        Target::File(text.to_string())
    }
}

/// O texto a seguir à marca, com negrito, código e ligações.
fn spans(source: &[char], from: usize, bold: bool, raw: bool, line: &mut Line) {
    let mut at = from;
    let mut strong = false;
    let look = |strong: bool| Look { bold: bold || strong, ..Look::default() };
    let begins = |at: usize, mark: &str| source.len() >= at + mark.len() && mark.chars().zip(&source[at..]).all(|(a, b)| a == *b);
    let mut put = |range: Range<usize>, look: Look| {
        if raw || !look.faint {
            line.letters.extend(range.map(|column| Letter { letter: source[column], column, look }));
        }
    };
    while at < source.len() {
        let now = look(strong);
        let faint = Look { faint: true, ..now };
        if begins(at, "**") && (strong || find(source, at + 3, "**").is_some()) {
            put(at..at + 2, faint);
            strong = !strong;
            at += 2;
            continue;
        }
        if let Some(end) = (source[at] == '`').then(|| find(source, at + 1, "`")).flatten().filter(|end| *end > at + 1) {
            put(at..at + 1, faint);
            put(at + 1..end, Look { code: true, ..now });
            put(end..end + 1, faint);
            at = end + 1;
            continue;
        }
        // Onde está o texto da ligação, para onde ela vai e onde acaba tudo.
        let words = |range: Range<usize>| source[range].iter().collect::<String>();
        let link = if let Some(reference) = pdf_reference(source, at) {
            Some(reference)
        } else if begins(at, "[[") {
            find(source, at + 2, "]]").filter(|end| *end > at + 2).map(|end| (at + 2..end, Target::Note(words(at + 2..end).trim().to_string()), end + 2))
        } else if source[at] == '[' {
            find(source, at + 1, "](").filter(|end| *end > at + 1 && !source[at + 1..*end].contains(&'[')).and_then(|middle| {
                let end = find(source, middle + 2, ")").filter(|end| *end > middle + 2)?;
                Some((at + 1..middle, target(&words(middle + 2..end)), end + 1))
            })
        } else if begins(at, "http://") || begins(at, "https://") {
            let mut end = source[at..].iter().position(|letter| matches!(letter, ' ' | ')' | '>' | '"')).map_or(source.len(), |count| at + count);
            // A pontuação do fim é da frase.
            while matches!(source[end - 1], '.' | ',' | ';' | ':' | '!' | '?') {
                end -= 1;
            }
            Some((at..end, target(&words(at..end)), end))
        } else {
            None
        };
        match link {
            Some((text, target, end)) => {
                put(at..text.start, faint);
                put(text.clone(), Look { link: Some(line.links.len()), ..now });
                put(text.end..end, faint);
                line.links.push(target);
                at = end;
            }
            None => {
                put(at..at + 1, now);
                at += 1;
            }
        }
    }
}

/// Parte uma linha em bocados que caibam em `width` letras, sempre que possível num espaço.
/// Há sempre pelo menos um.
pub fn wrap(letters: &[Letter], width: usize) -> Vec<Range<usize>> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut from = 0;
    while letters.len() - from > width {
        let space = letters[from..=from + width].iter().rposition(|letter| letter.letter == ' ').filter(|at| *at > 0);
        // O espaço onde se parte fica no fim da linha de cima.
        let to = space.map_or(from + width, |at| from + at + 1);
        rows.push(from..to);
        from = to;
    }
    rows.push(from..letters.len());
    rows
}

/// Com que começa a linha a seguir a esta, quando se carrega em Enter. `Some("")` quer dizer
/// que esta só tem a marca, e que a lista acabou.
pub fn next_mark(line: &str) -> Option<String> {
    let letters: Vec<char> = line.chars().collect();
    let spaces = letters.iter().take_while(|letter| **letter == ' ').count();
    let (mark, end) = match start(&letters) {
        (Kind::Task(_), end) => ("- [ ] ".to_string(), end),
        (Kind::Item | Kind::Quote, end) => (letters[spaces..end].iter().collect(), end),
        _ => {
            let digits = letters[spaces..].iter().take_while(|letter| letter.is_ascii_digit()).count();
            if digits == 0 || digits > 6 || letters.get(spaces + digits) != Some(&'.') || letters.get(spaces + digits + 1) != Some(&' ') {
                return None;
            }
            let number: u32 = line[spaces..spaces + digits].parse().ok()?;
            (alloc::format!("{}. ", number + 1), spaces + digits + 2)
        }
    };
    if letters[end..].iter().all(|letter| *letter == ' ') {
        return Some(String::new());
    }
    Some(alloc::format!("{:spaces$}{mark}", ""))
}

/// Põe uma marca no princípio da linha, ou tira-a se já lá estiver. Substitui a que houver.
pub fn with_mark(line: &str, mark: &str) -> String {
    let letters: Vec<char> = line.chars().collect();
    let spaces = letters.iter().take_while(|letter| **letter == ' ').count();
    let end = match start(&letters) {
        (Kind::Title(_) | Kind::Item | Kind::Task(_) | Kind::Quote, end) => end,
        _ => spaces,
    };
    let old: String = letters[spaces..end].iter().collect();
    let text: String = letters[end..].iter().collect();
    let new = if old == mark { "" } else { mark };
    alloc::format!("{:spaces$}{new}{text}", "")
}

/// O que se deve trocar para marcar uma tarefa como feita, ou por fazer.
pub fn tick(line: &str) -> Option<(usize, &'static str)> {
    let letters: Vec<char> = line.chars().collect();
    let (Kind::Task(done), end) = start(&letters) else { return None };
    Some((end - 3, if done { " " } else { "x" }))
}

/// Tarefas feitas, e quantas há ao todo.
pub fn progress(text: &str) -> (usize, usize) {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let mut count = (0, 0);
    for (line, block) in lines.iter().zip(blocks(&lines)) {
        if let (Block::Text, (Kind::Task(done), _)) = (block, start(&line.chars().collect::<Vec<_>>())) {
            count = (count.0 + usize::from(done), count.1 + 1);
        }
    }
    count
}

/// Os nomes das notas para onde este texto tem ligações.
pub fn linked(text: &str) -> Vec<String> {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let mut names: Vec<String> = Vec::new();
    for (line, block) in lines.iter().zip(blocks(&lines)) {
        for link in read(line, block, true).links {
            if let Target::Note(name) = link {
                if !names.iter().any(|other| same_name(other, &name)) {
                    names.push(name);
                }
            }
        }
    }
    names
}

pub fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// O texto com as ligações para `old` a irem para `new`. `None` se não havia nenhuma.
pub fn renamed(text: &str, old: &str, new: &str) -> Option<String> {
    let mut changed = false;
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("[[") {
        result.push_str(before);
        result.push_str("[[");
        rest = after;
        if let Some((name, _)) = after.split_once("]]").filter(|(name, _)| same_name(name.trim(), old)) {
            result.push_str(new);
            rest = &after[name.len()..];
            changed = true;
        }
    }
    result.push_str(rest);
    changed.then_some(result)
}

/// Se um texto tem todas estas palavras, sem ligar a maiúsculas.
pub fn matches(text: &str, wanted: &str) -> bool {
    let text = text.to_lowercase();
    wanted.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        read(text, Block::Text, false).letters.iter().map(|letter| letter.letter).collect()
    }

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(String::from).collect()
    }

    #[test]
    fn marks_disappear_unless_raw() {
        for (text, kind, indent, wanted) in [
            ("# Olá", Kind::Title(1), 0, "Olá"),
            ("##### Olá", Kind::Title(3), 0, "Olá"),
            ("#Olá", Kind::Text, 0, "#Olá"),
            ("- pão", Kind::Item, 2, "pão"),
            ("  * leite", Kind::Item, 4, "leite"),
            ("- [ ] ir às compras", Kind::Task(false), 3, "ir às compras"),
            ("- [x] já fui", Kind::Task(true), 3, "já fui"),
            ("> alguém disse", Kind::Quote, 2, "alguém disse"),
            ("---", Kind::Rule, 0, ""),
            ("a **b c** d", Kind::Text, 0, "a b c d"),
            ("2 ** 3", Kind::Text, 0, "2 ** 3"),
            ("usa `x**y` assim", Kind::Text, 0, "usa x**y assim"),
            ("    let a = **b**", Kind::Code, 0, "    let a = **b**"),
            ("", Kind::Text, 0, ""),
        ] {
            let line = read(text, Block::Text, false);
            assert_eq!((line.kind, line.indent, shown(text).as_str()), (kind, indent, wanted), "{text}");
            let raw = read(text, Block::Text, true);
            assert_eq!(raw.letters.iter().map(|letter| letter.letter).collect::<String>(), text);
            assert!(raw.letters.iter().enumerate().all(|(index, letter)| letter.column == index));
        }
    }

    #[test]
    fn links_know_where_they_go() {
        let line = read("vê [[Compras]] e [isto](jogo.vibe), ou https://a.pt/b.", Block::Text, false);
        assert_eq!(line.links, [Target::Note("Compras".into()), Target::File("jogo.vibe".into()), Target::Address("https://a.pt/b".into())]);
        assert_eq!(shown("vê [[Compras]] e [isto](jogo.vibe), ou https://a.pt/b."), "vê Compras e isto, ou https://a.pt/b.");
        assert_eq!(line.letters.iter().filter(|letter| letter.look.link == Some(1)).count(), 4);
        for broken in ["[[", "[[]]", "[a", "[a](", "[a]()", "a[0] b[1](x"] {
            assert!(read(broken, Block::Text, false).links.is_empty(), "{broken}");
            assert_eq!(shown(broken), broken);
        }
        assert_eq!(read("![eu](foto.png)", Block::Text, false).kind, Kind::Picture("foto.png".into()));
        assert_eq!(read("![eu](foto.png)", Block::Text, true).kind, Kind::Text);
    }

    #[test]
    fn code_is_left_alone() {
        let text = lines("a\n```vibe\n# b\n```\nc\n```\nd");
        let blocks = blocks(&text);
        assert_eq!(blocks, [Block::Text, Block::Fence, Block::Code, Block::Fence, Block::Text, Block::Fence, Block::Code]);
        for line in 1..4 {
            assert_eq!(program_at(&text, &blocks, line), Some((1..4, "vibe".into())));
        }
        assert_eq!(program_at(&text, &blocks, 6), Some((5..7, String::new())));
        assert_eq!(program_at(&text, &blocks, 4), None);
        assert_eq!(read(&text[2], Block::Code, false).kind, Kind::Code);
    }

    #[test]
    fn long_lines_break_at_spaces() {
        let rows = |text: &str, width| wrap(&read(text, Block::Text, true).letters, width).into_iter().map(|row| text[row].to_string()).collect::<Vec<_>>();
        assert_eq!(rows("um dois tres", 7), ["um dois ", "tres"]);
        assert_eq!(rows("um dois tres", 6), ["um ", "dois ", "tres"]);
        assert_eq!(rows("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(rows("", 3), [""]);
        assert_eq!(rows("abc", 3), ["abc"]);
    }

    #[test]
    fn lists_go_on() {
        for (line, wanted) in [
            ("- pão", Some("- ")),
            ("  - [x] feito", Some("  - [ ] ")),
            ("9. nove", Some("10. ")),
            ("- ", Some("")),
            ("- [ ] ", Some("")),
            ("olá", None),
            ("2. ", Some("")),
            ("1.5 kg", None),
        ] {
            assert_eq!(next_mark(line).as_deref(), wanted, "{line}");
        }
        assert_eq!(with_mark("olá", "# "), "# olá");
        assert_eq!(with_mark("# olá", "# "), "olá");
        assert_eq!(with_mark("  - olá", "- [ ] "), "  - [ ] olá");
        assert_eq!(tick("  - [x] olá"), Some((5, " ")));
        assert_eq!(tick("- [ ] olá"), Some((3, "x")));
        assert_eq!(progress("- [ ] a\n- [x] b\n```\n- [x] c\n```"), (1, 2));
    }

    #[test]
    fn renaming_a_note_changes_the_links() {
        assert_eq!(linked("[[A]] [[b]] [[a]]\n```\n[[c]]\n```"), ["A", "b"]);
        assert_eq!(renamed("vê [[casa]], [[ Casa ]] e [[Casas]] [[", "Casa", "Lar").as_deref(), Some("vê [[Lar]], [[Lar]] e [[Casas]] [["));
        assert_eq!(renamed("nada", "Casa", "Lar"), None);
        assert!(matches("Lista de Compras", "compras lista") && !matches("Lista", "compras"));
    }
}
