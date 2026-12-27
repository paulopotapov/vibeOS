"""O Python no vibeOS: no terminal e no Editor do ambiente de trabalho."""

import http.server
import json
import re
import socket
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

from vm import PROMPT, VM, Desktop, check

BAD = 0xFF6B6B
ERROR_BG = 0x3A1F2B
FIRST_LINE = 48
LINE_HEIGHT = 19


def shell_run(
    vm: VM,
    command: str,
    prompt: str = PROMPT,
    next_prompt: str | None = None,
    timeout: float = 20,
    echo: bool = True,
) -> str:
    """Corre um comando num prompt arbitrario (ex.: apos `cd /exemplos`)."""
    vm.send(command + "\r")
    vm.until(command + "\n" if echo else "\n", timeout)
    target = prompt if next_prompt is None else next_prompt
    return vm.until(target, timeout).removesuffix(target)


def write_py(vm: VM, path: str, content: str, prompt: str = PROMPT) -> None:
    """Escreve um ficheiro preservando a indentacao e linhas em branco."""
    command = "write"
    lines = content.splitlines()
    for line in lines:
        entry = f"{command} {path} {line}" if line else f"{command} {path}"
        answer = shell_run(vm, entry, prompt=prompt)
        assert not answer, f"{entry!r} devolveu: {answer!r}"
        command = "append"


def eventually(what: str, test, timeout: float = 10) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def corner(vm: Desktop) -> tuple[int, int] | None:
    try:
        return vm.window()
    except SystemExit:
        return None


def opening(vm: Desktop, name: str, action) -> tuple[int, int]:
    before = corner(vm)
    action()
    eventually(
        f"abre {name}",
        lambda: corner(vm) not in (None, before) and name in vm.run("tasks"),
        timeout=10,
    )
    time.sleep(0.2)
    return vm.window()


def close(vm: Desktop, name: str) -> None:
    place = None
    while place is None or corner(vm) != place:
        place = corner(vm)
        time.sleep(0.15)
    x, y = place
    vm.click(x + 18, y - 16)
    eventually(f"fecha {name}", lambda: name not in vm.run("tasks"))


