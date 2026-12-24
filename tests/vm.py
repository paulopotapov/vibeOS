"""Uma VM com o vibeOS a correr, para os testes falarem com o terminal dela."""

import codecs
import os
import select
import subprocess
import time

NORMAL = "virt,gic-version=2"
MACHINES = (NORMAL, NORMAL + ",virtualization=on")
PROMPT = "vibeOS> "


class VM:
    def __init__(self, qemu: str, image: str, machine: str = NORMAL, extra: tuple[str, ...] = (), memory: str = "128M") -> None:
        self.output = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.process = subprocess.Popen(
            [
                qemu, "-machine", machine, "-cpu", "cortex-a53", "-m", memory,
                "-smp", "4", "-display", "none", "-serial", "stdio",
                "-monitor", "none", *extra, "-kernel", image,
            ],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0,
        )

    def __enter__(self) -> "VM":
        return self

    def __exit__(self, *_: object) -> None:
        self.process.kill()
        self.process.wait()

    def send(self, text: str) -> None:
        assert self.process.stdin is not None
        self.process.stdin.write(text.encode())

    def until(self, text: str, timeout: float = 20) -> str:
        """Devolve o que sair até `text`, inclusive, e consome-o."""
        assert self.process.stdout is not None
        deadline = time.monotonic() + timeout
        while text not in self.output:
            ready, _, _ = select.select([self.process.stdout], [], [], max(0, deadline - time.monotonic()))
            chunk = os.read(self.process.stdout.fileno(), 65536) if ready else b""
            if not chunk:
                raise SystemExit(f"Nunca apareceu {text!r}. Saiu:\n{self.output}")
            self.output += self.decoder.decode(chunk).replace("\r", "")
        end = self.output.index(text) + len(text)
        found, self.output = self.output[:end], self.output[end:]
        return found

    def boot(self) -> str:
        return self.until(PROMPT)

    def run(self, command: str, timeout: float = 20, echo: bool = True) -> str:
        """Corre um comando e devolve só o que ele mostrou. Sem `echo`, a linha
        tem teclas especiais e não se compara com o que aparece."""
        self.send(command + "\r")
        self.until(command + "\n" if echo else "\n", timeout)
        return self.until(PROMPT, timeout).removesuffix(PROMPT)


def check(what: str, good: object, detail: object = "") -> None:
    if not good:
        raise SystemExit(f"FALHOU: {what}\n{detail}")
    print(f"OK: {what}")
