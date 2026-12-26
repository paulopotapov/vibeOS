//! As letras do vibeOS, desenhadas de raiz. Cada uma é uma lista de traços de
//! caneta numa grelha de 10 por 20, que se pode pintar em qualquer tamanho.
//!
//! `M x y` levanta a caneta e pousa-a noutro sítio; `L x y` risca até lá;
//! `Q cx cy x y` faz uma curva puxada para (cx, cy); `A x y rx ry de até` é um
//! arco, em graus, com o zero à direita e o 90 em baixo; `O x y rx ry` é uma
//! elipse inteira. As maiúsculas vão de 4 a 15, as minúsculas começam em 8 e as
//! pernas descem até 19.

use alloc::vec;
use alloc::vec::Vec;

use crate::maths;

fn strokes(letter: char) -> Option<&'static str> {
    Some(match letter {
        ' ' | '\u{a0}' => "",
        'A' => "M2 15 L5 4 L8 15 M3.1 11 L6.9 11",
        'B' => "M2 15 L2 4 L5 4 A5 6.6 2.6 2.6 -90 90 L2 9.2 M5 9.2 A5 12.1 3 2.9 -90 90 L2 15",
        'C' => "A5.2 9.5 3.3 5.5 50 310",
        'D' => "M2 15 L2 4 L4.4 4 A4.4 9.5 3.7 5.5 -90 90 L2 15",
        'E' => "M7.8 4 L2.2 4 L2.2 15 L7.8 15 M2.2 9.3 L7 9.3",
        'F' => "M7.8 4 L2.2 4 L2.2 15 M2.2 9.3 L7 9.3",
        'G' => "M5.4 9.9 L8.3 9.9 A5.1 9.5 3.2 5.5 4 310",
        'H' => "M2 4 L2 15 M8 4 L8 15 M2 9.3 L8 9.3",
        'I' => "M5 4 L5 15 M2.8 4 L7.2 4 M2.8 15 L7.2 15",
        'J' => "M3.8 4 L7.2 4 L7.2 11.6 A4.7 11.6 2.5 3.4 0 165",
        'K' => "M2.2 4 L2.2 15 M8 4 L2.2 10.4 M4.4 8.2 L8.1 15",
        'L' => "M2.4 4 L2.4 15 L8 15",
        'M' => "M1.6 15 L1.6 4 L5 10.8 L8.4 4 L8.4 15",
        'N' => "M2 15 L2 4 L8 15 L8 4",
        'O' => "O5 9.5 3.3 5.5",
        'P' => "M2.2 15 L2.2 4 L4.9 4 A4.9 7.1 3 3.1 -90 90 L2.2 10.2",
        'Q' => "O5 9.5 3.3 5.5 M5.6 12.2 L8.2 16.6",
        'R' => "M2.2 15 L2.2 4 L4.9 4 A4.9 7.1 3 3.1 -90 90 L2.2 10.2 M5 10.2 L8.1 15",
        'S' => "A5 6.7 2.7 2.7 325 90 A5 12.2 2.9 2.8 -90 148",
        'T' => "M1.6 4 L8.4 4 M5 4 L5 15",
        'U' => "M2 4 L2 11.4 A5 11.4 3 3.6 180 0 L8 4",
        'V' => "M1.7 4 L5 15 L8.3 4",
        'W' => "M1.2 4 L3 15 L5 7.2 L7 15 L8.8 4",
        'X' => "M2 4 L8 15 M8 4 L2 15",
        'Y' => "M1.7 4 L5 9.8 L8.3 4 M5 9.8 L5 15",
        'Z' => "M2.1 4 L7.9 4 L2.1 15 L7.9 15",
        'a' => "O4.8 11.5 2.8 3.5 M7.6 8 L7.6 15",
        'b' => "M2.4 4 L2.4 15 O5.2 11.5 2.8 3.5",
        'c' => "A5.3 11.5 3 3.5 48 312",
        'd' => "M7.6 4 L7.6 15 O4.8 11.5 2.8 3.5",
        'e' => "M2.1 11.4 L7.9 11.4 A5 11.5 2.9 3.5 0 -312",
        'f' => "M4.4 15 L4.4 6.8 A7 6.8 2.6 2.8 180 285 M2.4 8.4 L7.3 8.4",
        'g' => "O4.8 11.5 2.8 3.5 M7.6 8 L7.6 16 A4.8 16 2.8 3 0 150",
        'h' => "M2.4 4 L2.4 15 M2.4 11 A5 11 2.6 3 180 360 L7.6 15",
        'i' => "M3 8 L5.2 8 L5.2 15 M2.8 15 L7.6 15 M5.1 4.6 L5.1 4.7",
        'ı' => "M3 8 L5.2 8 L5.2 15 M2.8 15 L7.6 15",
        'j' => "M3.6 8 L6.2 8 L6.2 16.2 A3.8 16.2 2.4 2.8 0 140 M6.1 4.6 L6.1 4.7",
        'k' => "M2.6 4 L2.6 15 M7.5 8 L2.6 12.3 M4.6 10.6 L7.8 15",
        'l' => "M3 4 L5.2 4 L5.2 12.8 A7.4 12.8 2.2 2.2 180 90",
        'm' => "M1.4 8 L1.4 15 M1.4 10 A3.2 10 1.8 2 180 360 L5 15 M5 10 A6.8 10 1.8 2 180 360 L8.6 15",
        'n' => "M2.4 8 L2.4 15 M2.4 11 A5 11 2.6 3 180 360 L7.6 15",
        'o' => "O5 11.5 3 3.5",
        'p' => "M2.4 8 L2.4 19 O5.2 11.5 2.8 3.5",
        'q' => "M7.6 8 L7.6 19 O4.8 11.5 2.8 3.5",
        'r' => "M3 8 L3 15 M3 11.2 A6 11.2 3 3.2 180 300",
        's' => "A5 9.7 2.5 1.7 335 90 A5 13.2 2.7 1.8 -90 155",
        't' => "M4.4 4.8 L4.4 12.4 A7 12.4 2.6 2.6 180 75 M2.4 8 L7.4 8",
        'u' => "M2.4 8 L2.4 12 A5 12 2.6 3 180 0 M7.6 8 L7.6 15",
        'v' => "M2 8 L5 15 L8 8",
        'w' => "M1.2 8 L3.1 15 L5 9.6 L6.9 15 L8.8 8",
        'x' => "M2.2 8 L7.8 15 M7.8 8 L2.2 15",
        'y' => "M2 8 L5.1 15.2 M8 8 L4.4 17 Q3.8 18.8 2.2 18.8",
        'z' => "M2.4 8 L7.6 8 L2.4 15 L7.6 15",
        '0' => "O5 9.5 3.1 5.5 M3.8 11.6 L6.2 7.4",
        '1' => "M2.6 6.4 L5.2 4 L5.2 15 M2.6 15 L7.8 15",
        '2' => "A5 7 2.8 3 195 400 L2.2 15 L8 15",
        '3' => "A4.9 6.7 2.6 2.7 205 450 A4.9 12.1 3 2.9 -90 155",
        '4' => "M6.6 15 L6.6 4 L1.8 11.7 L8.4 11.7",
        '5' => "M7.5 4 L3 4 L2.6 9.3 A4.8 11.5 3.1 3.5 222 510",
        '6' => "O5 11.6 2.9 3.4 M2.1 11.6 Q2.2 6 7 4.1",
        '7' => "M2 4 L8 4 L4 15",
        '8' => "O5 6.7 2.5 2.7 O5 12.2 3 2.8",
        '9' => "O5 7.4 2.9 3.4 M7.9 7.4 Q7.8 13 3 14.9",
        '!' => "M5 4 L5 11 M5 14.6 L5 14.7",
        '"' => "M3.6 4 L3.6 7.2 M6.4 4 L6.4 7.2",
        '#' => "M3.9 5 L2.9 14 M7.1 5 L6.1 14 M2 8 L8.4 8 M1.6 11.2 L8 11.2",
        '$' => "A5 7.3 2.6 2.2 330 90 A5 11.7 2.8 2.2 -90 150 M5 3.2 L5 15.8",
        '%' => "O3.1 6 1.5 1.9 O6.9 13 1.5 1.9 M7.8 4.5 L2.2 14.5",
        '&' => "O4.6 6.3 1.9 2.3 M3.3 8 L8.3 15 M3.6 8.6 A4.5 11.9 2.7 3.1 245 5",
        '\'' => "M5 4 L5 7.2",
        '(' => "A8.4 9.8 4.6 7.6 232 128",
        ')' => "A1.6 9.8 4.6 7.6 -52 52",
        '*' => "M5 4.8 L5 11 M2.3 6.3 L7.7 9.5 M7.7 6.3 L2.3 9.5",
        '+' => "M5 6.6 L5 13 M1.8 9.8 L8.2 9.8",
        ',' => "M5.4 14.4 L4.4 17",
        '-' => "M2.4 9.8 L7.6 9.8",
        '.' => "M5 14.6 L5 14.7",
        '/' => "M7.8 3.4 L2.2 16.2",
        ':' => "M5 9.2 L5 9.3 M5 14.5 L5 14.6",
        ';' => "M5 9.2 L5 9.3 M5.4 14.4 L4.4 17",
        '<' => "M7.8 5.6 L2.4 9.8 L7.8 14",
        '=' => "M2 8 L8 8 M2 11.6 L8 11.6",
        '>' => "M2.2 5.6 L7.6 9.8 L2.2 14",
        '?' => "A5 6.7 2.7 2.7 190 410 L5 9.6 L5 11.2 M5 14.6 L5 14.7",
        '@' => "O5.4 10.4 1.7 2.4 M7.1 8 L7.1 11.6 Q7.4 13 8.6 12 A5 10 3.9 5.8 -4 -305",
        '[' => "M7 3.4 L4 3.4 L4 16.2 L7 16.2",
        '\\' => "M2.2 3.4 L7.8 16.2",
        ']' => "M3 3.4 L6 3.4 L6 16.2 L3 16.2",
        '^' => "M2.4 8.2 L5 4 L7.6 8.2",
        '_' => "M1 17.4 L9 17.4",
        '`' => "M4 3.8 L5.8 6.2",
        '{' => "M7.2 3.4 Q4.8 3.4 4.8 6 L4.8 7.6 Q4.8 9.8 2.8 9.8 Q4.8 9.8 4.8 12 L4.8 13.6 Q4.8 16.2 7.2 16.2",
        '|' => "M5 3 L5 17",
        '}' => "M2.8 3.4 Q5.2 3.4 5.2 6 L5.2 7.6 Q5.2 9.8 7.2 9.8 Q5.2 9.8 5.2 12 L5.2 13.6 Q5.2 16.2 2.8 16.2",
        '~' => "M1.8 10.8 Q3.4 7.8 5 9.8 Q6.6 11.8 8.2 8.8",
        '´' => "M4.4 6.2 L6.2 3.8",
        '¨' => "M3.4 4.8 L3.4 4.9 M6.6 4.8 L6.6 4.9",
        '€' => "A6 9.5 2.9 5.2 52 308 M1.6 8 L6.2 8 M1.6 11 L6.2 11",
        '£' => "A6 7 2.4 3 330 180 L3.6 13 Q3.6 15 2.2 15 L8 15 M2 10 L6.4 10",
        '§' => "A5 6 2.2 2 330 100 A5 10 2.4 2 -180 80 A5 13.8 2.2 2 -100 150",
        'º' => "O5 6.6 2 2.6 M3.2 11 L6.8 11",
        'ª' => "O4.8 6.6 1.9 2.4 M6.7 4.2 L6.7 9 M3.2 11 L6.8 11",
        '°' => "O5 6 2 2",
        '«' => "M4.6 7.4 L2.2 10.2 L4.6 13 M7.8 7.4 L5.4 10.2 L7.8 13",
        '»' => "M2.2 7.4 L4.6 10.2 L2.2 13 M5.4 7.4 L7.8 10.2 L5.4 13",
        '·' => "M5 9.8 L5 9.9",
        '•' => "O5 9.8 1 1 O5 9.8 0.3 0.3",
        '…' => "M2 14.6 L2 14.7 M5 14.6 L5 14.7 M8 14.6 L8 14.7",
        '–' => "M1.6 9.8 L8.4 9.8",
        '—' => "M0.4 9.8 L9.6 9.8",
        '×' => "M2.4 7 L7.6 12.4 M7.6 7 L2.4 12.4",
        '÷' => "M1.8 9.8 L8.2 9.8 M5 6.6 L5 6.7 M5 13 L5 13.1",
        'π' => "M1.8 8.4 L8.4 8.4 M3.9 8.4 L3.3 15 M6.6 8.4 L6.6 13.2 A8.2 13.2 1.6 1.8 180 90",
        '√' => "M1 10.4 L2.6 10 L4.4 15.4 L7.6 4 L9.4 4",
        '←' => "M8.4 9.8 L1.6 9.8 M4.4 6.8 L1.6 9.8 L4.4 12.8",
        '→' => "M1.6 9.8 L8.4 9.8 M5.6 6.8 L8.4 9.8 L5.6 12.8",
        '↑' => "M5 15 L5 4.6 M2 8 L5 4.6 L8 8",
        '↓' => "M5 4.6 L5 15 M2 11.6 L5 15 L8 11.6",
        '‘' => "M4.6 7 L5.6 4.2",
        '’' => "M5.6 4 L4.6 6.8",
        '“' => "M3 7 L4 4.2 M6 7 L7 4.2",
        '”' => "M4 4 L3 6.8 M7 4 L6 6.8",
        '▶' | '►' => "M2.4 5.6 L8 9.8 L2.4 14 L2.4 5.6 M3.1 7.2 L6.6 9.8 L3.1 12.4 L3.1 7.2 M3.8 8.8 L5.2 9.8 L3.8 10.8 L3.8 8.8",
        '◀' | '◄' => "M7.6 5.6 L2 9.8 L7.6 14 L7.6 5.6 M6.9 7.2 L3.4 9.8 L6.9 12.4 L6.9 7.2 M6.2 8.8 L4.8 9.8 L6.2 10.8 L6.2 8.8",
        '▲' => "M5 6 L8.6 13 L1.4 13 L5 6 M5 7.8 L7.2 12.1 L2.8 12.1 L5 7.8 M5 9.5 L5.9 11.2 L4.1 11.2 L5 9.5",
        '▼' => "M1.4 6.6 L8.6 6.6 L5 13.6 L1.4 6.6 M2.8 7.5 L7.2 7.5 L5 11.8 L2.8 7.5 M4.1 8.3 L5.9 8.3 L5 10.1 L4.1 8.3",
        '▸' | '‣' => "M3.4 7 L7 9.8 L3.4 12.6 L3.4 7 M3.9 8.1 L6.1 9.8 L3.9 11.5 L3.9 8.1 M4.3 9.1 L5.2 9.8 L4.3 10.5 L4.3 9.1",
        '◂' => "M6.6 7 L3 9.8 L6.6 12.6 L6.6 7 M6.1 8.1 L3.9 9.8 L6.1 11.5 L6.1 8.1 M5.7 9.1 L4.8 9.8 L5.7 10.5 L5.7 9.1",
        '▴' => "M5 7.4 L7.6 12 L2.4 12 L5 7.4 M5 8.6 L6.6 11.4 L3.4 11.4 L5 8.6 M5 9.7 L5.7 10.8 L4.3 10.8 L5 9.7",
        '▾' => "M2.4 7.8 L7.6 7.8 L5 12.4 L2.4 7.8 M3.4 8.4 L6.6 8.4 L5 11.2 L3.4 8.4 M4.3 9 L5.7 9 L5 10.1 L4.3 9",
        '▹' | '▷' => "M2.7 6.2 L7.4 9.8 L2.7 13.4 L2.7 6.2",
        '★' => "M5 5.6 L6.1 8.5 L9.2 8.6 L6.8 10.6 L7.6 13.6 L5 11.9 L2.4 13.6 L3.2 10.6 L0.8 8.6 L3.9 8.5 L5 5.6 M5 7.3 L5.7 9 L7.6 9.2 L6.1 10.4 L6.6 12.2 L5 11.2 L3.4 12.2 L3.9 10.4 L2.4 9.2 L4.3 9 L5 7.3 M5 8.9 L5.3 9.6 L6 9.7 L5.5 10.1 L5.6 10.9 L5 10.5 L4.4 10.9 L4.5 10.1 L4 9.7 L4.7 9.6 L5 8.9",
        '☆' => "M5 5.6 L6.1 8.5 L9.2 8.6 L6.8 10.6 L7.6 13.6 L5 11.9 L2.4 13.6 L3.2 10.6 L0.8 8.6 L3.9 8.5 L5 5.6",
        '■' | '◼' | '▪' => "M2 7 L8 7 L8 13 L2 13 L2 7 M3 8 L7 8 L7 12 L3 12 L3 8 M4 9 L6 9 L6 11 L4 11 L4 9 M5 10 L5 10.1",
        '□' | '◻' | '▫' | '☐' => "M2 7 L8 7 L8 13 L2 13 L2 7",
        '☑' => "M1.6 6.6 L8.4 6.6 L8.4 13.4 L1.6 13.4 L1.6 6.6 M3.2 10 L4.6 11.6 L7 8",
        '●' | '⬤' => "O5 9.8 3 3 O5 9.8 2 2 O5 9.8 1 1 M5 9.8 L5 9.9",
        '○' | '◯' => "O5 9.8 3 3",
        '◦' => "O5 9.8 1.2 1.2",
        '◆' => "M5 5.6 L8.5 10 L5 14.4 L1.5 10 L5 5.6 M5 7.2 L7.2 10 L5 12.8 L2.8 10 L5 7.2 M5 8.9 L5.9 10 L5 11.1 L4.1 10 L5 8.9",
        '◇' => "M5 5.6 L8.5 10 L5 14.4 L1.5 10 L5 5.6",
        '✓' | '✔' => "M1.8 10.6 L4 13.4 L8.4 6",
        '✕' | '✖' | '✗' | '✘' => "M2.4 6.6 L7.6 12.8 M7.6 6.6 L2.4 12.8",
        '☰' | '≡' => "M1.6 6.4 L8.4 6.4 M1.6 9.8 L8.4 9.8 M1.6 13.2 L8.4 13.2",
        '♥' | '❤' => "M5 14 L1.6 9.4 M5 14 L8.4 9.4 A3.3 8 1.9 1.9 150 360 A6.7 8 1.9 1.9 180 390 M5 12 L3 9 M5 12 L7 9 M3.3 7.8 L6.7 7.8 M3.2 9 L6.8 9 M5 10 L5 11",
        '♡' => "M5 14 L1.6 9.4 M5 14 L8.4 9.4 A3.3 8 1.9 1.9 150 360 A6.7 8 1.9 1.9 180 390",
        '©' => "O5 9.8 4 5 A5.1 9.8 1.9 2.5 50 310",
        '®' => "O5 9.8 4 5 M3.7 12.2 L3.7 7.4 L5.2 7.4 A5.2 8.6 1.2 1.2 -90 90 L3.7 9.8 M5.2 9.8 L6.6 12.2",
        '™' => "M0.8 4.6 L4.2 4.6 M2.5 4.6 L2.5 8.8 M5.4 8.8 L5.4 4.6 L7.2 7.2 L9 4.6 L9 8.8",
        '¢' => "A5.2 10.6 2.8 3.4 50 310 M5.2 5.4 L5.2 15.8",
        '¥' => "M2 4 L5 9.4 L8 4 M5 9.4 L5 15 M2.4 9.8 L7.6 9.8 M2.4 12.2 L7.6 12.2",
        '‹' => "M6.2 7.4 L3.8 10.2 L6.2 13",
        '›' => "M3.8 7.4 L6.2 10.2 L3.8 13",
        '¿' => "M5 6 L5 6.1 M5 9.4 L5 11 A5 13.8 2.7 2.7 230 10",
        '¡' => "M5 6 L5 6.1 M5 9 L5 16",
        '±' => "M5 5.4 L5 11 M2 8.2 L8 8.2 M2 14 L8 14",
        '≠' => "M2 8 L8 8 M2 11.6 L8 11.6 M7 5.4 L3 14.2",
        '≈' => "M1.8 8.6 Q3.4 5.8 5 7.6 Q6.6 9.4 8.2 6.6 M1.8 12.8 Q3.4 10 5 11.8 Q6.6 13.6 8.2 10.8",
        '≤' => "M7.6 4.8 L2.4 8.4 L7.6 12 M2.4 14.4 L7.6 14.4",
        '≥' => "M2.4 4.8 L7.6 8.4 L2.4 12 M2.4 14.4 L7.6 14.4",
        '∞' => "O3 9.8 2 2.2 O7 9.8 2 2.2",
        '¹' => "M3.8 5.2 L5.2 4 L5.2 9",
        '²' => "A5 5.4 1.6 1.5 195 400 L3.4 9 L6.8 9",
        '³' => "A5 5.2 1.5 1.2 205 450 A5 7.8 1.7 1.3 -90 155",
        '½' => "M1.6 5 L2.8 4 L2.8 8.6 M7.8 4.6 L2 14.6 A7 11.8 1.5 1.3 195 400 L5.6 15 L8.8 15",
        '¼' => "M1.6 5 L2.8 4 L2.8 8.6 M7.8 4.6 L2 14.6 M7.8 15 L7.8 10.6 L5.4 13.6 L8.8 13.6",
        '¾' => "A2.4 5 1.2 1.1 205 450 A2.4 7.4 1.3 1.2 -90 155 M7.8 4.6 L2 14.6 M7.8 15 L7.8 10.6 L5.4 13.6 L8.8 13.6",
        'µ' => "M2.4 8 L2.4 18.6 M2.4 12 A5 12 2.6 3 180 0 M7.6 8 L7.6 15",
        '¬' => "M2 9 L8 9 L8 12",
        'ß' => "M2.6 15 L2.6 6.6 A4.8 6.6 2.2 2.6 180 420 A5 11.9 2.7 3.1 -90 130",
        'ø' => "O5 11.5 3 3.5 M7.8 7.6 L2.2 15.4",
        'Ø' => "O5 9.5 3.3 5.5 M8 4 L2 15",
        'æ' => "O2.9 11.8 1.7 3.2 M4.9 8.4 L4.9 14.6 M4.9 11.4 L8.7 11.4 A6.8 11.5 1.9 3.5 0 -180 A6.8 11.5 1.9 3.5 180 50",
        'Æ' => "M1 15 L4.6 4 L9 4 M5 4 L5 15 L9 15 M5 9.3 L8.4 9.3 M2.2 11.2 L5 11.2",
        'œ' => "O2.9 11.5 1.8 3.5 M4.8 11.4 L8.7 11.4 A6.8 11.5 1.9 3.5 0 -180 A6.8 11.5 1.9 3.5 180 50",
        '−' => "M1.8 9.8 L8.2 9.8",
        '‐' | '‑' => "M2.4 9.8 L7.6 9.8",
        '―' => "M0 9.8 L10 9.8",
        '‚' => "M5.4 14.4 L4.4 17",
        '„' => "M3.4 14.4 L2.6 17 M6.8 14.4 L6 17",
        '†' => "M5 4 L5 16 M2.4 7.4 L7.6 7.4",
        '¦' => "M5 3 L5 8.6 M5 11.4 L5 17",
        '′' => "M5.6 4 L4.6 7.4",
        '″' => "M4.4 4 L3.4 7.4 M7 4 L6 7.4",
        '↔' => "M1.4 9.8 L8.6 9.8 M3.8 7.2 L1.4 9.8 L3.8 12.4 M6.2 7.2 L8.6 9.8 L6.2 12.4",
        '↗' => "M2.4 13.6 L7.6 6.6 M4 6.6 L7.6 6.6 L7.6 11",
        '↩' => "M8 14 L8 11 Q8 8 5 8 L2 8 M4.4 5.4 L2 8 L4.4 10.6",
        '⇒' => "M1.6 8.2 L7 8.2 M1.6 11.4 L7 11.4 M5.6 5.8 L8.6 9.8 L5.6 13.8",
        _ => return None,
    })
}

