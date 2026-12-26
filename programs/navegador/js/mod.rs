//! O JavaScript do navegador, feito de raiz: percebe um programa (`lexer`, `parser`), passa-o a
//! instruções (`compiler`) e corre-as (`machine`). O que a linguagem traz está em `library`.
//! Nada disto sabe o que é uma página: quem a tem é que junta o resto.

pub mod bigint;
pub mod code;
pub mod compiler;
mod convert;
mod index;
mod lexer;
pub mod library;
pub mod machine;
mod modules;
pub mod names;
pub mod number;
pub mod objects;
pub mod parser;
pub mod regex;
mod tasks;
pub mod text;
mod tree;
pub mod value;
