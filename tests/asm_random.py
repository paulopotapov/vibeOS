"""Compara o assembler do vibeOS com o clang: milhares de instruções ao acaso, umas certas
e outras erradas. Têm de dar os mesmos bits, e de se recusar as mesmas."""

import pathlib
import random
import re
import subprocess
import sys
import tempfile

GENERAL3 = "add sub adds subs and orr eor ands bic orn eon bics".split()
# O que o clang deixa passar e o vibeOS recusa de propósito: números que não cabem e são
# cortados sem aviso, registos do tamanho errado, e um endereço que muda ao ser lido.
STRICTER = [r"mov w\d+, ", r"(adds|subs) (x\d+|xzr|lr|fp), .*, (w\d+|wzr), (uxtx|sxtx|lsl)", r"ldpsw .*, \[(x\d+)(\], |.*!)", r"ext v.*, #(-1|16)$", r"ext v\d+\.8b, .*, #8$"]
CONDITIONS = "eq ne hs cs lo cc mi pl vs vc hi ls ge lt gt le al".split()


def number(dice: random.Random, width: int = 64) -> str:
    """Um número com jeito de caber, ou quase."""
    kind = dice.randrange(7)
    if kind == 0:
        value = dice.randrange(16)
    elif kind == 1:
        value = dice.randrange(5000)
    elif kind == 2:
        value = dice.randrange(5000) << 12
    elif kind == 3:
        value = -dice.randrange(5000)
    elif kind == 4:
        value = dice.randrange(1 << 16) << dice.choice(range(0, width, 16))
    elif kind == 5:
        # Uma fila de uns repetida.
        size = dice.choice([size for size in (2, 4, 8, 16, 32, 64) if size <= width])
        run, turn = (1 << dice.randrange(1, size)) - 1, dice.randrange(size)
        part = (run >> turn | run << size - turn) & (1 << size) - 1
        value = sum(part << at for at in range(0, width, size))
    else:
        value = dice.randrange(1 << width)
    return str(value) if value < 0 or dice.random() < 0.5 else hex(value)


def register(dice: random.Random, kind: str, special: float = 0.08) -> str:
    if kind in "qdshb":
        return f"{kind}{dice.randrange(32)}"
    if dice.random() < special:
        return dice.choice({"x": ["sp", "xzr", "lr", "fp"], "w": ["wsp", "wzr"]}[kind])
    # De vez em quando do outro tamanho, que tem de se recusar.
    if dice.random() < 0.02:
        kind = "xw"[kind == "x"]
    return f"{kind}{dice.randrange(31)}"


def shift(dice: random.Random, width: int) -> str:
    if dice.random() < 0.5:
        return ""
    return f", {dice.choice(['lsl', 'lsr', 'asr', 'ror'])} #{dice.randrange(width + 2)}"


def place(dice: random.Random, size: int) -> str:
    base = dice.choice(["sp", f"x{dice.randrange(31)}", f"x{dice.randrange(31)}"])
    away = dice.choice([dice.randrange(64) * size, dice.randrange(5000) * size, -dice.randrange(300), dice.randrange(300)])
    index = dice.randrange(31)
    scale = size.bit_length() - 1
    return dice.choice([
        f"[{base}]", f"[{base}, #{away}]", f"[{base}, #{away}]", f"[{base}, #{away}]!", f"[{base}], #{away}",
        f"[{base}, x{index}]", f"[{base}, x{index}, lsl #{dice.choice([0, scale, 2])}]", f"[{base}, w{index}, uxtw]",
        f"[{base}, w{index}, sxtw #{dice.choice([0, scale])}]", f"[{base}, x{index}, sxtx #{scale}]", f"[{base}, w{index}]",
    ])


