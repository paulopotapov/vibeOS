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
STRICTER = [r"mov w\d+, ", r"(adds|subs) (x\d+|xzr|lr|fp), .*, (w\d+|wzr), (uxtx|sxtx|lsl)", r"ldpsw .*, \[(x\d+)(\], |.*!)"]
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
    if kind in "ds":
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


def line(dice: random.Random) -> str:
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
            f"adr {r('x')}, . + {dice.randint(-1 << 21, 1 << 21)}", f"ldr {r()}, {jump(1 << 19)}", f"ldrsw {r('x')}, {jump(1 << 19)}", f"ldr {r(f)}, {jump(1 << 19)}",
        ])
    if pick <= 20:
        name, kinds, size = dice.choice([
            ("ldr", "x", 8), ("str", "x", 8), ("ldr", "w", 4), ("str", "w", 4), ("ldrb", "w", 1), ("strb", "w", 1), ("ldrh", "w", 2), ("strh", "w", 2),
            ("ldrsb", "xw", 1), ("ldrsh", "xw", 2), ("ldrsw", "x", 4), ("ldr", "d", 8), ("str", "d", 8), ("ldr", "s", 4), ("str", "s", 4),
            ("ldur", "xw", 8), ("stur", "xw", 8), ("ldurb", "w", 1), ("sturb", "w", 1), ("ldurh", "w", 2), ("sturh", "w", 2), ("ldursb", "xw", 1), ("ldursh", "xw", 2), ("ldursw", "x", 4),
        ])
        return f"{name} {r(dice.choice(kinds))}, {place(dice, size)}"
    if pick <= 22:
        kind = dice.choice("xwds")
        unit = 8 if kind in "xd" else 4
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
    main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 1, int(sys.argv[3]) if len(sys.argv) > 3 else 20_000)
