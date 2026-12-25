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
        fixed = "tentou escrever onde so se pode ler: " + address
        jump = "saltou para um sitio que nao e codigo: " + address
        for command, reason in {
            "nulo": memory, "kernel": memory, "ler kernel": memory, "codigo": fixed, "constante": fixed,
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


def assembly(qemu: str, image: str) -> None:
    """Programas em Assembly, montados lá dentro."""
    with VM(qemu, image) as vm:
        vm.boot()
        lines = "".join(f"Olá, sou Assembly {'*' * count}\n" for count in range(1, 6))
        check("um .s corre pelo nome", vm.run("exemplos/ola.s") == lines, vm.run("exemplos/ola.s"))
        check("asm -o faz um programa à parte", "Corre-se com ./ola2" in vm.run("asm -o ola2 exemplos/ola.s"))
        check("que corre sozinho", vm.run("./ola2") == lines)
        vm.save("args.s", "ldr x0, =d\nmov x1, #64\nmov x8, #ARGUMENTS\nsvc #0\nmov x1, x0\nldr x0, =d\nmov x8, #WRITE\nsvc #0\nmov x0, #3\nmov x8, #EXIT\nsvc #0\n.bss\nd: .space 100000")
        answer = vm.run("args.s um dois")
        check("recebe argumentos e acaba com um código", answer == "um doisERRO programa_falhou: acabou com o codigo 3\n", answer)

        def fails(name: str, source: str, *parts: str) -> None:
            vm.save("mal.s", source)
            answer = vm.run("mal.s")
            check(name, all(part in answer for part in parts), answer)

        fails("um erro diz a linha", "nop\nsoma x0, x1", "mal.s, linha 2: não conheço a instrução soma")
        fails("memória que não é dele", "mov x3, #77\nldr x0, [x3]\nret", "mal.s, linha 2: mexeu em memoria que nao e sua: 0x4d", "x3  77")
        fails("escrever no código", "adr x0, .\nstr x0, [x0]\nret", "mal.s, linha 2: tentou escrever onde so se pode ler")
        fails("saltar para o meio de nada", "mov x3, #77\nblr x3\nret", "mal.s, linha 2: saltou para um sitio que nao e codigo")
        fails("falta o ret", "mov x3, #77", "passou do fim do codigo: falta um ret")
        fails("brk #0 para", "nop\nbrk #0", "mal.s, linha 2: parou-se a si proprio (brk)")
        fails("brk #1 mostra e segue", "mov x3, #77\nbrk #1\nmov x4, #-5\nbrk #1\nret", "linha 2: x3 77\nlinha 4: x3 77  x4 -5\n")
        fails("a pilha enche", "main: stp x29, x30, [sp, #-16]!\nbl main\nret", "mal.s, linha 1: a pilha encheu")
        fails("instruções que são só do kernel", "msr tpidr_el0, x0\nhvc #0\nret", "linha 2: instrucao que nao existe ou que so o kernel pode usar")
        vm.save("exemplos/meu.s", '.include "ajuda.s"\nmain: escreve "Olá, macro\\n"\nacaba')
        check("macros de outro ficheiro", vm.run("exemplos/meu.s") == "Olá, macro\n", vm.run("exemplos/meu.s"))
        vm.save("exemplos/meu.s", '.include "ajuda.s"\nmain: escreve')
        answer = vm.run("exemplos/meu.s")
        check("um erro ao usar uma macro", "exemplos/meu.s, linha 2: falta dizer texto a escreve" in answer, answer)
        vm.save("exemplos/partes.s", "nop\nsoma x0")
        vm.save("exemplos/meu.s", '.include "partes.s"\nret')
        answer = vm.run("exemplos/meu.s")
        check("um erro noutro ficheiro diz qual", "exemplos/partes.s, linha 2: não conheço a instrução soma" in answer, answer)
        fails("rebentar dentro de uma macro", ".macro le onde\nldr x0, [\\onde]\n.endm\nmov x3, #77\nle x3\nret", "mal.s, linha 5: mexeu em memoria que nao e sua: 0x4d")
        check("o resto continua bem", vm.run("ola Ana") == "Olá, Ana!\n")
        # Um .s é um programa de alguém: fora da pasta dele, pergunta-se.
        vm.run("mkdir fotos")
        vm.run("write fotos/a.txt mar")
        vm.run("mkdir jogos")
        vm.save("jogos/ler.s", 'ldr x0, =nome\nmov x1, #12\nldr x2, =nome\nmov x3, #3\nmov x8, #FILE_READ\nsvc #0\ncmp x0, #DENIED\ncset x0, eq\nmov x8, #EXIT\nsvc #0\n.data\nnome: .ascii "/fotos/a.txt"')
        vm.send("jogos/ler.s\r")
        check("precisa de licença como os outros", "/jogos/ler.s quer ler /fotos/a.txt" in vm.until("ao? "))
        vm.send("n")
        check("e sem ela não lê", "acabou com o codigo 1" in vm.until("vibeOS> "))


def permissions(qemu: str, image: str) -> None:
    """O que um programa quiser fazer fora da pasta dele, pergunta-se."""
    with VM(qemu, image) as vm:
        vm.boot()
        vm.run("mkdir fotos")
        vm.run("mkdir jogos")
        vm.run("write fotos/a.txt mar")
        vm.run("write fotos/b.txt serra")
        vm.save("jogos/ver.vibe", 'save("/jogos/meu.txt", "x")\nprint(read("/fotos/a.txt"), read("/fotos/b.txt"))')

        def answer(command: str, *keys: str) -> str:
            shown = ""
            vm.send(command + "\r")
            vm.until(command + "\n")
            for key in keys:
                shown += vm.until("ao? ")
                vm.send(key)
            return shown + vm.until("vibeOS> ").removesuffix("vibeOS> ")

        denied = "não consegui ler /fotos/a.txt: não deste autorização"
        shown = answer("jogos/ver.vibe", "n")
        check("diz que programa é e o que quer", "/jogos/ver.vibe quer ler /fotos/a.txt." in shown, shown)
        check("e sem licença não lê", denied in shown and "mar" not in shown, shown)
        shown = answer("jogos/ver.vibe", "s")
        check("com licença lê a pasta toda, sem repetir a pergunta", "sim\nmar\n serra\n" in shown, shown)
        shown = answer("jogos/ver.vibe | count", "s")
        check("pergunta mesmo a seguir a um |", shown.endswith("sim\n3 linhas, 2 palavras, 12 letras\n") or "sim" in shown, shown)
        shown = answer("jogos/ver.vibe", "\x03")
        check("Ctrl+C a meio da pergunta", "ERRO interrompido" in shown, shown)
        shown = answer("jogos/ver.vibe", "t")
        check("todas as vezes", "serra" in shown and vm.run("jogos/ver.vibe") == "mar\n serra\n\n", shown)
        check("fica guardado", vm.run("permissions") == "/jogos/ver.vibe = ler /fotos\n", vm.run("permissions"))
        vm.run("permissions forget jogos/ver.vibe")
        check("e pode esquecer-se", denied in answer("jogos/ver.vibe", "n"))

        vm.save("jogos/mau.vibe", 'save("/jogos/ver.vibe", "print(1)")')
        shown = answer("jogos/mau.vibe", "n")
        check("mudar outro programa pergunta-se sempre", "mudar o programa /jogos/ver.vibe" in shown, shown)
        vm.save("jogos/pior.vibe", 'save("/permissoes.txt", "/jogos/pior.vibe = tudo")')
        vm.run("permissions allow jogos/pior.vibe")
        check("as licenças ninguém as muda", "não deste autorização" in vm.run("jogos/pior.vibe"))
        vm.save("jogos/ler.vibe", "print(read(args()[0]))")
        check("um ficheiro dado pelo nome não precisa de pergunta", vm.run("jogos/ler.vibe /fotos/a.txt") == "mar\n\n")
        vm.save("jogos/teimoso.vibe", 'for porta in 1..6 { print(fetch("http://10.0.2.2:{porta}/", "nada"), fetch("http://a{porta}.pt/", "nada")) }')
        shown = answer("jogos/teimoso.vibe", "n", "n", "n")
        check("ao fim de três negas já não pergunta", shown.count("quer ligar-se") == 3 and shown.count("nada nada") == 5, shown)


if __name__ == "__main__":
    for machine in MACHINES:
        programs(sys.argv[1], sys.argv[2], machine)
    assembly(sys.argv[1], sys.argv[2])
    permissions(sys.argv[1], sys.argv[2])