SHAPES = "8b 16b 4h 8h 2s 4s 1d 2d".split()
SAME = """add sub mul mla mls smax umax smin umin sqadd uqadd sqsub uqsub shadd uhadd srhadd urhadd shsub uhsub sabd uabd saba uaba sshl ushl
srshl urshl sqshl uqshl sqrshl uqrshl smaxp umaxp sminp uminp addp pmul sqdmulh sqrdmulh cmgt cmge cmeq cmhi cmhs cmtst cmlt cmle cmlo cmls""".split()
FRACTIONS = """fadd fsub fmul fmulx fdiv fmla fmls fmax fmin fmaxnm fminnm fabd frecps frsqrts faddp fmaxp fminp fmaxnmp fminnmp fcmgt fcmge fcmeq fcmlt fcmle
facge facgt""".split()
LOGIC = "and orr eor bic orn bsl bit bif mov mvn not cnt rbit rev16".split()
SINGLE = "neg abs sqneg sqabs clz cls rev32 rev64 mov".split()
ROUND = "frinta frintn frintp frintm frinti frintx frintz fcvtas fcvtau fcvtns fcvtnu fcvtps fcvtpu fcvtms fcvtmu fcvtzs fcvtzu scvtf ucvtf fabs fneg fsqrt frecpe frsqrte".split()
LONG = "saddl uaddl ssubl usubl smull umull smlal umlal smlsl umlsl sabdl uabdl sabal uabal sqdmull sqdmlal sqdmlsl pmull".split()


