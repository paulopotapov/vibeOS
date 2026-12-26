//! As letras que vêm com o vibeOS, para as páginas e os PDFs que não trazem as deles. Medem o
//! mesmo que as que quase todos os computadores têm (Arial, Times e Courier), e por isso cada
//! linha acaba onde quem fez a página contava.

/// O ficheiro com este nome. Os sinais são para as letras que faltam nas outras.
pub fn data(name: &str) -> &'static [u8] {
    match name {
        "sans" => include_bytes!("../../letras/sans.woff"),
        "sans-bold" => include_bytes!("../../letras/sans-bold.woff"),
        "serif" => include_bytes!("../../letras/serif.woff"),
        "serif-bold" => include_bytes!("../../letras/serif-bold.woff"),
        "serif-italic" => include_bytes!("../../letras/serif-italic.woff"),
        "mono" => include_bytes!("../../letras/mono.woff"),
        "mono-bold" => include_bytes!("../../letras/mono-bold.woff"),
        _ => include_bytes!("../../letras/signs.woff"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Sans,
    Serif,
    Mono,
    /// As dos menus e das janelas, feitas de riscos.
    Lines,
}

/// Quais das nossas fazem as vezes desta família. Nada se for uma que só o site conhece.
pub fn kind(family: &str) -> Option<Kind> {
    Some(match family {
        "sans-serif" | "system-ui" | "ui-sans-serif" | "ui-rounded" | "cursive" | "fantasy" | "arial" | "helvetica" | "helvetica neue" | "liberation sans" | "arimo" | "verdana" | "tahoma" | "segoe ui" | "-apple-system" | "blinkmacsystemfont" => Kind::Sans,
        "serif" | "ui-serif" | "times" | "times new roman" | "liberation serif" | "tinos" | "georgia" | "garamond" | "palatino" | "cambria" | "baskerville" => Kind::Serif,
        "monospace" | "ui-monospace" | "courier" | "courier new" | "liberation mono" | "cousine" | "consolas" | "menlo" | "monaco" | "lucida console" => Kind::Mono,
        "vibeos" => Kind::Lines,
        _ => return None,
    })
}

/// O ficheiro que serve, e se é preciso engrossá-lo ou incliná-lo à mão.
pub fn choose(kind: Kind, is_bold: bool, is_slanted: bool) -> (&'static str, bool, bool) {
    match (kind, is_bold, is_slanted) {
        (Kind::Serif, _, true) => ("serif-italic", is_bold, false),
        (Kind::Serif, true, _) => ("serif-bold", false, false),
        (Kind::Serif, ..) => ("serif", false, false),
        (Kind::Mono, true, _) => ("mono-bold", false, is_slanted),
        (Kind::Mono, ..) => ("mono", false, is_slanted),
        (_, true, _) => ("sans-bold", false, is_slanted),
        _ => ("sans", false, is_slanted),
    }
}