def terminal(qemu: str, image: str) -> None:
    with VM(qemu, image) as vm:
        vm.boot()

        # 1. Exemplo incluido /exemplos/relatorio.py
        vm.run("examples")
        shell_run(vm, "cd /exemplos", next_prompt="vibeOS /exemplos> ")
        out = shell_run(vm, "python relatorio.py", prompt="vibeOS /exemplos> ", timeout=30)
        check(
            "relatorio.py imprime Total: 45.35",
            bool(re.search(r"Total:\s+45\.35", out)),
            out,
        )
        result = shell_run(vm, "cat /exemplos/resultado.txt", prompt="vibeOS /exemplos> ")
        check(
            "cat /exemplos/resultado.txt tem Total: 45.35 e Almoço/18.50",
            bool(re.search(r"Total:\s+45\.35", result)) and ("Almoço" in result or "18.50" in result),
            result,
        )
        shell_run(vm, "cd /", next_prompt=PROMPT)

        # 2. Projeto proprio /proj/app.py + /proj/entrada.txt, e modificacao
        vm.run("mkdir /proj")
        write_py(vm, "/proj/entrada.txt", "10\n20\n30\n")
        write_py(
            vm,
            "/proj/app.py",
            'with open("entrada.txt", "r") as f:\n'
            "    nums = [int(x) for x in f.read().split()]\n"
            "total = sum(nums)\n"
            'msg = "Soma: " + str(total)\n'
            'with open("saida.txt", "w") as out:\n'
            '    out.write(msg + "\\n")\n'
            "print(msg)\n",
        )
        shell_run(vm, "cd /proj", next_prompt="vibeOS /proj> ")
        out = shell_run(vm, "python app.py", prompt="vibeOS /proj> ", timeout=30)
        check("app.py calcula Soma: 60", "Soma: 60" in out, out)
        saved = shell_run(vm, "cat /proj/saida.txt", prompt="vibeOS /proj> ")
        check("/proj/saida.txt contem Soma: 60", saved == "Soma: 60\n", saved)

        # Modifica uma linha de /proj/app.py e volta a correr.
        write_py(
            vm,
            "/proj/app.py",
            'with open("entrada.txt", "r") as f:\n'
            "    nums = [int(x) for x in f.read().split()]\n"
            "total = sum(nums) * 2\n"
            'msg = "Soma: " + str(total)\n'
            'with open("saida.txt", "w") as out:\n'
            '    out.write(msg + "\\n")\n'
            "print(msg)\n",
            prompt="vibeOS /proj> ",
        )
        out = shell_run(vm, "python app.py", prompt="vibeOS /proj> ", timeout=30)
        check("app.py modificado calcula Soma: 120", "Soma: 120" in out, out)
        saved = shell_run(vm, "cat /proj/saida.txt", prompt="vibeOS /proj> ")
        check("/proj/saida.txt atualizado para Soma: 120", saved == "Soma: 120\n", saved)
        shell_run(vm, "cd /", next_prompt=PROMPT)

        # 3. Erro de sintaxe na linha 2
        write_py(
            vm,
            "erro_sintaxe.py",
            "x = 1\n"
            "if x == 1\n"
            "    print(x)\n",
        )
        out = vm.run("python erro_sintaxe.py", timeout=30)
        check(
            "erro_sintaxe.py reporta ficheiro, line 2 e SyntaxError",
            "erro_sintaxe.py" in out and "line 2" in out and "SyntaxError" in out,
            out,
        )

        # 4. Erro de execucao na linha 3
        write_py(
            vm,
            "erro_exec.py",
            "a = 1\n"
            "b = 2\n"
            "print(1 / 0)\n",
        )
        out = vm.run("python erro_exec.py", timeout=30)
        check(
            "erro_exec.py reporta ficheiro, line 3 e ZeroDivisionError",
            "erro_exec.py" in out and "line 3" in out and "ZeroDivisionError" in out,
            out,
        )

        # 5. Script preso interrompido com Ctrl+C
        write_py(
            vm,
            "preso.py",
            "while True:\n"
            "    pass\n",
        )
        vm.send("python preso.py\r")
        vm.until("python preso.py\n", timeout=10)
        time.sleep(0.5)
        vm.send("\x03")
        vm.until(PROMPT, timeout=10)
        check("Ctrl+C interrompe preso.py e devolve o prompt", True)
        alive = vm.run("echo vivo", timeout=10)
        check("shell continua responsiva apos Ctrl+C", alive == "vivo\n", alive)

        # 6. Multi-ficheiro: import + json + math + os + sys
        write_py(
            vm,
            "/proj/util.py",
            "import math\n"
            "\n"
            "def hipotenusa(a, b):\n"
            "    return math.sqrt(a * a + b * b)\n",
        )
        write_py(
            vm,
            "/proj/stats.py",
            "import util\n"
            "import json\n"
            "import os\n"
            "import sys\n"
            "\n"
            "nome = sys.argv[1]\n"
            "h = util.hipotenusa(3, 4)\n"
            'texto = json.dumps({"nome": nome, "h": h})\n'
            "dados = json.loads(texto)\n"
            'pasta = "saida_dir"\n'
            "os.mkdir(pasta)\n"
            "existe = os.path.exists(pasta)\n"
            'print(dados["nome"], dados["h"], existe, texto)\n',
        )
        shell_run(vm, "cd /proj", next_prompt="vibeOS /proj> ")
        out = shell_run(vm, "python stats.py teste", prompt="vibeOS /proj> ", timeout=30)
        check(
            "stats.py importa util/json/math/os/sys e cria pasta",
            "teste 5.0 True" in out and '"nome": "teste"' in out and '"h": 5.0' in out,
            out,
        )
        listing = shell_run(vm, "ls /proj", prompt="vibeOS /proj> ")
        check("/proj/saida_dir criada via os.mkdir", "saida_dir" in listing, listing)
        shell_run(vm, "cd /", next_prompt=PROMPT)

        # 7. Exemplos /exemplos/servidor.py e /exemplos/webapp.py instalados por `examples`
        ex_list = vm.run("ls /exemplos")
        check("/exemplos/servidor.py instalado por examples", "servidor.py" in ex_list, ex_list)
        check("/exemplos/webapp.py instalado por examples", "webapp.py" in ex_list, ex_list)

        # 8. Classes, heranca, __init__, metodos, atribuicao de atributos, isinstance e __str__
        write_py(
            vm,
            "/proj/oop.py",
            "class Animal:\n"
            "    especie = 'desconhecida'\n"
            "    def __init__(self, nome):\n"
            "        self.nome = nome\n"
            "    def falar(self):\n"
            "        return '...'\n"
            "    def __str__(self):\n"
            "        return f'Animal({self.nome})'\n"
            "\n"
            "class Cao(Animal):\n"
            "    especie = 'canideo'\n"
            "    def falar(self):\n"
            "        return 'au'\n"
            "    def __str__(self):\n"
            "        return f'Cao({self.nome}, idade={self.idade})'\n"
            "\n"
            "class Gato(Animal):\n"
            "    pass\n"
            "\n"
            "rex = Cao('Rex')\n"
            "rex.idade = 3\n"
            "rex.idade += 1\n"
            "miau = Gato('Mimi')\n"
            "print(str(rex))\n"
            "print(rex)\n"
            "print(rex.falar(), rex.especie)\n"
            "print(miau, miau.falar())\n"
            "print(isinstance(rex, Cao), isinstance(rex, Animal), isinstance(rex, Gato))\n"
            "print(isinstance(miau, Animal), isinstance(42, Animal))\n"
            "Cao.extra = 'ok'\n"
            "print(rex.extra, Cao.extra)\n",
        )
        out = vm.run("python /proj/oop.py", timeout=30)
        check(
            "oop.py testa class, heranca, __init__, metodos, attrs, isinstance e __str__",
            "Cao(Rex, idade=4)\n"
            "Cao(Rex, idade=4)\n"
            "au canideo\n"
            "Animal(Mimi) ...\n"
            "True True False\n"
            "True False\n"
            "ok ok\n"
            == out,
            out,
        )

        # 9. Modulo random: random, randint, choice, shuffle e erros
        write_py(
            vm,
            "/proj/rand_test.py",
            "import random\n"
            "\n"
            "vals = [random.random() for _ in range(20)]\n"
            "for v in vals:\n"
            "    assert 0.0 <= v < 1.0\n"
            "assert min(vals) != max(vals)\n"
            "ints = [random.randint(10, 20) for _ in range(50)]\n"
            "for n in ints:\n"
            "    assert 10 <= n <= 20\n"
            "assert min(ints) != max(ints)\n"
            "assert random.randint(7, 7) == 7\n"
            "try:\n"
            "    random.randint(5, 1)\n"
            "    assert False\n"
            "except ValueError:\n"
            "    pass\n"
            "xs = [1, 2, 3, 4, 5]\n"
            "t = ('a', 'b', 'c')\n"
            "s = 'xyz'\n"
            "assert random.choice(xs) in xs\n"
            "assert random.choice(t) in t\n"
            "assert random.choice(s) in s\n"
            "try:\n"
            "    random.choice([])\n"
            "    assert False\n"
            "except IndexError:\n"
            "    pass\n"
            "deck = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]\n"
            "orig = deck[:]\n"
            "res = random.shuffle(deck)\n"
            "assert res is None\n"
            "assert sorted(deck) == orig\n"
            "print('RANDOM_OK', deck != orig)\n",
        )
        out = vm.run("python /proj/rand_test.py", timeout=30)
        check(
            "random testa random(), randint(), choice(), shuffle() e erros",
            "RANDOM_OK True\n" == out,
            out,
        )

        # 10. CLI flags (-V, --version, -c, -)
        out = vm.run("python -V", timeout=15)
        check("python -V imprime versao", out == "Python 3.12.0 (vibeOS native)\n", out)
        out = vm.run("python --version", timeout=15)
        check("python --version imprime versao", out == "Python 3.12.0 (vibeOS native)\n", out)
        out = vm.run('python -c "print(sum([x*x for x in range(5)]))"', timeout=20)
        check("python -c soma quadrados -> 30", out == "30\n", out)
        out = vm.run('python -c "import sys; print(sys.argv)" foo bar', timeout=20)
        check("python -c passa sys.argv corretamente", out == "['-c', 'foo', 'bar']\n", out)
        out = vm.run("python -c 'print(\"HI\")'", timeout=20)
        check("python -c com aspas simples", out == "HI\n", out)
        out = vm.run("echo print(6 * 7) | python -", timeout=20)
        check("echo print(6 * 7) | python - -> 42", out == "42\n", out)

        # 11. lambda, dict comp, super(), sorted key/reverse, builtins, os.path, csv, re
        write_py(
            vm,
            "/proj/power.py",
            "import os\n"
            "import os.path\n"
            "import csv\n"
            "import re\n"
            "\n"
            "# lambda\n"
            "add = lambda x, y=1: x + y\n"
            "assert add(4) == 5 and add(4, 3) == 7\n"
            "assert (lambda: 99)() == 99\n"
            "def make_mul(n):\n"
            "    return lambda x: x * n\n"
            "assert make_mul(3)(7) == 21\n"
            "\n"
            "# sorted with key=lambda and reverse=True\n"
            "pairs = [('a', 3), ('b', 1), ('c', 2)]\n"
            "assert sorted(pairs, key=lambda x: x[1]) == [('b', 1), ('c', 2), ('a', 3)]\n"
            "assert sorted(pairs, key=lambda x: x[1], reverse=True) == [('a', 3), ('c', 2), ('b', 1)]\n"
            "\n"
            "# map, filter, any, all\n"
            "assert map(lambda x: x * 2, [1, 2, 3]) == [2, 4, 6]\n"
            "assert map(lambda a, b: a + b, [1, 2], [10, 20, 30]) == [11, 22]\n"
            "assert filter(lambda x: x % 2 == 0, range(6)) == [0, 2, 4]\n"
            "assert filter(None, [0, 1, '', 'ok', False, True]) == [1, 'ok', True]\n"
            "assert any([0, False, 3]) is True and any([0, '']) is False\n"
            "assert all([1, True, 'x']) is True and all([1, 0, True]) is False\n"
            "\n"
            "# chr, ord, hex, bin, oct, divmod, pow\n"
            "assert chr(65) == 'A' and ord('A') == 65\n"
            "assert hex(255) == '0xff' and hex(-16) == '-0x10'\n"
            "assert bin(10) == '0b1010' and bin(-5) == '-0b101'\n"
            "assert oct(8) == '0o10' and oct(-8) == '-0o10'\n"
            "assert divmod(17, 5) == (3, 2) and divmod(-7, 4) == (-2, 1)\n"
            "assert pow(2, 10) == 1024\n"
            "assert pow(2, 10, 1000) == 24\n"
            "assert pow(2, 10, mod=1000) == 24\n"
            "assert pow(3, -1, 11) == 4\n"
            "\n"
            "# dict comprehension\n"
            "sq = {k: k * k for k in range(5) if k % 2 == 0}\n"
            "assert sq == {0: 0, 2: 4, 4: 16}\n"
            "grid = {f'{i},{j}': i + j for i in range(2) for j in range(2)}\n"
            "assert grid == {'0,0': 0, '0,1': 1, '1,0': 1, '1,1': 2}\n"
            "\n"
            "# super() across 3-level inheritance\n"
            "class A:\n"
            "    tag = 'A'\n"
            "    def __init__(self, x):\n"
            "        self.x = x\n"
            "    def greet(self):\n"
            "        return f'A({self.x})'\n"
            "\n"
            "class B(A):\n"
            "    def __init__(self, x):\n"
            "        super().__init__(x + 1)\n"
            "    def greet(self):\n"
            "        return 'B>' + super().greet()\n"
            "\n"
            "class C(B):\n"
            "    def __init__(self, x):\n"
            "        super().__init__(x * 2)\n"
            "    def greet(self):\n"
            "        return 'C>' + super().greet()\n"
            "    def base_tag(self):\n"
            "        return super().tag\n"
            "\n"
            "c = C(5)\n"
            "assert c.x == 11\n"
            "assert c.greet() == 'C>B>A(11)'\n"
            "assert c.base_tag() == 'A'\n"
            "\n"
            "# os.path\n"
            "assert os.path.basename('/a/b/c.txt') == 'c.txt'\n"
            "assert os.path.basename('/a/b/') == ''\n"
            "assert os.path.basename('solo.py') == 'solo.py'\n"
            "assert os.path.dirname('/a/b/c.txt') == '/a/b'\n"
            "assert os.path.dirname('/a') == '/'\n"
            "assert os.path.dirname('/') == '/'\n"
            "assert os.path.dirname('solo.py') == ''\n"
            "assert os.path.splitext('a/b.tar.gz') == ('a/b.tar', '.gz')\n"
            "assert os.path.splitext('a.b/c') == ('a.b/c', '')\n"
            "assert os.path.splitext('.bashrc') == ('.bashrc', '')\n"
            "\n"
            "# csv\n"
            "lines = ['name,note,val', '\"Ana, M.\",\"hi \"\"there\"\"\",42', 'Bob,,7\\r\\n']\n"
            "rows = csv.reader(lines)\n"
            "assert rows == [['name', 'note', 'val'], ['Ana, M.', 'hi \"there\"', '42'], ['Bob', '', '7']]\n"
            "assert csv.format_row(rows[1]) == '\"Ana, M.\",\"hi \"\"there\"\"\",42'\n"
            "dumped = csv.dumps(rows)\n"
            "assert csv.reader(dumped.splitlines()) == rows\n"
            "\n"
            "# re\n"
            "assert re.search(r'\\d+', 'abc123def') == '123'\n"
            "assert re.search(r'cat|dog', 'my dog runs') == 'dog'\n"
            "assert re.search(r'xyz', 'abc') is None\n"
            "assert re.search(r'^hello', 'hello world') == 'hello'\n"
            "assert re.search(r'^world', 'hello world') is None\n"
            "assert re.search(r'end$', 'the end') == 'end'\n"
            "assert re.match(r'\\d+', '123abc') == '123'\n"
            "assert re.match(r'\\d+', 'abc123') is None\n"
            "assert re.findall(r'\\d+', 'a12b345c6') == ['12', '345', '6']\n"
            "assert re.findall(r'[a-z]+', '12foo34BAR56baz') == ['foo', 'baz']\n"
            "assert re.findall(r'[^0-9\\s]+', 'a1 b22 c') == ['a', 'b', 'c']\n"
            "assert re.findall(r'\\w+', 'hi_1, ok!') == ['hi_1', 'ok']\n"
            "assert re.findall(r'\\D+', '1ab23cd4') == ['ab', 'cd']\n"
            "assert re.findall(r'\\W+', 'a!@b#c') == ['!@', '#']\n"
            "assert re.findall(r'\\S+', '  x  yz\\t!') == ['x', 'yz', '!']\n"
            "assert re.findall(r'a.c', 'abc a\\nc axc') == ['abc', 'axc']\n"
            "assert re.findall(r'colou?r', 'color colour') == ['color', 'colour']\n"
            "assert re.findall(r'a\\.', 'a. ax a.') == ['a.', 'a.']\n"
            "assert re.findall(r'(a|ab)c', 'abc ac') == ['abc', 'ac']\n"
            "assert re.sub(r'\\d+', '#', 'a12b34') == 'a#b#'\n"
            "assert re.sub(r'a*', '-', 'b') == '-b-'\n"
            "print('POWER_OK')\n",
        )
        out = vm.run("python /proj/power.py", timeout=30)
        check(
            "power.py testa lambda, dict comp, super(), sorted key, builtins, os.path, csv e re",
            "POWER_OK\n" == out,
            out,
        )

        # 12. Native set, datetime e vibeos
        write_py(
            vm,
            "/proj/extra.py",
            "import datetime\n"
            "import json\n"
            "import re\n"
            "import vibeos\n"
            "\n"
            "# set literals, constructor, empty dict vs empty set\n"
            "assert isinstance({}, dict)\n"
            "s0 = set()\n"
            "assert isinstance(s0, set) and not isinstance(s0, dict)\n"
            "assert len(s0) == 0 and not s0 and repr(s0) == 'set()'\n"
            "s = {1, 2, 2, 3}\n"
            "assert len(s) == 3 and bool(s) is True\n"
            "assert s == {3, 1, 2} and s != {1, 2}\n"
            "assert repr({42}) == '{42}'\n"
            "assert 2 in s and 9 not in s\n"
            "assert sorted(list(s)) == [1, 2, 3]\n"
            "assert sum([x for x in s]) == 6\n"
            "assert set([1, 2, 2, 3]) == s\n"
            "assert set((4, 5, 4)) == {4, 5}\n"
            "assert {1, 2} | {2, 3} == {1, 2, 3}\n"
            "assert {1, 2} & {2, 3} == {2}\n"
            "assert {1, 2, 3} - {2} == {1, 3}\n"
            "assert {1} | {2, 3} & {3, 4} == {1, 3}\n"
            "s.add(4)\n"
            "s.add(2)\n"
            "assert s == {1, 2, 3, 4}\n"
            "s.discard(99)\n"
            "s.discard(4)\n"
            "assert s == {1, 2, 3}\n"
            "s.remove(2)\n"
            "assert s == {1, 3}\n"
            "try:\n"
            "    s.remove(2)\n"
            "    assert False\n"
            "except KeyError:\n"
            "    pass\n"
            "try:\n"
            "    s.add([1])\n"
            "    assert False\n"
            "except TypeError:\n"
            "    pass\n"
            "try:\n"
            "    _ = {[1]}\n"
            "    assert False\n"
            "except TypeError:\n"
            "    pass\n"
            "c = s.copy()\n"
            "c.clear()\n"
            "assert len(c) == 0 and s == {1, 3}\n"
            "assert s.union([3, 4]) == {1, 3, 4}\n"
            "assert s.intersection([3, 4]) == {3}\n"
            "assert s.difference([1]) == {3}\n"
            "total = 0\n"
            "for x in s:\n"
            "    total += x\n"
            "assert total == 4\n"
            "\n"
            "# datetime\n"
            "now = datetime.now()\n"
            "today = datetime.today()\n"
            "for k in ('year', 'month', 'day', 'hour', 'minute', 'second'):\n"
            "    assert isinstance(now[k], int)\n"
            "assert now['year'] >= 1970\n"
            "assert 1 <= now['month'] <= 12 and 1 <= now['day'] <= 31\n"
            "assert 0 <= now['hour'] <= 23 and 0 <= now['minute'] <= 59 and 0 <= now['second'] <= 59\n"
            "assert re.match(r'^\\d\\d\\d\\d-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d$', now['iso']) is not None\n"
            "assert re.match(r'^\\d\\d\\d\\d-\\d\\d-\\d\\d$', today) is not None\n"
            "assert json.loads(json.dumps(now)) == now\n"
            "\n"
            "# vibeos\n"
            "d = vibeos.date()\n"
            "assert d['year'] == now['year'] and d['month'] == now['month']\n"
            "assert re.match(r'^\\d\\d\\d\\d-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d$', d['iso']) is not None\n"
            "mem = vibeos.memory()\n"
            "assert isinstance(mem, int) and mem > 0\n"
            "# COPY/PASTE are gated to UI gestures in the kernel, so CLI calls return None / '' safely.\n"
            "assert vibeos.copy('ola') is None\n"
            "assert isinstance(vibeos.clipboard(), str)\n"
            "print('EXTRA_OK')\n",
        )
        out = vm.run("python /proj/extra.py", timeout=30)
        check(
            "extra.py testa set, datetime e vibeos",
            "EXTRA_OK\n" == out,
            out,
        )

        # 13. collections e itertools
        write_py(
            vm,
            "/proj/col_iter.py",
            "import collections\n"
            "import itertools\n"
            "import sys\n"
            "\n"
            "# collections.Counter e most_common\n"
            "assert collections.Counter() == {}\n"
            "assert collections.Counter(None) == {}\n"
            "c = collections.Counter(['a', 'b', 'a', 'c', 'a', 'b'])\n"
            "assert c == {'a': 3, 'b': 2, 'c': 1}\n"
            "assert collections.Counter('abca') == {'a': 2, 'b': 1, 'c': 1}\n"
            "assert collections.Counter({'x': 4, 'y': 2}) == {'x': 4, 'y': 2}\n"
            "assert collections.Counter([(1, 'a'), (1, 'a'), (2, 'b')]) == {(1, 'a'): 2, (2, 'b'): 1}\n"
            "assert collections.most_common(c) == [('a', 3), ('b', 2), ('c', 1)]\n"
            "assert collections.most_common(c, 2) == [('a', 3), ('b', 2)]\n"
            "assert collections.most_common(c, 0) == []\n"
            "assert collections.most_common(c, None) == [('a', 3), ('b', 2), ('c', 1)]\n"
            "try:\n"
            "    collections.Counter([[1]])\n"
            "    assert False\n"
            "except TypeError:\n"
            "    pass\n"
            "\n"
            "# itertools.chain, islice, repeat, product\n"
            "assert itertools.chain([1, 2], (3, 4), 'ab') == [1, 2, 3, 4, 'a', 'b']\n"
            "assert itertools.chain() == []\n"
            "assert itertools.islice(range(10), 4) == [0, 1, 2, 3]\n"
            "assert itertools.islice(range(10), 2, 6) == [2, 3, 4, 5]\n"
            "assert itertools.islice(range(10), 1, 8, 2) == [1, 3, 5, 7]\n"
            "assert itertools.islice(range(10), 7, None) == [7, 8, 9]\n"
            "assert itertools.islice(range(5), None, 4, 2) == [0, 2]\n"
            "assert itertools.repeat('x', 3) == ['x', 'x', 'x']\n"
            "assert itertools.repeat(1, 0) == []\n"
            "assert itertools.product([1, 2], ['a', 'b']) == [(1, 'a'), (1, 'b'), (2, 'a'), (2, 'b')]\n"
            "assert itertools.product([1, 2], []) == []\n"
            "print('COL_ITER_OK', sys.argv)\n",
        )
        shell_run(vm, "cd /proj", next_prompt="vibeOS /proj> ")
        out = shell_run(vm, "python -m col_iter um dois", prompt="vibeOS /proj> ", timeout=30)
        check(
            "python -m col_iter testa collections, itertools e sys.argv",
            "COL_ITER_OK ['col_iter.py', 'um', 'dois']\n" == out,
            out,
        )
        shell_run(vm, "cd /", next_prompt=PROMPT)

        # 14. Modulo db persistente e /exemplos/tarefas.py
        write_py(
            vm,
            "/proj/db_test.py",
            "import db\n"
            "\n"
            'path = "/proj/teste.db"\n'
            "assert db.tables(path) == []\n"
            'db.create_table(path, "notas")\n'
            'db.create_table(path, "itens")\n'
            'assert db.tables(path) == ["itens", "notas"]\n'
            'id1 = db.insert(path, "itens", {"nome": "cafe", "ok": False})\n'
            'id2 = db.insert(path, "itens", {"nome": "pao", "ok": True})\n'
            'id3 = db.insert(path, "itens", {"nome": "leite", "ok": False})\n'
            "assert (id1, id2, id3) == (1, 2, 3)\n"
            'all_rows = db.select(path, "itens")\n'
            "assert len(all_rows) == 3\n"
            'assert all_rows[0]["nome"] == "cafe" and all_rows[0]["ok"] is False\n'
            'done_rows = db.select(path, "itens", where={"ok": True})\n'
            'assert len(done_rows) == 1 and done_rows[0]["id"] == 2 and done_rows[0]["nome"] == "pao"\n'
            'todo_rows = db.select(path, "itens", {"ok": False})\n'
            "assert len(todo_rows) == 2\n"
            'assert db.update(path, "itens", 1, {"id": 99, "ok": True}) is True\n'
            'assert db.update(path, "itens", 999, {"ok": True}) is False\n'
            'updated = db.select(path, "itens", where={"id": 1})\n'
            'assert len(updated) == 1 and updated[0]["ok"] is True and updated[0]["id"] == 1\n'
            'assert db.delete(path, "itens", 2) is True\n'
            'assert db.delete(path, "itens", 2) is False\n'
            'remaining = db.select(path, "itens")\n'
            'assert [r["id"] for r in remaining] == [1, 3]\n'
            'print("DB_OK")\n',
        )
        out = vm.run("python /proj/db_test.py", timeout=30)
        check(
            "db_test.py testa create_table, insert, select (com/sem where), update, delete e tables",
            "DB_OK\n" == out,
            out,
        )

        shell_run(vm, "cd /exemplos", next_prompt="vibeOS /exemplos> ")
        out = shell_run(vm, "python /exemplos/tarefas.py add comprar cafe", prompt="vibeOS /exemplos> ", timeout=30)
        check("tarefas.py add cria #1 comprar cafe", "Criada #1: comprar cafe" in out, out)
        out = shell_run(vm, "python /exemplos/tarefas.py list", prompt="vibeOS /exemplos> ", timeout=30)
        check("tarefas.py list mostra [ ] #1 comprar cafe", "[ ] #1 comprar cafe" in out, out)
        out = shell_run(vm, "python /exemplos/tarefas.py done 1", prompt="vibeOS /exemplos> ", timeout=30)
        check("tarefas.py done 1 conclui #1", "Concluida #1" in out, out)
        out = shell_run(vm, "python /exemplos/tarefas.py list", prompt="vibeOS /exemplos> ", timeout=30)
        check("tarefas.py list mostra [x] #1 comprar cafe", "[x] #1 comprar cafe" in out, out)
        shell_run(vm, "cd /", next_prompt=PROMPT)

        # 15. Modulo hashlib (SHA-256)
        out = vm.run(
            'python -c \'import hashlib; print(hashlib.sha256("abc")); print(hashlib.sha256(""))\'',
            timeout=20,
        )
        check(
            "hashlib.sha256 corresponde aos vetores NIST para 'abc' e ''",
            out
            == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n"
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n",
            out,
        )

        # 16. Modulos base64, urllib.parse e scaffolding python -m new
        write_py(
            vm,
            "/proj/web_utils.py",
            "import base64\n"
            "import urllib.parse\n"
            "from urllib.parse import quote, unquote, urlencode\n"
            "\n"
            "# base64\n"
            'assert base64.b64encode("") == ""\n'
            'assert base64.b64encode("f") == "Zg=="\n'
            'assert base64.b64encode("fo") == "Zm8="\n'
            'assert base64.b64encode("foo") == "Zm9v"\n'
            'assert base64.b64encode("Hello, vibeOS!") == "SGVsbG8sIHZpYmVPUyE="\n'
            'assert base64.b64decode("") == ""\n'
            'assert base64.b64decode("Zg==") == "f"\n'
            'assert base64.b64decode("Zm8=") == "fo"\n'
            'assert base64.b64decode("Zm9v") == "foo"\n'
            'msg = "olá vibeOS!"\n'
            "assert base64.b64decode(base64.b64encode(msg)) == msg\n"
            'for bad in ("abc", "ab$=", "a===", "YW==YW==", "YR==", "/w=="):\n'
            "    try:\n"
            "        base64.b64decode(bad)\n"
            "        assert False\n"
            "    except ValueError:\n"
            "        pass\n"
            "\n"
            "# urllib.parse\n"
            'assert urllib.parse.quote("A-Za-z0-9-_.~") == "A-Za-z0-9-_.~"\n'
            'assert quote("olá mundo/a?b=c&d#e") == "ol%C3%A1%20mundo%2Fa%3Fb%3Dc%26d%23e"\n'
            'assert urllib.parse.unquote("ol%C3%A1%20mundo%2Fa%3fb%3Dc") == "olá mundo/a?b=c"\n'
            'assert unquote("100%ZZ%") == "100%ZZ%"\n'
            'assert unquote("a+b") == "a+b"\n'
            'assert urlencode({"nome": "Ana Maria", "q": "a/b&c", "n": 42}) == "nome=Ana%20Maria&q=a%2Fb%26c&n=42"\n'
            'assert urllib.parse.urlencode({}) == ""\n'
            'print("WEB_UTILS_OK")\n',
        )
        out = vm.run("python /proj/web_utils.py", timeout=30)
        check(
            "web_utils.py testa base64.{b64encode,b64decode} e urllib.parse.{quote,unquote,urlencode}",
            "WEB_UTILS_OK\n" == out,
            out,
        )

        # 17. Helpers HTTP: parse_query, json_response e html_response
        write_py(
            vm,
            "/proj/http_helpers.py",
            "import http, json\n"
            "\n"
            'q = http.parse_query("/api?a=1&b=ola%20mundo#topo")\n'
            'assert q == {"a": "1", "b": "ola mundo"}\n'
            'assert http.parse_query("/api") == {}\n'
            'assert http.parse_query("/api?flag&x=1=2&&=skip") == {"flag": "", "x": "1=2"}\n'
            'jr = http.json_response({"ok": True, "n": 3})\n'
            'assert jr[0] == 200 and jr[1] == "application/json; charset=utf-8"\n'
            'assert json.loads(jr[2]) == {"ok": True, "n": 3}\n'
            'jr2 = http.json_response({"erro": "nao"}, status=404)\n'
            'assert jr2[0] == 404 and json.loads(jr2[2]) == {"erro": "nao"}\n'
            'hr = http.html_response("<h1>oi</h1>")\n'
            'assert hr == (200, "text/html; charset=utf-8", "<h1>oi</h1>")\n'
            'hr2 = http.html_response("<p>ok</p>", 201)\n'
            'assert hr2 == (201, "text/html; charset=utf-8", "<p>ok</p>")\n'
            'for bad in (99, 600):\n'
            "    try:\n"
            '        http.json_response({}, status=bad)\n'
            "        assert False\n"
            "    except ValueError:\n"
            "        pass\n"
            'print("HTTP_HELPERS_OK")\n',
        )
        out = vm.run("python /proj/http_helpers.py", timeout=30)
        check(
            "http_helpers.py testa http.parse_query, http.json_response e http.html_response",
            "HTTP_HELPERS_OK\n" == out,
            out,
        )

        vm.send("python -m new cli /meu_cli\r")
        q1 = vm.until("ao? ", timeout=20)
        check(
            "python -m new cli /meu_cli pede permissao para /meu_cli/app.py",
            "quer mudar /meu_cli/app.py." in q1,
            q1,
        )
        vm.send("s")
        q2 = vm.until("ao? ", timeout=20)
        check(
            "python -m new cli /meu_cli pede permissao para /meu_cli/README.md",
            "quer mudar /meu_cli/README.md." in q2,
            q2,
        )
        vm.send("s")
        out = vm.until(PROMPT, timeout=20).removesuffix(PROMPT)
        check(
            "python -m new cli /meu_cli cria projeto e imprime confirmacao",
            "Projeto 'cli' criado em /meu_cli (app.py, README.md)\n" in out,
            out,
        )
        listing = vm.run("ls /meu_cli", timeout=15)
        check(
            "/meu_cli contem app.py e README.md",
            "app.py" in listing and "README.md" in listing,
            listing,
        )
        out = vm.run("python /meu_cli/app.py", timeout=30)
        payload = json.loads(out)
        check(
            "python /meu_cli/app.py corre e devolve JSON valido",
            payload == {"ok": True, "programa": "/meu_cli/app.py", "argumentos": []},
            out,
        )
        out = vm.run("python /meu_cli/app.py alfa beta", timeout=30)
        payload = json.loads(out)
        check(
            "python /meu_cli/app.py passa sys.argv corretamente",
            payload == {"ok": True, "programa": "/meu_cli/app.py", "argumentos": ["alfa", "beta"]},
            out,
        )


