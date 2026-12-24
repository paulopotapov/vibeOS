"""Exercita a memória e o terminal série do kernel Rust na QEMU."""

import subprocess
import sys


def check(qemu: str, image: str, virtualization: bool) -> None:
    machine = "virt,virtualization=on" if virtualization else "virt"
    command = [
        qemu, "-machine", machine, "-cpu", "cortex-a53", "-m", "128M",
        "-smp", "4", "-display", "none", "-serial", "stdio",
        "-monitor", "none", "-kernel", image,
    ]
    process = subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    try:
        output, error = process.communicate(input=b"help\rmem\recho ola\r", timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        output, error = process.communicate()

    expected = [
        b"vibeOS Rust\r\nSVC OK\r\nMEMORIA OK\r\n",
        b"vibeOS> help\r\nComandos: help, mem, echo <texto>\r\n",
        b"vibeOS> mem\r\nmemoria: 144/65536 bytes usados\r\n",
        b"vibeOS> echo ola\r\nola\r\n",
    ]
    if not all(part in output for part in expected):
        raise SystemExit(
            f"Falha em {machine}: recebido {output!r}; "
            f"QEMU: {error.decode(errors='replace')}"
        )
    print(f"OK: {machine}, quatro CPUs, memoria e terminal")


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], virtualization=False)
    check(sys.argv[1], sys.argv[2], virtualization=True)
