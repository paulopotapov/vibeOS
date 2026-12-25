"""A rede do vibeOS, contra um servidor de páginas e um de nomes a correr aqui."""

import hashlib
import http.server
import pathlib
import socket
import ssl
import sys
import tempfile
import threading
import time
import urllib.request

from certificates import AUTHORITY, P256, RSA, SITE, Certificates
from vm import VM, check

BIG = b"".join(hashlib.sha256(str(number).encode()).digest() for number in range(100_000))  # 3,2 MB
ROOT = b""
SECURE_PORT = 0
NETWORK = "user,id=net,hostfwd=tcp:127.0.0.1:{port}-:8000"


class Pages(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        if self.path == "/para-o-seguro":
            self.send_response(302)
            self.send_header("Location", f"https://casa.teste:{SECURE_PORT}/ola")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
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
        body = {"/grande": BIG, "/ola": "Olá da rede!\n".encode(), "/ola?x=1": b"cheguei\n", "/raiz.pem": ROOT}.get(self.path)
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


def visit(door: int, patient: bool) -> str:
    """Pede uma página ao vibeOS. A porta só abre um instante depois de ele o dizer,
    por isso a primeira vez pode ter de esperar."""
    for _ in range(50):
        try:
            return urllib.request.urlopen(f"http://127.0.0.1:{door}/", timeout=10).read().decode()
        except ConnectionResetError:
            if not patient:
                raise
            time.sleep(0.05)
    raise SystemExit("FALHOU: a porta nunca abriu")


def secure_pages(folder: str) -> int:
    """As mesmas páginas em https, com um certificado que só vale para casa.teste."""
    global ROOT
    make = Certificates(folder)
    make.make("raiz", RSA, AUTHORITY)
    make.make("meio", P256, AUTHORITY, "raiz")
    make.make("casa", P256, SITE + "DNS:casa.teste", "meio")
    ROOT = pathlib.Path(make.path("raiz.pem")).read_bytes()
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(*make.chain("casa", "meio"))
    pages = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    pages.socket = context.wrap_socket(pages.socket, server_side=True)
    # O aperto de mão falha de propósito em alguns testes.
    pages.handle_error = lambda *_: None
    threading.Thread(target=pages.serve_forever, daemon=True).start()
    return pages.server_port


def main(qemu: str, image: str) -> None:
    global SECURE_PORT
    with tempfile.TemporaryDirectory() as folder:
        SECURE_PORT = secure_pages(folder)
    pages = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=pages.serve_forever, daemon=True).start()
    dns = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    dns.bind(("127.0.0.1", 0))
    threading.Thread(target=names, args=(dns,), daemon=True).start()
    home = f"10.0.2.2:{pages.server_port}"

    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        door = free.getsockname()[1]
    extra = ("-netdev", NETWORK.format(port=door), "-device", "virtio-net-device,netdev=net", "-device", "virtio-rng-device", "-global", "virtio-mmio.force-legacy=false")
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

        safe = f"https://casa.teste:{SECURE_PORT}"
        check("https de um desconhecido", "ninguem de confianca" in vm.run(f"fetch {safe}/ola", timeout=20))
        vm.run("mkdir /certificados")
        vm.run(f"fetch {home}/raiz.pem /certificados/teste.pem")
        check("https", vm.run(f"fetch {safe}/ola") == "Olá da rede!\n")
        check("https para onde http manda", vm.run(f"fetch {home}/para-o-seguro") == "Olá da rede!\n")
        check("https de outro site", "outro site" in vm.run(f"fetch https://10.0.2.2:{SECURE_PORT}/ola"))
        check("https onde não há", "ligacao segura" in vm.run(f"fetch https://{home}/ola"))
        start = time.monotonic()
        check("uma página grande em https", f"{len(BIG)} bytes" in vm.run(f"fetch {safe}/grande grande.bin", timeout=60))
        print(f"    {len(BIG) / 1e6 / (time.monotonic() - start):.1f} MB/s")
        check("um endereço mal escrito", "bem escrito" in vm.run("fetch ftp://a/"))
        vm.save("rede.vibe", f'print(fetch("{home}/ola"), len(fetch("{home}/grande")))\nprint(fetch("{home}/nada", "nada feito"), fetch("{safe}/ola"))\nfetch("{home}/nada")')
        shown = vm.run("rede.vibe", timeout=60)
        # Não é texto UTF-8, por isso cada byte passa a uma letra.
        check("fetch num programa", shown.startswith(f"Olá da rede!\n {len(BIG)}\nnada feito Olá da rede!\n\nrede.vibe, linha 3: "), shown)

        vm.send("exemplos/servidor.vibe\r")
        vm.until("porta 8000")
        for number in range(1, 30):
            page = visit(door, patient=number == 1)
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
