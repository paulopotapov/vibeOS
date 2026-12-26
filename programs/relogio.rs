//! Um relógio de ponteiros numa janela.
#![no_std]
#![no_main]

#[macro_use]
mod system;

use system::{abi, Window};

/// Seno de um ângulo em sessenta avos de volta, vezes 1000.
fn sine(step: i32) -> i32 {
    const QUARTER: [i32; 16] = [0, 105, 208, 309, 407, 500, 588, 669, 743, 809, 866, 914, 951, 978, 995, 1000];
    let step = step.rem_euclid(60) as usize;
    match step {
        0..=15 => QUARTER[step],
        16..=30 => QUARTER[30 - step],
        31..=45 => -QUARTER[step - 30],
        _ => -QUARTER[60 - step],
    }
}

fn hand(window: &Window, center: (i32, i32), step: i32, length: i32, width: i32, color: u32) {
    let end = (center.0 + sine(step) * length / 1000, center.1 - sine(step + 15) * length / 1000);
    for dx in 0..width {
        for dy in 0..width {
            let (dx, dy) = (dx - width / 2, dy - width / 2);
            window.line((center.0 + dx, center.1 + dy), (end.0 + dx, end.1 + dy), color);
        }
    }
}

#[no_mangle]
fn main() {
    let Ok(mut window) = Window::open("Relógio", 300, 320) else {
        println!("O relógio precisa do ambiente de trabalho.");
        return;
    };
    loop {
        let now = (system::local(system::date()) % 86_400) as i32;
        let (hour, minute, second) = (now / 3_600, now / 60 % 60, now % 60);
        let center = (window.width / 2, (window.height - 30) / 2);
        let radius = center.0.min(center.1) - 10;
        window.fill(0, 0, window.width, window.height, 0x1e212c);
        window.circle(center.0, center.1, radius, 0x2a2e3d);
        window.circle(center.0, center.1, radius - 6, 0x14161f);
        for mark in 0..60 {
            let big = mark % 5 == 0;
            let at = |distance: i32| (center.0 + sine(mark) * distance / 1000, center.1 - sine(mark + 15) * distance / 1000);
            let (x, y) = at(radius - 16);
            window.circle(x, y, if big { 3 } else { 1 }, if big { 0xe6e8f0 } else { 0x555b72 });
        }
        hand(&window, center, hour % 12 * 5 + minute / 12, radius * 5 / 10, 5, 0xe6e8f0);
        hand(&window, center, minute, radius * 7 / 10, 3, 0xe6e8f0);
        hand(&window, center, second, radius * 8 / 10, 1, 0xff6b6b);
        window.circle(center.0, center.1, 5, 0xff6b6b);
        let text = alloc::format!("{hour:02}:{minute:02}:{second:02}");
        window.text(center.0 - 40, window.height - 30, 20, 0xe6e8f0, &text);
        window.show();
        if let Some((abi::EVENT_CLOSE, ..)) = window.wait(200) {
            return;
        }
    }
}

extern crate alloc;
