//! O programa mais pequeno: diz olá a quem se escrever a seguir ao nome dele.
#![no_std]
#![no_main]

#[macro_use]
mod vibe;

#[no_mangle]
fn main() {
    let mut name = vibe::arguments();
    if name.is_empty() {
        vibe::write("Como te chamas? ");
        name = vibe::read_line().unwrap_or_default();
    }
    println!("Olá, {}!", if name.is_empty() { "mundo" } else { &name });
}
