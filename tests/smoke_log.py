"""Provoca erros de propósito e confirma que aparecem no log do vibeOS."""

import re
import subprocess
import sys
import threading


def talk(qemu: str, image: str, lines: list[bytes], until: bytes) -> str:
    """Envia as linhas ao terminal e devolve tudo o que saiu até `until`."""
    process = subprocess.Popen(
        [
            qemu, "-machine", "virt,gic-version=2", "-cpu", "cortex-a53", "-m", "128M",
            "-smp", "4", "-display", "none", "-serial", "stdio",
            "-monitor", "none", "-kernel", image,
        ],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0,
    )
    assert process.stdin is not None and process.stdout is not None
    watchdog = threading.Timer(20, process.kill)
    watchdog.start()
    output = b""
    try:
        process.stdin.write(b"".join(line + b"\r" for line in lines))
        while until not in output:
            chunk = process.stdout.read(4096)
            if not chunk:
                raise SystemExit(f"Nunca apareceu {until!r}: {output.decode(errors='replace')}")
            output += chunk
    finally:
        watchdog.cancel()
        process.kill()
        process.wait()
    return output.decode(errors="replace").replace("\r\n", "\n")


def entries(text: str) -> list[tuple[str, str]]:
    """Lê as linhas do log como pares (o que correu, resultado)."""
    rows = re.findall(r"^ *\d+\.\d{3}  (.+?) {2,}(OK|NAO ACABOU|ERRO .+)$", text, re.MULTILINE)
    return [(what, result) for what, result in rows]


def equal(name: str, found: object, expected: object) -> None:
    if found != expected:
        raise SystemExit(f"Falha em {name}:\n  esperado {expected!r}\n  recebido {found!r}")
    print(f"OK: {name}")


def main(qemu: str, image: str, crash_image: str) -> None:
    invalid = "ERRO valor_invalido: usa sleep <ms> com 0 a 10000"
    end = b"> echo fim\r\nfim\r\n"

    output = talk(qemu, image, [
        b"log", b"echo ola", b"sleep 99999", b"sleep", b"sleep 20", b"calc", b"echo \xff", b"",
        b"log", b"log", b"echo fim",
    ], end)
    equal("log vazio no arranque", "> log\nlog vazio\n" in output, True)
    equal("erros no terminal", re.findall(r"^ERRO .+$", output, re.MULTILINE), [
        invalid, invalid, 'ERRO comando_desconhecido: "calc"',
        "ERRO texto_invalido: a linha nao e UTF-8",
    ])
    expected = [
        ("echo ola", "OK"), ("sleep 99999", invalid), ("sleep", invalid), ("sleep 20", "OK"),
        ("calc", "ERRO comando_desconhecido"),
        ("(linha ilegivel)", "ERRO texto_invalido: a linha nao e UTF-8"),
    ]
    equal("log com acertos e erros, sem se registar a si proprio", entries(output), expected * 2)

    output = talk(qemu, image, [b"echo %d" % n for n in range(70)] + [b"log", b"echo fim"], end)
    equal("so ficam os ultimos 64", entries(output), [(f"echo {n}", "OK") for n in range(6, 70)])

    # Três formas de parar o kernel. O registo tem de aparecer sem o pedir.
    for command, who, reason in [
        ("crash excecao", "kernel", r"ERRO excecao_cpu: ESR=0x00000000f2000007 ELR=0x00000000401\w{5}"),
        ("crash panic", "kernel", r"ERRO kernel_panic: src/main\.rs:\d+: de proposito"),
        ("crash tarefa", "tarefa A", r"ERRO kernel_panic: src/scheduler\.rs:\d+: tarefa de proposito"),
    ]:
        lines = [b"echo %d" % n for n in range(12)] + [b"calc", command.encode()]
        output = talk(qemu, crash_image, lines, b"Fim do log.\r\n")
        rows = entries(output[output.index("O KERNEL PAROU"):])
        equal(f"{command}: ultimos 10, com o comando a meio", rows[:-1], [
            *((f"echo {n}", "OK") for n in range(5, 12)),
            ("calc", "ERRO comando_desconhecido"), (command, "NAO ACABOU"),
        ])
        equal(f"{command}: motivo", (rows[-1][0], bool(re.fullmatch(reason, rows[-1][1]))), (who, True))

    # A imagem normal não traz os comandos que rebentam o kernel.
    output = talk(qemu, image, [b"crash panic", b"echo fim"], end)
    equal("imagem normal sem crash", 'ERRO comando_desconhecido: "crash panic"' in output, True)


if __name__ == "__main__":
    main(*sys.argv[1:4])