def vectors(dice: random.Random) -> str:
    """Uma instrução com os registos v, quase sempre com as formas certas."""
    v = lambda shape: f"v{dice.randrange(32)}.{shape if dice.random() > 0.01 else dice.choice(SHAPES)}"
    any_shape, half = dice.choice(SHAPES), dice.randrange(3)
    small, upper = SHAPES[half * 2 + (up := dice.randrange(2))], "2" * up
    large, bits = SHAPES[half * 2 + 3], 8 << half
    size = dice.randrange(4)
    letter, count = "bhsd"[size], 16 >> size
    lane = lambda kind=letter, most=count: f"v{dice.randrange(32)}.{kind}[{dice.randrange(most + (dice.random() < 0.03))}]"
    fraction = dice.choice(["2s", "4s", "2d", "2d" if dice.random() < 0.8 else "1d"])
    by = lambda low, high: f"#{dice.randint(low - (dice.random() < 0.05), high + (dice.random() < 0.05))}"
    whole = lambda kind: "x" if kind == "d" else "w"
    register = lambda kind: f"{kind}{dice.randrange(31)}"
    pick = dice.randrange(24)
    if pick <= 2:
        return f"{dice.choice(SAME)} {v(any_shape)}, {v(any_shape)}, {v(any_shape)}"
    if pick <= 4:
        return f"{dice.choice(FRACTIONS)} {v(fraction)}, {v(fraction)}, {v(fraction)}"
    if pick == 5:
        name, shape = dice.choice(LOGIC), dice.choice(["8b", "16b"])
        return f"{name} {', '.join(v(shape) for _ in range(3 if name in LOGIC[:8] else 2))}"
    if pick == 6:
        return f"{dice.choice(SINGLE)} {v(any_shape)}, {v(any_shape)}"
    if pick == 7:
        return f"{dice.choice(ROUND)} {v(fraction)}, {v(fraction)}"
    if pick <= 9:
        return dice.choice([
            f"{dice.choice(LONG)}{upper} {v(large)}, {v(small)}, {v(small)}", f"{dice.choice('saddw uaddw ssubw usubw'.split())}{upper} {v(large)}, {v(large)}, {v(small)}",
            f"{dice.choice('addhn raddhn subhn rsubhn'.split())}{upper} {v(small)}, {v(large)}, {v(large)}", f"{dice.choice('xtn sqxtn uqxtn sqxtun'.split())}{upper} {v(small)}, {v(large)}",
            f"{dice.choice(['sxtl', 'uxtl'])}{upper} {v(large)}, {v(small)}", f"fcvtl{upper} {v(large)}, {v(small)}", f"fcvtn{upper} {v(small)}, {v(large)}",
        ])
    if pick == 10:
        double = SHAPES[half * 2 + 2 + up]
        return f"{dice.choice('saddlp uaddlp sadalp uadalp'.split())} {v(double)}, {v(small)}"
    if pick == 11:
        return dice.choice([
            f"{dice.choice('addv smaxv umaxv sminv uminv'.split())} {register('bhs'[half])}, {v(small)}", f"{dice.choice(['saddlv', 'uaddlv'])} {register('hsd'[half])}, {v(small)}",
            f"{dice.choice('fmaxv fminv fmaxnmv fminnmv'.split())} {register('s')}, {v('4s')}", f"addp {register('d')}, {v('2d')}", f"faddp {register('s')}, {v('2s')}", f"faddp {register('d')}, {v('2d')}",
        ])
    if pick <= 13:
        width = 8 << SHAPES.index(any_shape) // 2
        return dice.choice([
            f"{dice.choice('sshr ushr ssra usra srshr urshr srsra ursra sri'.split())} {v(any_shape)}, {v(any_shape)}, {by(1, width)}",
            f"{dice.choice('shl sli sqshl uqshl sqshlu'.split())} {v(any_shape)}, {v(any_shape)}, {by(0, width - 1)}",
            f"{dice.choice('shrn rshrn sqshrn uqshrn sqrshrn uqrshrn sqshrun sqrshrun'.split())}{upper} {v(small)}, {v(large)}, {by(1, bits)}",
            f"{dice.choice(['sshll', 'ushll'])}{upper} {v(large)}, {v(small)}, {by(0, bits - 1)}",
        ])
    if pick == 14:
        return f"{dice.choice('zip1 zip2 uzp1 uzp2 trn1 trn2'.split())} {v(any_shape)}, {v(any_shape)}, {v(any_shape)}"
    if pick == 15:
        shape = dice.choice(["8b", "16b"])
        first = dice.randrange(32)
        table = ", ".join(f"v{(first + place) % 32}.16b" for place in range(dice.randint(1, 4)))
        return dice.choice([f"ext {v(shape)}, {v(shape)}, {v(shape)}, {by(0, 7 if shape == '8b' else 15)}", f"{dice.choice(['tbl', 'tbx'])} {v(shape)}, {{{table}}}, {v(shape)}"])
    if pick == 16:
        shape = SHAPES[size * 2 + (1 if size == 3 else up)]
        return dice.choice([
            f"dup {v(shape)}, {lane()}", f"dup {v(shape)}, {register(whole(letter))}", f"{dice.choice(['ins', 'mov'])} {lane()}, {register(whole(letter))}",
            f"{dice.choice(['ins', 'mov'])} {lane()}, {lane()}", f"{dice.choice(['dup', 'mov'])} {letter}{dice.randrange(32)}, {lane()}", f"umov {register(whole(letter))}, {lane()}",
            f"smov {register(dice.choice('xw'))}, {lane()}", f"mov {register(whole(letter))}, {lane()}", f"fmov {register('x')}, {lane('d', 2)}", f"fmov {lane('d', 2)}, {register('x')}",
        ])
    if pick <= 18:
        shape, long, wide = dice.choice([("4h", "", "4s"), ("8h", "2", "4s"), ("2s", "", "2d"), ("4s", "2", "2d")])
        kind = shape[1]
        last = f"v{dice.randrange(16 + 16 * (kind != 'h'))}.{kind}[{dice.randrange(8 if kind == 'h' else 4)}]"
        name = f"{dice.choice('fmla fmls fmul fmulx'.split())}"
        return dice.choice([
            f"{dice.choice('mla mls mul sqdmulh sqrdmulh'.split())} {v(shape)}, {v(shape)}, {last}", f"{dice.choice('smull umull smlal umlal smlsl umlsl sqdmull sqdmlal sqdmlsl'.split())}{long} {v(wide)}, {v(shape)}, {last}",
            f"{name} {v(fraction)}, {v(fraction)}, {lane(fraction[1], 32 // int(fraction[0]) // 8 if fraction == '1d' else 4 if fraction[1] == 's' else 2)}",
            f"{name} s{dice.randrange(32)}, s{dice.randrange(32)}, {lane('s', 4)}", f"{name} d{dice.randrange(32)}, d{dice.randrange(32)}, {lane('d', 2)}",
        ])
    if pick == 19:
        word = dice.choice(["2s", "4s"])
        halves = dice.choice(["4h", "8h"])
        mask = sum(dice.choice([0, 255]) << place * 8 for place in range(8)) | (dice.random() < 0.05)
        value = dice.choice([dice.randint(-32, 32) / dice.choice([1, 2, 4, 8, 16, 32]), 1.0, 0.1])
        return dice.choice([
            f"movi {v(dice.choice(['8b', '16b']))}, {by(0, 255)}", f"{dice.choice('movi mvni orr bic'.split())} {v(word)}, {by(0, 255)}{dice.choice(['', f', lsl #{dice.choice([0, 8, 16, 24, 4])}'])}",
            f"{dice.choice('movi mvni orr bic'.split())} {v(halves)}, {by(0, 255)}{dice.choice(['', f', lsl #{dice.choice([0, 8, 16])}'])}", f"movi {v('2d')}, #{mask:#x}", f"movi d{dice.randrange(32)}, #{mask:#x}",
            f"fmov {v(fraction)}, #{value or 1.0}",
        ])
    if pick == 20:
        zero = f"{dice.choice('cmgt cmge cmeq cmle cmlt'.split())} {v(any_shape)}, {v(any_shape)}, #0"
        return dice.choice([zero, f"f{dice.choice('cmgt cmge cmeq cmle cmlt'.split())} {v(fraction)}, {v(fraction)}, #0.0"])
    # Ler e guardar vários registos.
    kind, first, base = dice.randint(1, 4), dice.randrange(32), dice.choice(["sp", f"x{dice.randrange(31)}"])
    many = kind if kind > 1 else dice.randint(1, 4)
    names = lambda count, end: ", ".join(f"v{(first + place) % 32}.{end}" for place in range(count))
    if many > 1 and dice.random() < 0.2:
        listed = f"v{first}.{any_shape}-v{(first + many - 1) % 32}.{any_shape}"
    else:
        listed = names(many, any_shape)
    each = 1 << SHAPES.index(any_shape) // 2
    what, bytes_ = dice.choice([
        (f"{dice.choice(['ld', 'st'])}{kind} {{{listed}}}", many * (16 if SHAPES.index(any_shape) % 2 else 8)),
        (f"{dice.choice(['ld', 'st'])}{kind} {{{names(kind, letter)}}}[{dice.randrange(count)}]", kind << size), (f"ld{kind}r {{{names(kind, any_shape)}}}", kind * each),
    ])
    return f"{what}, [{base}]{dice.choice(['', f', #{bytes_}', f', #{bytes_}', f', x{dice.randrange(31)}', ', #5'])}"


