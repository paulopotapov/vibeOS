"""Programas .vibe ao calhas, e o que deviam mostrar. Cada um escreve-se também em
Python, que faz as mesmas contas: se os dois não derem o mesmo, o compilador enganou-se."""

import math
import random

HELPERS = """
import math
def W(x): return (x + (1 << 63)) % (1 << 64) - (1 << 63)
def D(a, b): return W(abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1))
def R(a, b): return W(a - abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1) * b)
def F(found): return found.index(True) if True in found else -1
def I(x): return int(max(-1e15, min(1e15, x)))
"""


class Programs:
    """Cada valor é um par: como se escreve em .vibe e em Python."""

    def __init__(self, seed: int) -> None:
        self.dice = random.Random(seed)
        self.functions: list[str] = []
        self.count = 0
        self.loops = 0
        self.arrows = 0

    def new_name(self) -> str:
        self.count += 1
        return f"v{self.count}"

    def pick(self, kind: str) -> tuple[str, str] | None:
        names = [name for scope in self.scopes for name, other in scope if other == kind]
        return (name := self.dice.choice(names), name) if names else None

    def value(self, kind: str, depth: int) -> tuple[str, str]:
        dice = self.dice
        if depth <= 0 or dice.random() < 0.15:
            if dice.random() < 0.7 and (found := self.pick(kind)):
                return found
            if kind == "int":
                number = dice.choice([0, 1, 2, 7, 8, 10, 100, 1024, 4095, 4096, 65536, -1, -5, -4096, dice.randrange(-10**12, 10**12)])
                return (f"({number})", f"({number})")
            if kind == "float":
                number = dice.choice([0.0, 0.5, 1.0, 2.0, -1.5, 3.25, round(dice.uniform(-100, 100), 3)])
                return (f"({number})", f"({number})")
            return dice.choice([("true", "True"), ("false", "False")])
        # Uma dentro de outra chega: cada uma faz a conta oito vezes.
        if self.arrows < 2 and dice.random() < 0.08:
            return self.arrow(kind, depth - 1)
        a, x = self.value(kind, depth - 1)
        b, y = self.value(kind, depth - 1)
        if kind == "int":
            f, w = self.value("float", depth - 1)
            power = dice.choice([1, 2, 3, 8, 64, 1000, -7, 65536])
            choices = [
                (f"({a} + {b})", f"W({x} + {y})"), (f"({a} - {b})", f"W({x} - {y})"), (f"({a} * {b})", f"W({x} * {y})"),
                (f"({a} + {power})", f"W({x} + {power})"), (f"({a} - {power})", f"W({x} - {power})"), (f"({a} * {power})", f"W({x} * {power})"),
                (f"({a} / {power})", f"D({x}, {power})"), (f"({a} % {power})", f"R({x}, {power})"),
                (f"({a} / (abs({b} % 9) + 1))", f"D({x}, abs(R({y}, 9)) + 1)"), (f"({a} % (abs({b} % 9) + 1))", f"R({x}, abs(R({y}, 9)) + 1)"),
                (f"-{a}", f"W(-{x})"), (f"min({a}, {b})", f"min({x}, {y})"), (f"max({a}, {b})", f"max({x}, {y})"),
                (f"int(max(-1e15, min(1e15, {f})))", f"I({w})"), (f"floor(max(-1e15, min(1e15, {f})))", f"math.floor(max(-1e15, min(1e15, {w})))"),
                (f"numeros[abs({a} % 8)]", f"numeros[abs(R({x}, 8))]"), (f"caixa.n", "caixa['n']"), ("len(numeros)", "len(numeros)"),
                (f"rgb({a}, {b}, 7)", f"(max(0, min(255, {x})) << 16 | max(0, min(255, {y})) << 8 | 7)"),
            ]
            return dice.choice(choices)
        if kind == "float":
            c, z = self.value("int", depth - 1)
            return dice.choice([
                (f"({a} + {b})", f"({x} + {y})"), (f"({a} - {b})", f"({x} - {y})"), (f"({a} * {b})", f"({x} * {y})"),
                (f"({a} / ({b} * {b} + 1))", f"({x} / ({y} * {y} + 1))"), (f"({a} + {c})", f"({x} + {z})"), (f"({c} * {a})", f"({z} * {x})"),
                (f"-{a}", f"-{x}"), (f"abs({a})", f"abs({x})"), (f"sqrt(abs({a}))", f"math.sqrt(abs({x}))"), (f"min({a}, {b})", f"min({x}, {y})"),
                (f"max({a}, {c})", f"max({x}, float({z}))"), (f"float({c})", f"float({z})"), (f"pesos[abs({c} % 4)]", f"pesos[abs(R({z}, 4))]"), ("caixa.f", "caixa['f']"),
            ])
        c, z = self.value("int", depth - 1)
        d, w = self.value("int", depth - 1)
        f, u = self.value("float", depth - 1)
        g, v = self.value("float", depth - 1)
        sign = dice.choice(["<", "<=", ">", ">=", "==", "!="])
        return dice.choice([
            (f"({a} and {b})", f"({x} and {y})"), (f"({a} or {b})", f"({x} or {y})"), (f"(not {a})", f"(not {x})"), (f"({a} == {b})", f"({x} == {y})"),
            (f"({c} {sign} {d})", f"({z} {sign} {w})"), (f"({c} {sign} {d})", f"({z} {sign} {w})"), (f"({c} {sign} 5)", f"({z} {sign} 5)"),
            (f"({f} {sign} {g})", f"({u} {sign} {v})"), (f"({f} {sign} {c})", f"({u} {sign} float({z}))"),
        ])

    def arrow(self, kind: str, depth: int) -> tuple[str, str]:
        """Uma conta feita a cada coisa de uma lista."""
        items, item = self.dice.choice([("numeros", "int"), ("pesos", "float")])
        name, place = "s" + self.new_name(), "i" + self.new_name()
        self.arrows += 1
        self.scopes.append([(name, item), (place, "int")])
        test, check = self.value("bool", depth)
        value, other = self.value(kind, depth)
        self.scopes.pop()
        self.arrows -= 1
        names, each = f"({place}, {name})", f"for {place}, {name} in enumerate({items})"
        if kind == "bool":
            word = self.dice.choice(["any", "all"])
            return f"{items}.{word}({names} => {test})", f"{word}([{check} {each}])"
        shapes = [(f"{items}.map({names} => {value})[2]", f"[{other} {each}][2]")]
        if kind == "int":
            shapes += [
                (f"{items}.count({names} => {test})", f"[{check} {each}].count(True)"),
                (f"{items}.find({names} => {test})", f"F([{check} {each}])"),
                (f"{items}.filter({names} => {test}).len()", f"len([{name} {each} if {check}])"),
                (f"{items}.map({names} => {value}).max()", f"max([{other} {each}])"),
            ]
        return self.dice.choice(shapes)

    def block(self, depth: int, indent: int) -> None:
        self.scopes.append([])
        self.lines.append((None, "    " * indent + "pass"))
        for _ in range(self.dice.randrange(1, 6)):
            self.statement(depth, indent)
        self.scopes.pop()

    def write(self, indent: int, vibe: str | None, python: str | None) -> None:
        pad = "    " * indent
        self.lines.append((vibe and pad + vibe, python and pad + python))

    def statement(self, depth: int, indent: int) -> None:
        dice = self.dice
        # As chamadas ficam sozinhas, e fora dos ciclos, senão nunca mais acabava.
        if self.functions and not self.loops and dice.random() < 0.2:
            name, function = self.new_name(), dice.choice(self.functions)
            values = [self.value(kind, 2) for kind in ("int", "float", "bool")]
            self.write(indent, *(f"{let}{name} = {function}({', '.join(value[side] for value in values)})" for side, let in enumerate(["let ", ""])))
            self.scopes[-1].append((name, "int"))
            return
        kind = dice.choice(["int", "int", "float", "bool"])
        shape = dice.choice(["let", "let", "change", "change", "change", "list", "list", "field", "if", "match", "for", "each", "while"] if depth else ["let", "change", "list", "field"])
        value, other = self.value(kind, 3)
        if kind == "float" and shape in ("let", "change", "list", "field"):
            # Sem isto, o que se multiplica vezes sem conta acabava em infinito.
            value, other = f"max(-1e9, min(1e9, {value}))", f"max(-1e9, min(1e9, {other}))"
        if shape == "let":
            name = self.new_name()
            self.write(indent, f"let {name} = {value}", f"{name} = {other}")
            self.scopes[-1].append((name, kind))
        elif shape in ("change", "list", "field"):
            sign = dice.choice(["", "+", "-", "*"]) if kind != "bool" else ""
            if shape == "change" or kind == "bool":
                found = self.pick(kind)
                if not found or found[0][0] in "iF":
                    return
                target = place = found[0]
            elif shape == "list":
                # Python só vê o lugar depois de fazer a conta: tem de ser um que ninguém mude.
                index, at = self.dice.choice([("a", "a"), ("3", "3"), ("-6", "-6"), ("(a * 5 - 2)", "W(W(a * 5) - 2)")])
                names, size = ("numeros", 8) if kind == "int" else ("pesos", 4)
                target, place = f"{names}[abs({index} % {size})]", f"{names}[abs(R({at}, {size}))]"
            else:
                target, place = ("caixa.n", "caixa['n']") if kind == "int" else ("caixa.f", "caixa['f']")
            # O valor antigo lê-se antes de fazer a conta, como lá dentro.
            result = f"{place} {sign} ({other})" if sign else other
            self.write(indent, f"{target} {sign}= {value}", f"{place} = {f'W({result})' if kind == 'int' else result}")
            if sign and kind == "float":
                self.write(indent, f"{target} = max(-1e9, min(1e9, {target}))", f"{place} = max(-1e9, min(1e9, {place}))")
        elif shape == "if":
            condition, test = self.value("bool", 3)
            self.write(indent, f"if {condition} {{", f"if {test}:")
            self.block(depth - 1, indent + 1)
            self.write(indent, "} else {", "else:")
            self.block(depth - 1, indent + 1)
            self.write(indent, "}", None)
        elif shape == "match":
            subject, tested = self.value("int", 3)
            subject, tested = f"{subject} % 6", f"R({tested}, 6)"
            self.write(indent, f"match {subject} {{", f"m{indent} = {tested}")
            word = "if"
            for cases, test in dice.sample([("0", "== 0"), ("1, -1", "in (1, -1)"), ("2..5", "in range(2, 5)"), ("-9..=-3, 5", "in (-5, -4, -3, 5)"), ("FIXO / 18", "== 2")], 3):
                self.write(indent + 1, f"{cases} => {{", None)
                self.write(indent, None, f"{word} m{indent} {test}:")
                self.block(depth - 1, indent + 2)
                self.write(indent + 1, "}", None)
                word = "elif"
            self.write(indent + 1, "else => {", None)
            self.write(indent, None, "else:")
            self.block(depth - 1, indent + 2)
            self.write(indent + 1, "}", None)
            self.write(indent, "}", None)
        elif shape == "while":
            name = "i" + self.new_name()
            condition, test = self.value("bool", 2)
            self.write(indent, f"let {name} = 0", f"{name} = 0")
            self.scopes[-1].append((name, "int"))
            self.write(indent, f"while {name} < 4 and {condition} {{", f"while {name} < 4 and {test}:")
            self.write(indent + 1, f"{name} += 1", f"{name} += 1")
            self.loops += 1
            self.block(depth - 1, indent + 1)
            self.loops -= 1
            self.write(indent, "}", None)
        else:
            name = "i" + self.new_name()
            last, end = self.value("int", 1)
            self.scopes.append([(name, "int")])
            if shape == "for":
                self.write(indent, f"for {name} in -1..abs({last} % 4) {{", f"for {name} in range(-1, abs(R({end}, 4))):")
            else:
                place = "i" + self.new_name()
                self.scopes[-1].append((place, "int"))
                self.write(indent, f"for {place}, {name} in numeros {{", f"for {place}, {name} in enumerate(numeros):")
            self.loops += 1
            self.block(depth - 1, indent + 1)
            self.loops -= 1
            if dice.random() < 0.3:
                condition, test = self.value("bool", 2)
                word = dice.choice(["break", "continue"])
                self.write(indent + 1, f"if {condition} {{ {word} }}", f"if {test}: {word}")
            self.write(indent, "}", None)
            self.scopes.pop()

    def make(self, functions: int) -> tuple[str, str]:
        """O programa e o que ele deve mostrar."""
        self.lines = []
        self.write(0, "struct Caixa { n: int, f: float }", None)
        start = {"numeros": [3, -1, 4, 1, -5, 9, 2, 6], "pesos": [0.5, 1.5, -2.0, 8.0]}
        for name, items in start.items():
            self.write(0, f"let {name} = {items}", f"{name} = {items}")
        self.write(0, "let caixa = Caixa { n: 5, f: 2.5 }", "caixa = {'n': 5, 'f': 2.5}")
        self.write(0, "let FIXO = 12 * 3", "FIXO = 36")
        self.write(0, "let muda = 5", "muda = 5")
        for number in range(functions):
            self.scopes = [[("FIXO", "int"), ("muda", "int")], [("a", "int"), ("b", "float"), ("c", "bool")]]
            self.write(0, f"fn f{number}(a: int, b: float, c: bool) -> int {{", f"def f{number}(a, b, c):")
            self.write(1, None, "global muda")
            for _ in range(self.dice.randrange(3, 9)):
                self.statement(3, 1)
            value, other = self.value("int", 3)
            self.write(1, f"return {value}", f"return {other}")
            self.write(0, "}", None)
            if number % 5 < 2:
                self.functions = self.functions[-3:] + [f"f{number}"]
        self.functions = []
        self.scopes = [[]]
        for number in range(functions):
            for arguments in [(0, 0.0, False), (7, -2.5, True), (-(10**10), 1e6, False)]:
                a, b, c = arguments
                self.write(0, f"print({number}, f{number}({a}, {b}, {str(c).lower()}), muda, caixa.n, int(max(-1e15, min(1e15, caixa.f * 1000))))",
                           f"show({number}, f{number}({a}, {b}, {c}), muda, caixa['n'], I(caixa['f'] * 1000))")
        shown: list[str] = []
        source = "\n".join(python for _, python in self.lines if python)
        exec(HELPERS + source, {"show": lambda *values: shown.append(" ".join(map(str, values)))})
        return "\n".join(vibe for vibe, _ in self.lines if vibe) + "\n", "\n".join(shown) + "\n"


def program(seed: int, functions: int = 25) -> tuple[str, str]:
    """O programa com este número. Se fizer uma conta que o Python não sabe fazer, tenta-se outro."""
    while True:
        try:
            return Programs(seed).make(functions)
        except (ValueError, OverflowError):
            seed += 1_000_003
