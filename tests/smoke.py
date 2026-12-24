"""Exercita a memória e o terminal série do kernel Rust na QEMU."""

import subprocess
import sys
import time
import re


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
        assert process.stdin is not None
        process.stdin.write(b"help\rmem\recho ola\ruptime\r")
        process.stdin.flush()
        time.sleep(1.2)
        process.stdin.write(b"uptime\r")
        process.stdin.flush()
        output, error = process.communicate(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        output, error = process.communicate()

    expected = [
        b"vibeOS Rust\r\nSVC OK\r\nMEMORIA OK\r\n",
        b"vibeOS> help\r\nComandos: help, mem, uptime, echo <texto>\r\n",
        b"vibeOS> mem\r\nmemoria: 144/65536 bytes usados\r\n",
        b"vibeOS> echo ola\r\nola\r\n",
    ]
    if not all(part in output for part in expected):
        raise SystemExit(
            f"Falha em {machine}: recebido {output!r}; "
            f"QEMU: {error.decode(errors='replace')}"
        )
    readings = [int(s) * 1_000 + int(ms) for s, ms in re.findall(rb"uptime: (\d+)\.(\d{3}) s", output)]
    if len(readings) != 2 or readings[1] - readings[0] < 1_000:
        raise SystemExit(f"O relogio nao avancou em {machine}: {readings!r}; {output!r}")
    print(f"OK: {machine}, quatro CPUs, memoria, terminal e relogio")


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], virtualization=False)
    check(sys.argv[1], sys.argv[2], virtualization=True)