def server(qemu: str, image: str) -> None:
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        door = free.getsockname()[1]
    with socket.socket() as free3:
        free3.bind(("127.0.0.1", 0))
        door3 = free3.getsockname()[1]
    extra = (
        "-netdev",
        f"user,id=net,hostfwd=tcp:127.0.0.1:{door}-:8000,hostfwd=tcp:127.0.0.1:{door3}-:8001",
        "-device",
        "virtio-net-device,netdev=net",
        "-global",
        "virtio-mmio.force-legacy=false",
    )
    with VM(qemu, image, extra=extra) as vm:
        check("servidor python encontra a placa de rede", "\nREDE OK\n" in vm.boot())
        write_py(
            vm,
            "/srv.py",
            "import http, json\n"
            "\n"
            "def handler(method, path):\n"
            '    return (200, "application/json", json.dumps({"ok": True, "path": path}))\n'
            "\n"
            'print("PRONTO")\n'
            "http.serve(8000, handler, max_requests=1)\n",
        )
        vm.send("python /srv.py\r")
        vm.until("PRONTO\n", timeout=30)
        question = vm.until("ao? ", timeout=10)
        check("pergunta permissao para porta 8000 em /srv.py", "/srv.py quer atender quem ligar para a porta 8000." in question, question)
        vm.send("s")

        status = None
        body = b""
        for _ in range(50):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{door}/ola", timeout=10) as resp:
                    status = resp.status
                    body = resp.read()
                break
            except (ConnectionResetError, urllib.error.URLError):
                time.sleep(0.05)
        check("HTTP GET /ola devolve 200", status == 200, f"status={status!r}, body={body!r}")
        payload = json.loads(body.decode())
        check(
            'HTTP GET /ola devolve JSON {"ok": true, "path": "/ola"}',
            payload == {"ok": True, "path": "/ola"},
            payload,
        )
        vm.until(PROMPT, timeout=15)
        check("/srv.py termina e devolve o prompt", True)

        # Handler de 3 argumentos (method, path, body) com POST JSON real do host
        write_py(
            vm,
            "/srv3.py",
            "import http, json\n"
            "\n"
            "def handler(method, path, body):\n"
            '    if method == "POST" and path.startswith("/api/echo"):\n'
            "        q = http.parse_query(path)\n"
            "        dados = json.loads(body)\n"
            '        return http.json_response({"ok": True, "method": method, "query": q, "body": dados}, status=201)\n'
            '    return http.html_response("<h1>oi</h1>")\n'
            "\n"
            'print("PRONTO3")\n'
            "http.serve(8001, handler, max_requests=2)\n",
        )
        vm.send("python /srv3.py\r")
        vm.until("PRONTO3\n", timeout=30)
        question = vm.until("ao? ", timeout=10)
        check(
            "pergunta permissao para porta 8001 em /srv3.py",
            "/srv3.py quer atender quem ligar para a porta 8001." in question,
            question,
        )
        vm.send("s")

        post_data = json.dumps({"msg": "ola vibeOS", "n": 7}).encode("utf-8")
        p_status = None
        p_ctype = ""
        p_body = b""
        for _ in range(50):
            try:
                req = urllib.request.Request(
                    f"http://127.0.0.1:{door3}/api/echo?a=1&b=ola%20mundo",
                    data=post_data,
                    headers={"Content-Type": "application/json"},
                    method="POST",
                )
                with urllib.request.urlopen(req, timeout=10) as resp:
                    p_status = resp.status
                    p_ctype = resp.headers.get("Content-Type", "")
                    p_body = resp.read()
                break
            except (ConnectionResetError, urllib.error.URLError):
                time.sleep(0.05)
        check(
            "HTTP POST 3-arg devolve 201 application/json",
            p_status == 201 and p_ctype.startswith("application/json"),
            f"status={p_status!r}, ctype={p_ctype!r}, body={p_body!r}",
        )
        p_payload = json.loads(p_body.decode())
        check(
            "HTTP POST 3-arg recebe query e corpo JSON completos",
            p_payload == {
                "ok": True,
                "method": "POST",
                "query": {"a": "1", "b": "ola mundo"},
                "body": {"msg": "ola vibeOS", "n": 7},
            },
            p_payload,
        )

        h_status = None
        h_ctype = ""
        h_body = b""
        for _ in range(50):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{door3}/pagina", timeout=10) as resp:
                    h_status = resp.status
                    h_ctype = resp.headers.get("Content-Type", "")
                    h_body = resp.read()
                break
            except (ConnectionResetError, urllib.error.URLError):
                time.sleep(0.05)
        check(
            "HTTP GET /pagina devolve 200 text/html <h1>oi</h1>",
            h_status == 200 and h_ctype.startswith("text/html") and h_body == b"<h1>oi</h1>",
            f"status={h_status!r}, ctype={h_ctype!r}, body={h_body!r}",
        )
        vm.until(PROMPT, timeout=15)
        check("/srv3.py termina e devolve o prompt", True)

        # Cliente HTTP nativo (http.get e http.post) contra servidor local no Mac.
        class LocalAPI(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_: object) -> None:
                pass

            def do_GET(self) -> None:
                if self.path == "/dados":
                    data = json.dumps({"ok": True, "origem": "mac", "n": 42}).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
                else:
                    self.send_response(404)
                    self.send_header("Content-Length", "0")
                    self.send_header("Connection", "close")
                    self.end_headers()

            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length)
                payload = json.loads(raw.decode())
                if self.path == "/api/generate":
                    received_generate.append(payload)
                    prompt_text = str(payload.get("prompt", ""))
                    model_name = str(payload.get("model", ""))
                    tail = prompt_text.splitlines()[-1] if prompt_text else ""
                    data = json.dumps({
                        "response": f"Resumo recebido: {tail} ({model_name})",
                    }).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
                    return
                data = json.dumps({
                    "path": self.path,
                    "content_type": self.headers.get("Content-Type"),
                    "body": payload,
                }).encode()
                self.send_response(201)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(data)

        received_generate: list[dict[str, object]] = []
        local = http.server.ThreadingHTTPServer(("127.0.0.1", 0), LocalAPI)
        threading.Thread(target=local.serve_forever, daemon=True).start()
        try:
            port = local.server_port
            write_py(
                vm,
                "/cli.py",
                "import http, json\n"
                "\n"
                f'resp = http.get("http://10.0.2.2:{port}/dados")\n'
                'dados = json.loads(resp["body"])\n'
                'print("GET", resp["status"], dados["ok"], dados["origem"], dados["n"], resp["headers"]["content-type"])\n'
                f'post_body = json.dumps({{"msg": "ola"}})\n'
                f'presp = http.post("http://10.0.2.2:{port}/eco", post_body)\n'
                'pdados = json.loads(presp["body"])\n'
                'print("POST", presp["status"], pdados["path"], pdados["content_type"], pdados["body"]["msg"])\n',
            )
            vm.send("python /cli.py\r")
            question = vm.until("ao? ", timeout=20)
            check(
                "pergunta permissao para /cli.py ligar a 10.0.2.2",
                "/cli.py quer ligar-se a 10.0.2.2" in question,
                question,
            )
            vm.send("t")
            out = vm.until(PROMPT, timeout=20).removesuffix(PROMPT)
            check(
                "http.get /dados devolve 200 e JSON valido",
                "GET 200 True mac 42 application/json" in out,
                out,
            )
            check(
                "http.post /eco devolve 201 e ecoa JSON",
                "POST 201 /eco application/json ola" in out,
                out,
            )

            # /exemplos/agente.py contra POST /api/generate com persistencia em agente.db
            vm.run("examples")
            shell_run(vm, "cd /exemplos", next_prompt="vibeOS /exemplos> ")
            vm.send(
                f"python /exemplos/agente.py --url http://10.0.2.2:{port}/api/generate "
                "--file /exemplos/dados.txt resume as despesas\r"
            )
            question = vm.until("ao? ", timeout=20)
            check(
                "pergunta permissao para /exemplos/agente.py ligar a 10.0.2.2",
                "/exemplos/agente.py quer ligar-se a 10.0.2.2" in question,
                question,
            )
            vm.send("s")
            out = vm.until("vibeOS /exemplos> ", timeout=30).removesuffix("vibeOS /exemplos> ")
            check(
                "agente.py imprime Resumo recebido:",
                "Resumo recebido:" in out,
                out,
            )
            check(
                "servidor /api/generate recebeu model e conteudo de dados.txt",
                len(received_generate) == 1
                and bool(received_generate[0].get("model"))
                and "Almoço;18.50" in str(received_generate[0].get("prompt", ""))
                and "resume as despesas" in str(received_generate[0].get("prompt", "")),
                received_generate,
            )
            hist = shell_run(vm, "python /exemplos/agente.py --history", prompt="vibeOS /exemplos> ", timeout=30)
            check(
                "agente.py --history mostra prompt e resposta persistidos",
                "#1" in hist and "resume as despesas" in hist and "Resumo recebido:" in hist,
                hist,
            )
            shell_run(vm, "cd /", next_prompt=PROMPT)
        finally:
            local.shutdown()
            local.server_close()

        # python -m http.server 8000 --once dentro de /exemplos
        with open("programs/exemplos/dados.txt", "rb") as f:
            expected_dados = f.read()
        shell_run(vm, "cd /exemplos", next_prompt="vibeOS /exemplos> ")
        vm.send("python -m http.server 8000 --once\r")
        vm.until("Serving HTTP on 0.0.0.0 port 8000 ...\n", timeout=30)
        question = vm.until("ao? ", timeout=10)
        check(
            "http.server pergunta permissao para porta 8000",
            "quer atender quem ligar para a porta 8000." in question,
            question,
        )
        vm.send("s")

        status = None
        body = b""
        for _ in range(50):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{door}/dados.txt", timeout=10) as resp:
                    status = resp.status
                    body = resp.read()
                break
            except (ConnectionResetError, urllib.error.URLError):
                time.sleep(0.05)
        check(
            "http.server GET /dados.txt devolve 200",
            status == 200,
            f"status={status!r}, body={body!r}",
        )
        check(
            "http.server GET /dados.txt devolve conteudo exato com Almoço;18.50",
            body == expected_dados and "Almoço;18.50" in body.decode("utf-8"),
            body,
        )
        vm.until("vibeOS /exemplos> ", timeout=15)
        check("python -m http.server --once termina e devolve o prompt", True)
        shell_run(vm, "cd /", next_prompt=PROMPT)


