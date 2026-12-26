"""Exercita o arranque, o terminal, o relógio e as tarefas do kernel na QEMU."""

import re
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from vm import MACHINES, PROMPT, VM, check


def tasks(vm: VM) -> dict[str, tuple[int, str, int]]:
    """O que `tasks` mostra: nome -> (id, estado, milissegundos de CPU)."""
    rows = re.findall(r"^ *(\d+)  (.+?) {2,}(a correr|pronta|a dormir|a espera) +(\d+)\.(\d{3}) s$", vm.run("tasks"), re.M)
    return {name: (int(id), state, int(s) * 1_000 + int(ms)) for id, name, state, s, ms in rows}


def number(pattern: str, text: str) -> int:
    found = re.search(pattern, text)
    check(f"numero em {pattern!r}", found, text)
    return int(found[1])


def room(image: str) -> int:
    """Quantos KiB sobram entre o fim do kernel e o fim dos 128 MiB da VM."""
    data = Path(image).read_bytes()
    first, = struct.unpack_from("<Q", data, 32)
    size, count = struct.unpack_from("<HH", data, 54)
    parts = (struct.unpack_from("<IIQQQQQ", data, first + at * size) for at in range(count))
    end = max(start + wide for kind, _, _, start, _, _, wide in parts if kind == 1)
    return (0x4800_0000 - end) // 1024


def smoke(qemu: str, image: str, machine: str) -> None:
    with VM(qemu, image, machine) as vm:
        banner = vm.boot()
        check(f"arranque em {machine}", all(f"{part} OK\n" in banner for part in ("SVC", "MEMORIA", "TIMER", "SCHED", "4 CPUS")), banner)
        check("echo", vm.run("echo ola") == "ola\n")

        check("a linha pode ser corrigida", vm.run("echo olá\x1b[D\x1b[Dxx\x7f\x05!", echo=False) == "oxlá!\n")
        check("a seta para cima repete", vm.run("\x1b[A", echo=False) == "oxlá!\n")
        check("calculadora", vm.run("calc (2+3)*4^2") == "80\n" and vm.run("calc 0.1+0.2") == "0.3\n")
        check("calculadora explica o erro", "ERRO valor_invalido: divisao por zero" in vm.run("calc 1/0"))
        vm.send("calc\rx = 2^10\rx/3\r")
        check("calculadora com variaveis", "341.333333333333\n" in vm.until("calc> x/3\n341.333333333333\n"))
        vm.run("", echo=False)

        vm.send("sleep 9000\r")
        vm.until("sleep 9000\n")
        start = time.monotonic()
        vm.send("\x03")
        check("Ctrl+C para um comando", "ERRO interrompido" in vm.until(PROMPT) and time.monotonic() - start < 2)
        vm.send("echo nada\x03")
        check("Ctrl+C apaga a linha", "^C\n" in vm.until(PROMPT))

        check("usa a RAM toda", 0 <= room(image) - number(r"usados de (\d+) KiB", vm.run("mem")) < 1024)

        before = number(r"ticks: (\d+); outras IRQ: 0\n", vm.run("ticks"))
        start = time.monotonic()
        check("sleep", vm.run("sleep 500") == "Acordei\n")
        elapsed = time.monotonic() - start
        check("sleep nao acorda antes do tempo", elapsed >= 0.49, elapsed)
        after = number(r"ticks: (\d+); outras IRQ: 0\n", vm.run("ticks"))
        check("o relogio marca 100 ticks por segundo", 45 <= after - before <= 45 + elapsed * 110, (before, after, elapsed))

        letters = vm.run("demo").strip()
        turns = len(re.findall("AB|BA", letters))
        check("duas tarefas que nao cedem a vez revezam-se", sorted(letters) == ["A"] * 16 + ["B"] * 16 and turns >= 6, letters)

        vm.run("loop")
        check("o terminal responde com uma tarefa presa", vm.run("echo vivo") == "vivo\n")
        first = tasks(vm)
        vm.run("sleep 500")
        second = tasks(vm)
        check("a tarefa presa gasta CPU", second["presa"][2] - first["presa"][2] >= 200, (first, second))
        check("o kernel recusa matar-se", "ERRO valor_invalido" in vm.run("kill 0"))
        vm.run(f"kill {second['presa'][0]}")
        check("kill acaba com a presa", "presa" not in tasks(vm))
        # Três presas ao mesmo tempo, cada uma com um CPU só para ela.
        for _ in range(3):
            vm.run("loop")
        def spent() -> dict[str, int]:
            return {id: int(seconds) * 1000 + int(rest) for id, seconds, rest in re.findall(r"^ *(\d+)  presa .* (\d+)\.(\d+) s$", vm.run("tasks"), re.M)}
        first, start = spent(), time.monotonic()
        vm.run("sleep 700")
        second, elapsed = spent(), (time.monotonic() - start) * 1000
        work = [second[id] - first[id] for id in second]
        check("tres tarefas presas correm mesmo ao mesmo tempo", len(work) == 3 and sum(work) > 2 * elapsed, (work, elapsed))
        for id in second:
            vm.run(f"kill {id}")

        idle = tasks(vm)["ocioso"][2]
        vm.run("sleep 500")
        check("sem trabalho, o CPU dorme", tasks(vm)["ocioso"][2] - idle >= 200)

        # Mais tarefas do que lugares, com as pilhas a serem reutilizadas.
        for _ in range(3):
            count = 0
            while "ERRO sem_espaco" not in vm.run("loop"):
                count += 1
            for id, state, _ in [row for name, row in tasks(vm).items() if name == "presa"]:
                vm.run(f"kill {id}")
            for id in re.findall(r"^ *(\d+)  presa", vm.run("tasks"), re.M):
                vm.run(f"kill {id}")
            check("encher e esvaziar a lista de tarefas", count >= 60 and "presa" not in tasks(vm), count)


if __name__ == "__main__":
    with ThreadPoolExecutor() as pool:
        list(pool.map(lambda machine: smoke(sys.argv[1], sys.argv[2], machine), MACHINES))
