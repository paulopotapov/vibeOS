"""A rede do vibeOS, contra um servidor de páginas e um de nomes a correr aqui."""

import hashlib
import http.server
import socket
import sys
import threading
import time
import urllib.request

from vm import VM, check

BIG = b"".join(hashlib.sha256(str(number).encode()).digest() for number in range(100_000))  # 3,2 MB
NETWORK = "user,id=net,hostfwd=tcp:127.0.0.1:{port}-:8000"


class Pages(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        if self.path == "/aos-bocados":
            self.send_response(200)
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for part in (b"um ", b"dois ", "três\n".encode()):
                self.wfile.write(b"%x\r\n%s\r\n" % (len(part), part))
                self.wfile.flush()
                time.sleep(0.05)
            self.wfile.write(b"0\r\n\r\n")
            return
        if self.path == "/vai":
            self.send_response(302)
            self.send_header("Location", "pasta/../ola?x=1")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if self.path == "/calado":
            time.sleep(30)
        body = {"/grande": BIG, "/ola": "Olá da rede!\n".encode(), "/ola?x=1": b"cheguei\n"}.get(self.path)
        self.send_response(200 if body else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")


def names(server: socket.socket) -> None:
    """Só conhece um nome, que é este computador visto de dentro da VM."""
    while True:
        data, client = server.recvfrom(1000)
        known = data[12:].startswith(b"\x04casa\x05teste\0")
        head = data[:2] + (b"\x81\x80" if known else b"\x81\x83") + b"\0\x01" + (b"\0\x01" if known else b"\0\0") + b"\0\0\0\0"
        answer = b"\xc0\x0c\0\x01\0\x01\0\0\0\x3c\0\x04" + bytes([10, 0, 2, 2]) if known else b""
        server.sendto(head + data[12:] + answer, client)


def main(qemu: str, image: str) -> None:
    pages = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=pages.serve_forever, daemon=True).start()
    dns = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    dns.bind(("127.0.0.1", 0))
    threading.Thread(target=names, args=(dns,), daemon=True).start()
    home = f"10.0.2.2:{pages.server_port}"

    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        door = free.getsockname()[1]
    extra = ("-netdev", NETWORK.format(port=door), "-device", "virtio-net-device,netdev=net", "-global", "virtio-mmio.force-legacy=false")
    with VM(qemu, image, extra=extra) as vm:
        check("encontra a placa", "\nREDE OK\n" in vm.boot())
        check("ping", vm.run("ping 10.0.2.2").count("respondeu em") == 4)
        check("recebe um endereço", "endereco 10.0.2.15\nsaida    10.0.2.2\n" in vm.run("net"))
        check("uma página", vm.run(f"fetch http://{home}/ola") == "Olá da rede!\n")
        check("uma página aos bocados", vm.run(f"fetch {home}/aos-bocados") == "um dois três\n")
        check("segue para onde a mandam", vm.run(f"fetch {home}/vai") == "cheguei\n")
        check("uma que não existe", "respondeu 404" in vm.run(f"fetch {home}/nada"))
        start = time.monotonic()
        check("uma grande", f"{len(BIG)} bytes" in vm.run(f"fetch {home}/grande grande.bin", timeout=60))
        print(f"    {len(BIG) / 1e6 / (time.monotonic() - start):.1f} MB/s")

        vm.run(f"dns 10.0.2.2:{dns.getsockname()[1]}")
        check("um nome", vm.run(f"fetch casa.teste:{pages.server_port}/ola") == "Olá da rede!\n")
        check("um nome que não existe", "esse nome nao existe" in vm.run("ping outra.teste"))
        check("uma porta onde ninguém atende", "ninguem atende" in vm.run("fetch 10.0.2.2:1/"))
        check("https ainda não", "https" in vm.run("fetch https://casa.teste/"))
        check("um endereço mal escrito", "bem escrito" in vm.run("fetch ftp://a/"))
        vm.save("rede.vibe", f'print(fetch("{home}/ola"), len(fetch("{home}/grande")))\nprint(fetch("{home}/nada", "nada feito"))\nfetch("{home}/nada")')
        shown = vm.run("rede.vibe", timeout=60)
        # Não é texto UTF-8, por isso cada byte passa a uma letra.
        check("fetch num programa", shown.startswith(f"Olá da rede!\n {len(BIG)}\nnada feito\nrede.vibe, linha 3: "), shown)

        vm.send("exemplos/servidor.vibe\r")
        vm.until("porta 8000")
        for number in range(1, 30):
            page = urllib.request.urlopen(f"http://127.0.0.1:{door}/", timeout=10).read().decode()
            assert f"visita número {number}" in page, page
        check("serve páginas", "Olá" in page)
        vm.send("\x03")
        vm.until("vibeOS> ")

        vm.send(f"fetch {home}/calado\r")
        time.sleep(0.5)
        vm.send("\x03")
        check("Ctrl+C a meio", "interrompido" in vm.until("vibeOS> "))
        time.sleep(1.2)
        check("não fica nenhuma ligação aberta", "; 0 ligacoes" in vm.run("net"), vm.run("net"))

    with VM(qemu, image) as vm:
        check("sem placa arranca na mesma", "REDE OK" not in vm.boot())
        check("e diz que não há rede", "nao tem placa" in vm.run("net") and "ainda nao ha rede" in vm.run("ping 1.2.3.4"))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
