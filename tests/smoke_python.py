"""O Python no vibeOS: no terminal e no Editor do ambiente de trabalho."""

import re
import sys
import tempfile
import time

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


if __name__ == "__main__":
    terminal(sys.argv[1], sys.argv[2])
    editor(sys.argv[1], sys.argv[2])
