"""Programas em EL0: correm, acabam, e nada do que façam de mal passa deles."""

import re
import sys
import time

from vm import MACHINES, VM, check


def used_memory(vm: VM) -> int:
    return int(re.search(r"memoria: (\d+) KiB", vm.run("mem"))[1])


def programs(qemu: str, image: str, machine: str) -> None:
    with VM(qemu, image, machine) as vm:
        vm.boot()
        check("um programa recebe argumentos", vm.run("ola Diogo e Ana") == "Olá, Diogo e Ana!\n")
        vm.send("ola\r")
        vm.until("Como te chamas? ")
        vm.send("Rita\r")
        check("e lê do terminal", "Olá, Rita!\n" in vm.until("vibeOS> "))

        address = r"0x[0-9a-f]+, em 0x[0-9a-f]+\n"
        memory = "mexeu em memoria que nao e sua: " + address
        jump = "saltou para um sitio que nao e codigo: " + address
        for command, reason in {
            "nulo": memory, "kernel": memory, "ler kernel": memory, "codigo": memory, "constante": memory,
            "saltar": jump, "dados": jump, "pilha": "a pilha encheu, em .*\n",
            "privilegiada": "instrucao que nao existe ou que so o kernel pode usar, em .*\n",
            "brk": r"parou-se a si proprio \(brk\), em .*\n",
        }.items():
            answer = vm.run(f"asneiras {command}")
            check(f"asneiras {command}", re.fullmatch("ERRO programa_falhou: " + reason, answer), answer)
        check("panic de um programa", "de propósito\nERRO programa_falhou: acabou com o codigo 101\n" in vm.run("asneiras panic"))
        check("pedidos impossíveis são recusados", vm.run("asneiras pedidos").endswith("ainda aqui estou\n"))

        before = used_memory(vm)
        check("um programa não fica com a RAM toda", "parou aos limites\n" in vm.run("asneiras memoria"))
        for _ in range(3):
            vm.run("asneiras pilha")
            vm.run("asneiras memoria")
        vm.send("ola\r")
        vm.until("Como te chamas? ")
        vm.send("\x03")
        check("Ctrl+C à espera do teclado", "ERRO interrompido" in vm.until("vibeOS> "))
        vm.send("asneiras ciclo\r")
        time.sleep(0.3)
        vm.send("\x03")
        check("Ctrl+C num programa preso", "ERRO interrompido" in vm.until("vibeOS> "))
        check("a memória dos programas volta toda", used_memory(vm) - before < 8, used_memory(vm) - before)
        check("um ficheiro que não é programa", "isto nao e um programa" in vm.run("write x y") + vm.run("./x"))


if __name__ == "__main__":
    for machine in MACHINES:
        programs(sys.argv[1], sys.argv[2], machine)