const UNKNOWN: &str = "M2.4 5 L7.6 5 L7.6 15 L2.4 15 L2.4 5";

/// Letras com acento: a letra e o que se lhe junta.
fn accented(letter: char) -> Option<(char, &'static str)> {
    const ACUTE: &str = "M4.4 6.2 L6.2 3.8";
    const GRAVE: &str = "M5.6 6.2 L3.8 3.8";
    const HAT: &str = "M2.9 6.2 L5 4 L7.1 6.2";
    const TILDE: &str = "M2.5 5.9 Q3.8 3.7 5 5 Q6.2 6.3 7.5 4.3";
    const DOTS: &str = "M3.4 4.8 L3.4 4.9 M6.6 4.8 L6.6 4.9";
    const RING: &str = "O5 4.6 1.5 1.5";
    const CARON: &str = "M2.9 4 L5 6.2 L7.1 4";
    const CEDILLA: &str = "M5 15 L4.8 16.4 A4.6 17.7 1.4 1.3 -80 130";
    Some(match letter {
        'á' => ('a', ACUTE), 'à' => ('a', GRAVE), 'â' => ('a', HAT), 'ã' => ('a', TILDE), 'ä' => ('a', DOTS),
        'é' => ('e', ACUTE), 'è' => ('e', GRAVE), 'ê' => ('e', HAT), 'ë' => ('e', DOTS),
        'í' => ('ı', ACUTE), 'ì' => ('ı', GRAVE), 'î' => ('ı', HAT), 'ï' => ('ı', DOTS),
        'ó' => ('o', ACUTE), 'ò' => ('o', GRAVE), 'ô' => ('o', HAT), 'õ' => ('o', TILDE), 'ö' => ('o', DOTS),
        'ú' => ('u', ACUTE), 'ù' => ('u', GRAVE), 'û' => ('u', HAT), 'ü' => ('u', DOTS),
        'å' => ('a', RING), 'Å' => ('A', RING), 'ý' => ('y', ACUTE), 'š' => ('s', CARON), 'ž' => ('z', CARON), 'č' => ('c', CARON),
        'ñ' => ('n', TILDE), 'ç' => ('c', CEDILLA),
        'Á' => ('A', ACUTE), 'À' => ('A', GRAVE), 'Â' => ('A', HAT), 'Ã' => ('A', TILDE), 'Ä' => ('A', DOTS),
        'É' => ('E', ACUTE), 'È' => ('E', GRAVE), 'Ê' => ('E', HAT), 'Ë' => ('E', DOTS),
        'Í' => ('I', ACUTE), 'Ì' => ('I', GRAVE), 'Î' => ('I', HAT), 'Ï' => ('I', DOTS),
        'Ó' => ('O', ACUTE), 'Ò' => ('O', GRAVE), 'Ô' => ('O', HAT), 'Õ' => ('O', TILDE), 'Ö' => ('O', DOTS),
        'Ú' => ('U', ACUTE), 'Ù' => ('U', GRAVE), 'Û' => ('U', HAT), 'Ü' => ('U', DOTS),
        'Ñ' => ('N', TILDE), 'Ç' => ('C', CEDILLA),
        _ => return None,
    })
}