def line(dice: random.Random) -> str:
    if dice.random() < 0.3:
        return vectors(dice)
    size = dice.choice("xw")
    width = 64 if size == "x" else 32
    r = lambda kind=size, special=0.08: register(dice, kind, special)
    i = lambda low, high: f"#{dice.randint(low, high)}"
    c = lambda: dice.choice(CONDITIONS)
    f = dice.choice("ds")
    jump = lambda reach: f". + {dice.choice([1, 1, 1, 0.3]) * dice.randint(-reach, reach) // 1 * 4:.0f}"
    pick = dice.randrange(27)
    if pick <= 2:
        return f"{dice.choice(GENERAL3)} {r()}, {r()}, #{number(dice, width)}{dice.choice(['', '', '', ', lsl #12', ', lsl #0'])}"
    if pick <= 4:
        return f"{dice.choice(GENERAL3)} {r()}, {r()}, {r()}{shift(dice, width)}"
    if pick == 5:
        kind = dice.choice("uxtb uxth uxtw uxtx sxtb sxth sxtw sxtx".split())
        # O clang ora deixa, ora não deixa, um w com uxtx.
        last = register(dice, "x", 0) if kind[3] == "x" and size == "x" else r(dice.choice("xw"))
        return f"{dice.choice(GENERAL3[:4])} {r()}, {r()}, {last}, {kind}{dice.choice(['', f' #{dice.randrange(6)}'])}"
    if pick == 6:
        return f"mov {r()}, #{number(dice, width)}"
    if pick == 7:
        return dice.choice([
            f"mov {r()}, {r()}", f"mvn {r()}, {r()}{shift(dice, width)}", f"neg {r()}, {r()}{shift(dice, width)}",
            f"cmp {r()}, {r()}{shift(dice, width)}", f"cmp {r()}, #{number(dice, width)}", f"cmn {r()}, #{number(dice, width)}",
            f"tst {r()}, #{number(dice, width)}", f"tst {r()}, {r()}{shift(dice, width)}", f"negs {r()}, {r()}",
        ])
    if pick == 8:
        return f"{dice.choice(['movz', 'movk', 'movn'])} {r()}, #{dice.randrange(66000)}{dice.choice(['', f', lsl #{dice.choice([0, 16, 32, 48, 8])}'])}"
    if pick == 9:
        return f"{dice.choice(['lsl', 'lsr', 'asr', 'ror'])} {r()}, {r()}, {dice.choice([r(), i(0, width)])}"
    if pick == 10:
        return f"{dice.choice(['ubfx', 'sbfx', 'ubfiz', 'sbfiz', 'bfi', 'bfxil'])} {r()}, {r()}, {i(0, width)}, {i(0, width // 2)}"
    if pick == 11:
        return f"{dice.choice('mul mneg udiv sdiv adc adcs sbc sbcs smulh umulh'.split())} {r()}, {r()}, {r()}"
    if pick == 12:
        return dice.choice([
            f"{dice.choice(['madd', 'msub'])} {r()}, {r()}, {r()}, {r()}", f"extr {r()}, {r()}, {r()}, {i(0, width)}",
            f"{dice.choice(['smull', 'umull', 'smnegl', 'umnegl'])} {r('x')}, {r('w')}, {r('w')}",
            f"{dice.choice(['smaddl', 'umaddl', 'smsubl', 'umsubl'])} {r('x')}, {r('w')}, {r('w')}, {r('x')}",
        ])
    if pick == 13:
        return f"{dice.choice('rbit rev16 rev rev32 clz cls ngc'.split())} {r()}, {r()}"
    if pick == 14:
        return f"{dice.choice(['sxtb', 'sxth', 'sxtw', 'uxtb', 'uxth'])} {r()}, {r('w')}"
    if pick == 15:
        return dice.choice([
            f"{dice.choice(['csel', 'csinc', 'csinv', 'csneg'])} {r()}, {r()}, {r()}, {c()}", f"{dice.choice(['cset', 'csetm'])} {r()}, {c()}",
            f"{dice.choice(['cinc', 'cinv', 'cneg'])} {r()}, {r()}, {c()}",
            f"{dice.choice(['ccmp', 'ccmn'])} {r()}, {dice.choice([r(), i(0, 33)])}, {i(0, 16)}, {c()}",
        ])
    if pick == 16:
        return dice.choice([
            f"b {jump(1 << 26)}", f"bl {jump(1 << 26)}", f"b.{c()} {jump(1 << 19)}", f"b{c()} {jump(1 << 19)}", f"{dice.choice(['cbz', 'cbnz'])} {r()}, {jump(1 << 19)}",
            f"{dice.choice(['tbz', 'tbnz'])} {r()}, {i(0, width)}, {jump(1 << 14)}", f"ret {r('x')}", f"br {r('x')}", f"blr {r('x')}", "ret",
            f"adr {r('x')}, . + {dice.randint(-1 << 21, 1 << 21)}", f"ldr {r()}, {jump(1 << 19)}", f"ldrsw {r('x')}, {jump(1 << 19)}", f"ldr {r(f)}, {jump(1 << 19)}", f"ldr {r('q')}, {jump(1 << 19)}",
        ])
    if pick <= 20:
        name, kinds, size = dice.choice([
            ("ldr", "x", 8), ("str", "x", 8), ("ldr", "w", 4), ("str", "w", 4), ("ldrb", "w", 1), ("strb", "w", 1), ("ldrh", "w", 2), ("strh", "w", 2),
            ("ldrsb", "xw", 1), ("ldrsh", "xw", 2), ("ldrsw", "x", 4), ("ldr", "d", 8), ("str", "d", 8), ("ldr", "s", 4), ("str", "s", 4),
            ("ldr", "q", 16), ("str", "q", 16), ("ldr", "h", 2), ("str", "h", 2), ("ldr", "b", 1), ("str", "b", 1), ("ldur", "q", 16), ("stur", "q", 16),
            ("ldur", "xw", 8), ("stur", "xw", 8), ("ldurb", "w", 1), ("sturb", "w", 1), ("ldurh", "w", 2), ("sturh", "w", 2), ("ldursb", "xw", 1), ("ldursh", "xw", 2), ("ldursw", "x", 4),
        ])
        return f"{name} {r(dice.choice(kinds))}, {place(dice, size)}"
    if pick <= 22:
        kind = dice.choice("xwdsq")
        unit = {"x": 8, "d": 8, "q": 16}.get(kind, 4)
        base = dice.choice(["sp", f"x{dice.randrange(31)}"])
        away = dice.choice([dice.randint(-70, 70) * unit, dice.randint(-100, 100)])
        where = dice.choice([f"[{base}]", f"[{base}, #{away}]", f"[{base}, #{away}]!", f"[{base}], #{away}"])
        name = "ldpsw" if kind == "x" and dice.random() < 0.2 else dice.choice(["ldp", "stp"])
        first, second = r(kind), r(kind)
        # Ler dois para o mesmo registo não faz sentido, e o clang às vezes deixa passar.
        return f"{'stp' if first.replace('fp', 'x29').replace('lr', 'x30') == second.replace('fp', 'x29').replace('lr', 'x30') else name} {first}, {second}, {where}"
    if pick == 23:
        end = dice.choice(["", "b", "h"])
        kind = "w" if end else size
        where = dice.choice([f"[x{dice.randrange(31)}]", "[sp]"])
        if dice.random() < 0.4:
            return f"{dice.choice(['stxr', 'stlxr'])}{end} {r('w')}, {r(kind)}, {where}"
        return f"{dice.choice(['ldxr', 'ldaxr', 'ldar', 'stlr'])}{end} {r(kind)}, {where}"
    if pick == 24:
        name = dice.choice("fadd fsub fmul fdiv fmax fmin fmaxnm fminnm fnmul".split())
        return dice.choice([
            f"{name} {r(f)}, {r(f)}, {r(dice.choice(f * 9 + 'ds'))}", f"{dice.choice('fmadd fmsub fnmadd fnmsub'.split())} {r(f)}, {r(f)}, {r(f)}, {r(f)}",
            f"{dice.choice('fabs fneg fsqrt frintn frintp frintm frintz frinta frintx frinti fmov'.split())} {r(f)}, {r(f)}",
            f"fcvt {r('d')}, {r('s')}", f"fcvt {r('s')}, {r('d')}",
        ])
    if pick == 25:
        value = dice.choice([dice.randint(-32, 32) / dice.choice([1, 2, 4, 8, 16, 32]), 0.0, 1.0, 0.1])
        whole = dice.choice("xw")
        return dice.choice([
            f"fmov {r(f)}, #{value}", f"fmov {r(f)}, {r(whole)}", f"fmov {r(whole)}, {r(f)}", f"{dice.choice(['scvtf', 'ucvtf'])} {r(f)}, {r(whole)}",
            f"fcvt{dice.choice('nmpza')}{dice.choice('su')} {r(whole)}, {r(f)}", f"{dice.choice(['fcmp', 'fcmpe'])} {r(f)}, {dice.choice([r(f), '#0.0'])}",
            f"fcsel {r(f)}, {r(f)}, {r(f)}, {c()}", f"fccmp {r(f)}, {r(f)}, {i(0, 16)}, {c()}",
        ])
    return dice.choice([
        "nop", "yield", "wfe", "wfi", "sev", "clrex", "isb", "eret", f"svc {i(0, 66000)}", f"brk {i(0, 66000)}", f"hlt {i(0, 100)}", f"hvc {i(0, 100)}",
        f"{dice.choice(['dmb', 'dsb'])} {dice.choice('sy st ld ish ishst ishld nsh nshst nshld osh oshst oshld'.split())}",
        f"mrs {r('x')}, {dice.choice('nzcv fpcr fpsr tpidr_el0 tpidrro_el0 cntfrq_el0 cntvct_el0 ctr_el0'.split())}",
        f"msr {dice.choice('nzcv fpcr fpsr tpidr_el0'.split())}, {r('x')}",
    ])


