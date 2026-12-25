//! O programa mais pequeno: diz olá a quem se escrever a seguir ao nome dele.
#![no_std]
#![no_main]

#[macro_use]
mod system;

#[no_mangle]
fn main() {
    let mut name = system::arguments();
    if name.is_empty() {
        system::write("Como te chamas? ");
        name = system::read_line().unwrap_or_default();
    }
    println!("Olá, {}!", if name.is_empty() { "mundo" } else { &name });
}
