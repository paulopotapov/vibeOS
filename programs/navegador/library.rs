//! Favoritos e histórico do navegador, guardados em `/sites/`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const FOLDER: &str = "/sites";
pub const BOOKMARKS: &str = "/sites/favoritos.txt";
pub const HISTORY: &str = "/sites/historico.txt";
pub const MAX_HISTORY: usize = 100;

/// Remove separadores e quebras de linha de um endereço.
pub fn clean_url(url: &str) -> String {
    url.chars()
        .filter(|letter| !matches!(letter, '\t' | '\r' | '\n'))
        .collect::<String>()
        .trim()
        .into()
}

/// Troca separadores e quebras de linha por espaços num título.
pub fn clean_title(title: &str) -> String {
    title
        .chars()
        .map(|letter| if matches!(letter, '\t' | '\r' | '\n') { ' ' } else { letter })
        .collect::<String>()
        .trim()
        .into()
}

pub fn parse(text: &str) -> Vec<(String, String)> {
    text.split('\n')
        .filter_map(|line| line.split_once('\t'))
        .map(|(url, title)| (clean_url(url), clean_title(title)))
        .filter(|(url, _)| !url.is_empty())
        .collect()
}

pub fn format_entries(entries: &[(String, String)]) -> String {
    let mut out = String::new();
    for (url, title) in entries {
        let url = clean_url(url);
        if url.is_empty() {
            continue;
        }
        let title = clean_title(title);
        out.push_str(&format!("{url}\t{title}\n"));
    }
    out
}

/// Junta o endereço aos favoritos ou retira-o se já lá estiver. Devolve `true` se ficou guardado.
pub fn toggle(entries: &mut Vec<(String, String)>, url: &str, title: &str) -> bool {
    let url = clean_url(url);
    if url.is_empty() {
        return false;
    }
    let before = entries.len();
    entries.retain(|(other, _)| other != &url);
    if entries.len() != before {
        return false;
    }
    entries.insert(0, (url, clean_title(title)));
    true
}

/// Regista uma visita no topo do histórico, sem duplicar o último endereço e até `MAX_HISTORY`.
pub fn record(entries: &mut Vec<(String, String)>, url: &str, title: &str) {
    let url = clean_url(url);
    if url.is_empty() {
        return;
    }
    let title = clean_title(title);
    if let Some((first_url, first_title)) = entries.first_mut() {
        if first_url == &url {
            if !title.is_empty() {
                *first_title = title;
            }
            return;
        }
    }
    entries.insert(0, (url, title));
    entries.truncate(MAX_HISTORY);
}

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(letter),
        }
    }
    out
}

pub fn render_page(title: &str, empty: &str, entries: &[(String, String)], other_url: &str, other_label: &str) -> String {
    let heading = escape_html(title);
    let mut html = format!(
        "<title>{heading}</title><style>body{{font-family:sans-serif;max-width:760px;margin:24px auto;padding:0 16px}}h1{{margin:0 0 8px}}nav{{margin:0 0 18px}}li{{margin:8px 0}}small{{color:#666}}</style><h1>{heading}</h1><nav><a href=\"{}\">{}</a></nav>",
        escape_html(other_url),
        escape_html(other_label),
    );
    if entries.is_empty() {
        html.push_str(&format!("<p>{}</p>", escape_html(empty)));
        return html;
    }
    html.push_str("<ul>");
    for (url, entry_title) in entries {
        let label = if entry_title.is_empty() { url.as_str() } else { entry_title.as_str() };
        let href = escape_html(url);
        let text = escape_html(label);
        if label == url.as_str() {
            html.push_str(&format!("<li><a href=\"{href}\">{text}</a></li>"));
        } else {
            html.push_str(&format!("<li><a href=\"{href}\">{text}</a><br><small>{href}</small></li>"));
        }
    }
    html.push_str("</ul>");
    html
}