def section(data: bytes, name: str) -> bytes:
    """Uma parte de um ficheiro .o."""
    word = lambda at, size: int.from_bytes(data[at:at + size], "little")
    table, size, count, names = word(40, 8), word(58, 2), word(60, 2), word(62, 2)
    headers = [table + size * index for index in range(count)]
    texts = word(headers[names] + 24, 8)
    for header in headers:
        start = texts + word(header, 4)
        if data[start:data.index(b"\0", start)].decode() == name:
            return data[word(header + 24, 8):][:word(header + 32, 8)]
    return b""


def clang(source: str, folder: str) -> tuple[set[int], bytes]:
    """As linhas que o clang recusa e, se não recusar nenhuma, o ficheiro .o."""
    out = pathlib.Path(folder, "clang.o")
    out.unlink(missing_ok=True)
    command = ["clang", "-target", "aarch64-none-elf", "-ferror-limit=0", "-c", "-x", "assembler", "-", "-o", str(out)]
    result = subprocess.run(command, input=source, capture_output=True, text=True)
    wrong = {int(found) for found in re.findall(r"^<stdin>:(\d+):\d+: error", result.stderr, re.M)}
    if result.returncode and not wrong:
        sys.exit(result.stderr)
    return wrong, out.read_bytes() if not wrong else b""


