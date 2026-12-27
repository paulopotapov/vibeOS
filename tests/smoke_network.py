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
LETTERS = "".join(chr(97 + number * number % 26) for number in range(5000)).encode()
ROOT = b""
SECURE_PORT = 0
NETWORK = "user,id=net,hostfwd=tcp:127.0.0.1:{port}-:8000"


# Com que se cifrou cada pedido em https.
CIPHERS = set()


class Pages(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        if isinstance(self.connection, ssl.SSLSocket):
            CIPHERS.add(self.connection.cipher()[0])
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
        if self.path.startswith("/letras/"):
            body = LETTERS[: int(self.path[8:])]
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


def spoiler(port: int) -> int:
    """Passa tudo de um lado para o outro, mas troca um bit a meio da resposta."""
    listener = socket.create_server(("127.0.0.1", 0))

    def pour(source: socket.socket, target: socket.socket, spoil_at: int) -> None:
        passed = 0
        while data := bytearray(source.recv(65536)):
            if passed <= spoil_at < passed + len(data):
                data[spoil_at - passed] ^= 4
            passed += len(data)
            target.sendall(data)

    def serve() -> None:
        while True:
            client, _ = listener.accept()
            site = socket.create_connection(("127.0.0.1", port))
            for source, target, spoil_at in [(client, site, 1 << 40), (site, client, 200_000)]:
                threading.Thread(target=ignore(pour), args=(source, target, spoil_at), daemon=True).start()

    def ignore(action):
        def run(*arguments: object) -> None:
            try:
                action(*arguments)
            except OSError:
                pass
        return run

    threading.Thread(target=serve, daemon=True).start()
    return listener.getsockname()[1]


def secure_pages(folder: str) -> tuple[int, int]:
    """As mesmas páginas em https, com um certificado que só vale para casa.teste. Na
    primeira porta é o servidor que escolhe a cifra, na outra é quem liga."""
    global ROOT
    make = Certificates(folder)
    make.make("raiz", RSA, AUTHORITY)
    make.make("meio", P256, AUTHORITY, "raiz")
    make.make("casa", P256, SITE + "DNS:casa.teste", "meio")
    ROOT = pathlib.Path(make.path("raiz.pem")).read_bytes()
    ports = []
    for choose in (True, False):
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        if not choose:
            context.options &= ~ssl.OP_CIPHER_SERVER_PREFERENCE
        context.load_cert_chain(*make.chain("casa", "meio"))
        pages = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
        pages.socket = context.wrap_socket(pages.socket, server_side=True)
        # O aperto de mão falha de propósito em alguns testes.
        pages.handle_error = lambda *_: None
        threading.Thread(target=pages.serve_forever, daemon=True).start()
        ports.append(pages.server_port)
    return ports[0], ports[1]


def main(qemu: str, image: str) -> None:
    global SECURE_PORT
    with tempfile.TemporaryDirectory() as folder:
        SECURE_PORT, aes_port = secure_pages(folder)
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
        renewed = vm.run("net renew", timeout=30)
        check("renova o endereço", "DHCP renovado." in renewed and "endereco 10.0.2.15\nsaida    10.0.2.2\n" in renewed, renewed)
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
        check("cifrada com ChaCha20", CIPHERS == {"TLS_CHACHA20_POLY1305_SHA256"}, CIPHERS)
        CIPHERS.clear()
        fast = f"https://casa.teste:{aes_port}"
        sizes = [1, 15, 16, 17, 47, 63, 64, 65, 200, 5000]
        shown = [vm.run(f"fetch {fast}/letras/{size}").rstrip("\n").encode() for size in sizes]
        check("cifrada com AES, de vários tamanhos", shown == [LETTERS[:size] for size in sizes], shown)
        start = time.monotonic()
        check("uma página grande com AES", f"{len(BIG)} bytes" in vm.run(f"fetch {fast}/grande grande.bin", timeout=60))
        print(f"    {len(BIG) / 1e6 / (time.monotonic() - start):.1f} MB/s")
        check("cifrada mesmo com AES", CIPHERS == {"TLS_AES_128_GCM_SHA256"}, CIPHERS)
        for port in (SECURE_PORT, aes_port):
            shown = vm.run(f"fetch https://casa.teste:{spoiler(port)}/grande estragado.bin", timeout=60)
            check("um bit trocado pelo caminho nota-se", "ERRO" in shown and "nao existe" in vm.run("cat estragado.bin"), shown)
        check("um endereço mal escrito", "bem escrito" in vm.run("fetch ftp://a/"))
        vm.save("rede.vibe", f'print(fetch("{home}/ola"), len(fetch("{home}/grande")))\nprint(fetch("{home}/nada", "nada feito"), fetch("{safe}/ola"))\nfetch("{home}/nada")')
        vm.send("rede.vibe\r")
        question = vm.until("ao? ")
        check("pergunta antes de um programa ir à rede", "/rede.vibe quer ligar-se a " in question, question)
        vm.send("t")
        vm.until("quer ligar-se a casa.teste")
        vm.until("ao? ")
        vm.send("t")
        vm.until("vibeOS> ", timeout=60)
        # Com "todas as vezes", à segunda já não pergunta.
        shown = vm.run("rede.vibe", timeout=60)
        # Não é texto UTF-8, por isso cada byte passa a uma letra.
        check("fetch num programa", shown.startswith(f"Olá da rede!\n {len(BIG)}\nnada feito Olá da rede!\n\nrede.vibe, linha 3: "), shown)

        vm.send("exemplos/servidor.vibe\r")
        vm.until("para a porta 8000.")
        vm.until("ao? ")
        vm.send("s")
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
