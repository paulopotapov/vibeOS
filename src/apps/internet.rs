//! O navegador visto do lado do sistema: só o põe a correr, num programa à parte. O
//! que ele faz está em `programs/navegador.rs`.

use crate::canvas::{Canvas, Rect};
use alloc::vec::Vec;

use crate::program::{self, Ending};
use crate::rights::Rights;
use crate::{built_in, desktop, scheduler};

/// Se lhe derem um endereço ou um ficheiro, começa por aí.
pub extern "C" fn run(argument: usize) {
    let place = super::take_path(argument).unwrap_or_default();
    let started = built_in::find("navegador").map(|image| {
        program::start("navegador", image, &place, "/", Rights::built_in("navegador", &place, false, Vec::new()))
    });
    let Some(Ok((id, outcome))) = started else {
        return desktop::notify(format_args!("O Navegador nao cabe na memoria"));
    };
    scheduler::join(id);
    match outcome.get() {
        Ending::Failed(reason) => desktop::notify(format_args!("O Navegador parou: {}", reason.as_str())),
        Ending::Exited(0) | Ending::Killed => {}
        // Quase sempre é por falta de memória. Não se pode é fechar sem dizer nada.
        Ending::Exited(_) => desktop::notify(format_args!("O Navegador parou: a pagina pediu mais do que ele aguenta")),
    }
}

/// Um globo.
pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
    let radius = area.w * 5 / 16;
    canvas.circle(x, y, radius, 0xffffff);
    canvas.circle(x, y, radius - 2, 0x2f8fd0);
    for step in -20..20 {
        // Dois meridianos, um para cada lado.
        let bend = |step: i32| radius * (400 - step * step) / 400 / 2;
        let at = |step: i32| y + step * (radius - 1) / 20;
        for side in [-1, 1] {
            canvas.line((x + side * bend(step), at(step)), (x + side * bend(step + 1), at(step + 1)), 0xffffff);
        }
    }
    canvas.line((x - radius + 1, y), (x + radius - 1, y), 0xffffff);
    canvas.line((x, y - radius + 1), (x, y + radius - 1), 0xffffff);
}