def whole(ours: str) -> None:
    """Programas inteiros, com tudo o que não são instruções."""
    for path in sorted(pathlib.Path(__file__).with_name("asm").glob("*.s")):
        source = path.read_text()
        with tempfile.TemporaryDirectory() as folder:
            wrong, theirs = clang(source, folder)
            if wrong:
                sys.exit(f"FALHOU: o clang não aceita {path}, linhas {sorted(wrong)}")
        mine = subprocess.run([ours], input=source, capture_output=True, text=True, check=True).stdout.split("\n")
        for name, own in zip((".text", ".data"), mine):
            expected = section(theirs, name).hex()
            if own != expected:
                sys.exit(f"FALHOU: {path} {name}\nclang:  {expected}\nvibeOS: {own}")
        print(f"OK: {path.name} igual ao do clang")


def main(ours: str, seed: int, count: int) -> None:
    whole(ours)
    dice = random.Random(seed)
    lines = [line(dice) for _ in range(count)]
    # Os `. + n` longe demais só se notam no fim, com as linhas boas todas juntas.
    with tempfile.TemporaryDirectory() as folder:
        good, answers = list(range(count)), b""
        while not answers:
            wrong, answers = clang("\n".join(lines[index] for index in good) + "\n", folder)
            good = [index for at, index in enumerate(good) if at + 1 not in wrong]
        text = section(answers, ".text")
        expected = {index: f"{int.from_bytes(text[at * 4:at * 4 + 4], 'little'):08x}" for at, index in enumerate(good)}
        mine = subprocess.run([ours, "--linhas"], input="\n".join(lines) + "\n", capture_output=True, text=True, check=True).stdout.splitlines()
        bad = []
        for source, theirs, own in ((lines[index], expected.get(index, "recusa"), mine[index]) for index in range(count)):
            refused = own[0] == "!"
            if ("recusa" if refused else own) != theirs and not (refused and any(re.match(rule, source) for rule in STRICTER)):
                bad.append((source, theirs, own))
        for source, theirs, own in bad[:40]:
            print(f"{source:50} clang: {theirs}  vibeOS: {own}")
        if bad:
            sys.exit(f"FALHOU: {len(bad)} de {count} instruções diferentes")
        print(f"OK: {count} instruções iguais às do clang, {count - len(good)} recusadas pelos dois")


if __name__ == "__main__":
    main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 1, int(sys.argv[3]) if len(sys.argv) > 3 else 30_000)
