//! O leitor de PDF visto do lado do sistema: só o põe a correr, num programa à parte. O que
//! ele faz está em `programs/leitor.rs`. Não está na barra: aparece quando se abre um PDF.

use alloc::vec::Vec;

use crate::canvas::{Canvas, Rect};
use crate::program::{self, Ending};
use crate::rights::Rights;
use crate::{built_in, desktop, scheduler};

pub extern "C" fn run(argument: usize) {
    let argument = super::take_path(argument).unwrap_or_default();
    let path = argument.split_once('\n').map_or_else(|| argument.split_once("#page=").map_or(argument.as_str(), |(path, _)| path), |(path, _)| path);
    let bookmarks = alloc::format!("{path}.bookmarks");
    let named = Vec::from([bookmarks]);
    let started = built_in::find("leitor").map(|image| program::start("leitor", image, &argument, "/", Rights::built_in("leitor", &argument, false, named)));
    let Some(Ok((id, outcome))) = started else {
        return desktop::notify(format_args!("O Leitor nao cabe na memoria"));
    };
    scheduler::join(id);
    match outcome.get() {
        Ending::Failed(reason) => desktop::notify(format_args!("O Leitor parou: {}", reason.as_str())),
        Ending::Exited(0) | Ending::Killed => {}
        Ending::Exited(_) => desktop::notify(format_args!("O Leitor parou: o PDF pediu mais do que ele aguenta")),
    }
}

/// Uma folha com linhas e uma tira.
pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let sheet = Rect::new(area.x + area.w / 4, area.y + area.h / 6, area.w / 2, area.h * 2 / 3);
    canvas.rounded(sheet, 3, 0xffffff, 255);
    for line in 0..3 {
        canvas.fill(Rect::new(sheet.x + 5, sheet.y + 7 + 5 * line, sheet.w - 10 - 4 * (line % 2), 2), 0xb8bdcc);
    }
    canvas.fill(Rect::new(sheet.x, sheet.bottom() - 11, sheet.w, 6), 0xd8343a);
}
