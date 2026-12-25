//! Tenta fazer, uma de cada vez, tudo o que um programa não pode. Serve para
//! confirmar que só ele é que sofre.
#![no_std]
#![no_main]

#[macro_use]
mod system;

use core::arch::asm;
use system::{abi::*, call};

#[allow(unconditional_recursion)]
fn overflow(depth: u64) -> u64 {
    let here = core::hint::black_box([depth; 32]);
    core::hint::black_box(overflow(depth + 1)) + here[0]
}

fn poke(address: usize) {
    unsafe { asm!("str xzr, [{address}]", address = in(reg) address) };
}

#[no_mangle]
fn main() {
    static CONSTANT: u64 = 7;
    const KERNEL: u64 = 0x4010_0000;
    match system::arguments().as_str() {
        "nulo" => poke(0),
        "kernel" => poke(KERNEL as usize),
        "ler kernel" => unsafe { asm!("ldr {x}, [{address}]", address = in(reg) KERNEL, x = out(reg) _) },
        "codigo" => poke(main as fn() as usize),
        "constante" => poke(&raw const CONSTANT as usize),
        "saltar" => unsafe { asm!("br {address}", address = in(reg) KERNEL) },
        "dados" => {
            let instruction = 0xd65f_03c0u32; // ret
            unsafe { asm!("blr {address}", address = in(reg) &raw const instruction, clobber_abi("C")) };
        }
        "pilha" => {
            overflow(1);
        }
        "privilegiada" => unsafe { asm!("msr daifset, #2", "msr ttbr0_el1, xzr") },
        "brk" => unsafe { asm!("brk #1") },
        "panic" => panic!("de propósito"),
        "ciclo" => loop {
            core::hint::spin_loop();
        },
        "memoria" => {
            let mut blocks = 0;
            while call(MEMORY, [1 << 20, 0, 0, 0, 0, 0]) >= 0 {
                blocks += 1;
            }
            println!("parou aos {}", if blocks > 10 && blocks < 120 { "limites" } else { "números esquisitos" });
        }
        // Pedidos com argumentos impossíveis: o kernel recusa e continua.
        "pedidos" => {
            let own = &raw const CONSTANT as u64;
            let bad = [KERNEL, 0, own + (1 << 30), u64::MAX, u64::MAX - 4];
            for number in 1..40 {
                if number == READ_LINE || number == SLEEP {
                    continue;
                }
                for address in bad {
                    for len in [1, 4096, 1 << 40, u64::MAX] {
                        for other in [0, own, KERNEL, u64::MAX] {
                            call(number, [address, len, address, len, address, len]);
                            call(number, [address, len, other, 8, other, 8]);
                            call(number, [own, 8, address, len, address, len]);
                        }
                    }
                }
            }
            println!();
        }
        other => println!("não conheço essa: {other}"),
    }
    println!("ainda aqui estou");
}