type Point = (f32, f32);

/// Transforma os traços em segmentos de reta. `lift` sobe tudo, para os acentos
/// caberem por cima das maiúsculas.
fn segments(path: &str, lift: f32, out: &mut Vec<(Point, Point)>) {
    let mut words = path.split(' ').filter(|word| !word.is_empty());
    let mut pen = (0.0, 0.0);
    while let Some(word) = words.next() {
        let (command, first) = word.split_at(1);
        let mut values = [first.parse().unwrap_or(0.0); 6];
        let count = match command {
            "M" | "L" => 2,
            "Q" | "O" => 4,
            _ => 6,
        };
        for value in &mut values[1..count] {
            *value = words.next().and_then(|word| word.parse().ok()).unwrap_or(0.0);
        }
        let [a, b, c, d, from, to] = values;
        let b = b - lift;
        match command {
            "M" => pen = (a, b),
            "L" => {
                out.push((pen, (a, b)));
                pen = (a, b);
            }
            "Q" => {
                let (start, end) = (pen, (c, d - lift));
                for step in 1..=8 {
                    let t = step as f32 / 8.0;
                    let mix = |start: f32, control: f32, end: f32| (1.0 - t) * (1.0 - t) * start + 2.0 * t * (1.0 - t) * control + t * t * end;
                    let next = (mix(start.0, a, end.0), mix(start.1, b, end.1));
                    out.push((pen, next));
                    pen = next;
                }
            }
            _ => {
                let (from, to) = if command == "O" { (0.0, 360.0) } else { (from, to) };
                let at = |degrees: f32| {
                    let angle = f64::from(degrees) * core::f64::consts::PI / 180.0;
                    (a + c * maths::cos(angle) as f32, b + d * maths::sin(angle) as f32)
                };
                let steps = ((to - from).abs() / 15.0) as i32 + 1;
                pen = at(from);
                for step in 1..=steps {
                    let next = at(from + (to - from) * step as f32 / steps as f32);
                    out.push((pen, next));
                    pen = next;
                }
            }
        }
    }
}