def editor(qemu: str, image: str) -> None:
    with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder) as vm:
        vm.boot()

        # 1. Abrir /exemplos/relatorio.py no Editor e correr com Ctrl+R
        vm.run("examples")
        opening(vm, "Editor", lambda: vm.run("open /exemplos/relatorio.py"))
        vm.keys("ctrl-r")
        eventually(
            "Ctrl+R no Editor cria /exemplos/resultado.txt com Total: 45.35",
            lambda: bool(re.search(r"Total:\s+45\.35", vm.run("cat /exemplos/resultado.txt"))),
            timeout=15,
        )
        result = vm.run("cat /exemplos/resultado.txt")
        check(
            "/exemplos/resultado.txt do Editor inclui Almoço/18.50",
            "Almoço" in result or "18.50" in result,
            result,
        )
        if "Terminal" in vm.run("tasks"):
            close(vm, "Terminal")
        close(vm, "Editor")

        # 2. Erro de sintaxe ao vivo no Editor (Checker)
        write_py(
            vm,
            "/erro_editor.py",
            "x = 1\n"
            "if x == 1\n"
            "    print(x)\n",
        )
        x, y = opening(vm, "Editor", lambda: vm.run("open /erro_editor.py"))
        time.sleep(1.0)

        def line_has_error(line: int) -> bool:
            picture = vm.picture()
            top = y + FIRST_LINE + line * LINE_HEIGHT
            return (
                picture.at(x + 1, top + LINE_HEIGHT // 2) == BAD
                and picture.count(ERROR_BG, (x + 4, top, 300, LINE_HEIGHT)) > 1000
            )

        def line_is_clean(line: int) -> bool:
            picture = vm.picture()
            top = y + FIRST_LINE + line * LINE_HEIGHT
            return picture.at(x + 1, top + LINE_HEIGHT // 2) != BAD

        eventually("Editor destaca erro Python na linha 2", lambda: line_has_error(1), timeout=8)
        check("linhas 1 e 3 nao estao marcadas como erro", line_is_clean(0) and line_is_clean(2))
        close(vm, "Editor")

        # 3. Abrir /exemplos/janela.py com modulo ui nativo
        vm.send("python /exemplos/janela.py\r")
        vm.until("python /exemplos/janela.py\n", timeout=10)
        eventually("janela.py abre janela nativa", lambda: corner(vm) is not None, timeout=10)
        wx, wy = vm.window()

        def has_ui_shapes() -> bool:
            picture = vm.picture()
            area = (wx, wy, 360, 220)
            return (
                picture.count(0xFF6B35, area) > 10000
                and picture.count(0x4FD18B, area) > 4000
                and picture.count(0x182030, area) > 20000
            )

        eventually("janela.py desenha retangulo 0xFF6B35, circulo 0x4FD18B e fundo 0x182030", has_ui_shapes, timeout=10)
        check("ponto (300, 175) comeca no fundo 0x182030", vm.picture().at(wx + 300, wy + 175) == 0x182030)
        vm.click(wx + 300, wy + 175)
        eventually(
            "clique em janela.py desenha circulo colorido",
            lambda: vm.picture().at(wx + 300, wy + 175) != 0x182030,
            timeout=8,
        )
        vm.click(wx + 18, wy - 16)
        vm.until(PROMPT, timeout=15)
        eventually("janela.py fecha e volta ao desktop vazio", lambda: corner(vm) is None, timeout=10)

        # 4. Abrir /exemplos/painel.py com ui, db, vibeos e datetime
        shell_run(vm, "cd /exemplos", next_prompt="vibeOS /exemplos> ")
        out = shell_run(vm, "python /exemplos/tarefas.py add Rever painel", prompt="vibeOS /exemplos> ", timeout=30)
        check("tarefas.py add cria tarefa para painel.py", "Criada #1: Rever painel" in out, out)
        vm.send("python /exemplos/painel.py\r")
        vm.until("python /exemplos/painel.py\n", timeout=10)
        eventually("painel.py abre janela nativa", lambda: corner(vm) is not None, timeout=10)
        px, py = vm.window()

        def has_painel_chrome() -> bool:
            picture = vm.picture()
            header = (px, py, 420, 64)
            bar = (px, py + 64, 420, 4)
            return (
                picture.count(0x161B26, header) > 20000
                and picture.count(0x38BDF8, bar) > 1500
            )

        eventually(
            "painel.py desenha cabecalho escuro 0x161B26 e barra ciano 0x38BDF8",
            has_painel_chrome,
            timeout=10,
        )
        badge_area = (px + 16, py + 104, 42, 22)
        eventually(
            "painel.py mostra tarefa pendente [ ] em ambar 0xF59E0B",
            lambda: (pic := vm.picture()).count(0xF59E0B, badge_area) >= 3
            and pic.count(0x4FD18B, badge_area) == 0,
            timeout=10,
        )
        vm.click(px + 120, py + 115)
        eventually(
            "clique na tarefa alterna para [x] em verde 0x4FD18B",
            lambda: (pic := vm.picture()).count(0x4FD18B, badge_area) >= 3
            and pic.count(0xF59E0B, badge_area) == 0,
            timeout=10,
        )
        vm.click(px + 18, py - 16)
        vm.until("vibeOS /exemplos> ", timeout=15)
        eventually("painel.py fecha e volta ao desktop vazio", lambda: corner(vm) is None, timeout=10)
        shell_run(vm, "cd /", next_prompt=PROMPT)


if __name__ == "__main__":
    terminal(sys.argv[1], sys.argv[2])
    server(sys.argv[1], sys.argv[2])
    editor(sys.argv[1], sys.argv[2])