/// Uma letra pintada: quanta tinta leva cada ponto, de 0 a 255.
pub struct Glyph {
    pub width: usize,
    pub ink: Vec<u8>,
}

/// Todas as letras têm a mesma largura: metade da altura.
pub const fn width(height: usize) -> usize {
    height / 2
}

/// Os riscos de uma letra, na grelha de 10 por 20.
pub fn lines(letter: char) -> Vec<(Point, Point)> {
    let mut lines = Vec::new();
    match accented(letter) {
        Some((base, accent)) => {
            segments(strokes(base).unwrap_or(UNKNOWN), 0.0, &mut lines);
            let above_capital = base.is_uppercase() && letter != 'Ç';
            segments(accent, if above_capital { 3.2 } else { 0.0 }, &mut lines);
        }
        None => segments(strokes(letter).unwrap_or(UNKNOWN), 0.0, &mut lines),
    }
    lines
}

/// A largura da caneta, em pontos. Engrossa com a altura das letras, mas nunca fica mais fina
/// do que um ponto.
pub fn pen(height: f32, bold: bool) -> f32 {
    (height / 20.0 * if bold { 2.1 } else { 1.35 }).max(if bold { 1.7 } else { 1.1 })
}

pub fn draw(letter: char, height: usize, bold: bool) -> Glyph {
    let lines = lines(letter);
    let width = width(height);
    let scale = height as f32 / 20.0;
    let pen = pen(height as f32, bold);
    let mut ink = vec![0; width * height];
    for (index, spot) in ink.iter_mut().enumerate() {
        let x = (index % width) as f32 + 0.5;
        let y = (index / width) as f32 + 0.5;
        let nearest = lines.iter().map(|line| distance_squared((x, y), line, scale)).fold(f32::MAX, f32::min);
        let cover = pen / 2.0 + 0.5 - maths::sqrt32(nearest);
        *spot = (cover.clamp(0.0, 1.0) * 255.0) as u8;
    }
    Glyph { width, ink }
}

/// Quadrado da distância de um ponto ao segmento mais próximo.
fn distance_squared((x, y): Point, (start, end): &(Point, Point), scale: f32) -> f32 {
    let (ax, ay) = (start.0 * scale, start.1 * scale);
    let (dx, dy) = (end.0 * scale - ax, end.1 * scale - ay);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 { 0.0 } else { (((x - ax) * dx + (y - ay) * dy) / length).clamp(0.0, 1.0) };
    let (dx, dy) = (x - ax - t * dx, y - ay - t * dy);
    dx * dx + dy * dy
}
