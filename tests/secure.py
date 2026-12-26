"""O https do vibeOS, sem VM, contra servidores bons, maus e mal configurados."""

import hashlib
import os
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable

from certificates import AUTHORITY, P256, P384, RSA, SITE, Certificates
from vm import check

BIG = b"".join(hashlib.sha256(str(number).encode()).digest() for number in range(50_000))
SMALL = b"ola em segredo\n"


def digest(data: bytes) -> str:
    """Como o tls-client mostra o que recebeu."""
    return f"200 {len(data)} [" + ", ".join(f"{byte:x}" for byte in hashlib.sha256(data).digest()[:4]) + "]"


def serve(listener: socket.socket, context: ssl.SSLContext, rude: bool) -> None:
    while True:
        raw, _ = listener.accept()
        try:
            line = context.wrap_socket(raw, server_side=True)
            request = b""
            while b"\r\n\r\n" not in request:
                request += line.recv(4096)
            line.sendall(b"HTTP/1.1 200 OK\r\n\r\n" + (BIG if b"/grande" in request else SMALL))
            if not rude:
                line.unwrap()
            line.close()
        except (OSError, ssl.SSLError):
            raw.close()


def server(chain: tuple[str, str], change: Callable[[ssl.SSLContext], None] = lambda _: None, rude: bool = False) -> int:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(*chain)
    change(context)
    listener = socket.create_server(("127.0.0.1", 0))
    threading.Thread(target=serve, args=(listener, context, rude), daemon=True).start()
    return listener.getsockname()[1]


def meddler(port: int, spoil_at: int) -> int:
    """Um computador pelo caminho, que troca um bit do que o servidor manda."""
    listener = socket.create_server(("127.0.0.1", 0))

    def pump(source: socket.socket, target: socket.socket, spoil: int | None) -> None:
        seen = 0
        try:
            while data := bytearray(source.recv(4096)):
                if spoil is not None and seen <= spoil < seen + len(data):
                    data[spoil - seen] ^= 1
                seen += len(data)
                target.sendall(data)
            target.shutdown(socket.SHUT_WR)
        except OSError:
            pass

    def run() -> None:
        while True:
            client, _ = listener.accept()
            real = socket.create_connection(("127.0.0.1", port))
            threading.Thread(target=pump, args=(client, real, None), daemon=True).start()
            threading.Thread(target=pump, args=(real, client, spoil_at), daemon=True).start()

    threading.Thread(target=run, daemon=True).start()
    return listener.getsockname()[1]


def main(client: str) -> None:
    folder = tempfile.mkdtemp()
    try:
        run(client, Certificates(folder))
    finally:
        shutil.rmtree(folder)


def run(client: str, make: Certificates) -> None:
    make.make("raiz", RSA, AUTHORITY)
    make.openssl("x509", "-in", "raiz.pem", "-outform", "der", "-out", "raiz.der")
    make.make("meio", P384, AUTHORITY, "raiz", "sha384")
    make.make("meio2", RSA, AUTHORITY + "\nsubjectKeyIdentifier=hash", "meio", "sha512")
    make.make("curto", P256, AUTHORITY.replace("TRUE", "TRUE,pathlen:0"), "raiz")

    def ask(port: int, name: str = "casa.teste", path: str = "/", later: int = 0, crl: str | None = None) -> str:
        done = subprocess.run([client, f"127.0.0.1:{port}", name, make.path("raiz.der"), path, str(later)], capture_output=True, text=True, timeout=30,
                              env={**os.environ, "VIBE_TEST_CRL": make.path(crl)} if crl else None)
        assert done.returncode == 0, done.stderr
        return done.stdout.strip()

    good = digest(SMALL)
    make.make("rsa", RSA, SITE + "DNS:casa.teste,DNS:*.pasta.teste,IP:127.0.0.1", "raiz")
    rsa = server(make.chain("rsa"))
    check("RSA", ask(rsa) == good)
    make.make("p256", P256, SITE + "DNS:casa.teste", "meio", "sha384")
    p256 = server(make.chain("p256", "meio"))
    check("P-256, com um certificado pelo meio", ask(p256) == good)
    make.make("p384", P384, SITE + "DNS:casa.teste", "meio2", "sha512")
    check("P-384, com dois, por outra ordem e um a mais", ask(server(make.chain("p384", "curto", "meio", "meio2"))) == good)
    check("uma página grande", ask(rsa, path="/grande") == digest(BIG))

    wrong, untrusted, expired = (f"Certificate({reason})" for reason in ("WrongName", "Untrusted", "Expired"))
    names = {"CASA.teste": good, "a.pasta.teste": good, "127.0.0.1": good, "pasta.teste": wrong, "a.b.pasta.teste": wrong}
    names |= {"casa.teste.mau": wrong, "xcasa.teste": wrong, "127.0.0.2": wrong, "rsa": wrong}
    for name, wanted in names.items():
        check(f"o nome {name}", ask(rsa, name) == wanted)
    check("fora do prazo", ask(rsa, later=31 * 86_400) == expired)
    check("antes do tempo", ask(rsa, later=-2 * 86_400) == expired)

    check("falta o do meio", ask(server(make.chain("p256"))) == untrusted)
    make.make("sozinho", P256, SITE + "DNS:casa.teste")
    check("assinado por si próprio", ask(server(make.chain("sozinho"))) == untrusted)
    make.make("falso", P256, SITE + "DNS:casa.teste", "rsa")
    check("assinado por quem não é autoridade", ask(server(make.chain("falso", "rsa"))) == untrusted)
    make.make("longe", P256, AUTHORITY, "curto")
    make.make("fundo", P256, SITE + "DNS:casa.teste", "longe")
    check("autoridades a mais", ask(server(make.chain("fundo", "longe", "curto"))) == untrusted)
    make.make("cliente", P256, SITE.replace("serverAuth", "clientAuth") + "DNS:casa.teste", "raiz")
    check("um certificado que não é para sites", ask(server(make.chain("cliente"))) == untrusted)
    make.make("limites", P256, AUTHORITY + "\nnameConstraints=critical,permitted;DNS:outra.teste", "raiz")
    make.make("fora", P256, SITE + "DNS:casa.teste", "limites")
    check("uma autoridade com limites", ask(server(make.chain("fora", "limites"))) == untrusted)
    make.make("estranho", P256, SITE + "DNS:casa.teste\n1.2.3.4=critical,ASN1:UTF8String:x", "raiz")
    check("uma condição que não se conhece", ask(server(make.chain("estranho"))) == untrusted)
    # A mesma autoridade, no nome, mas com outra chave.
    make.openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "copia.key", "-subj", "/CN=raiz", "-days", "30", "-out", "copia.pem")
    make.make("imitado", P256, SITE + "DNS:casa.teste", "copia")
    check("uma autoridade a fingir que é outra", ask(server(make.chain("imitado", "copia"))) == untrusted)

    # Uma lista completa e direta da raiz. A mesma lista deve excluir
    # tanto uma folha como uma autoridade intermédia depois da revogação.
    (make.folder / "index").write_text("")
    (make.folder / "ca.cnf").write_text("""[ca]
default_ca = issuer
[issuer]
database = index
certificate = raiz.pem
private_key = raiz.key
default_md = sha256
default_crl_days = 1
""")

    def generate() -> None:
        make.openssl("ca", "-config", "ca.cnf", "-gencrl", "-out", "list.pem")
        make.openssl("crl", "-in", "list.pem", "-outform", "DER", "-out", "list.crl")

    generate()
    answer = ask(rsa, crl="list.crl")
    check("lista válida", answer == good, answer)
    check("lista caducada", ask(rsa, later=172800, crl="list.crl") == untrusted)
    broken = bytearray((make.folder / "list.crl").read_bytes())
    broken[-1] ^= 1
    (make.folder / "bad.crl").write_bytes(broken)
    check("lista sem assinatura válida", ask(rsa, crl="bad.crl") == untrusted)
    for cert, port in [("rsa", rsa), ("meio", p256)]:
        make.openssl("ca", "-config", "ca.cnf", "-revoke", cert + ".pem")
        generate()
        check("revogado " + cert, ask(port, crl="list.crl") == untrusted)

    def old(context: ssl.SSLContext) -> None:
        context.maximum_version = ssl.TLSVersion.TLSv1_2

    def curious(context: ssl.SSLContext) -> None:
        context.verify_mode = ssl.CERT_OPTIONAL
        context.load_verify_locations(make.path("raiz.pem"))

    check("só TLS 1.2", ask(server(make.chain("rsa"), old)) == "NoAgreement")
    check("pergunta quem somos", ask(server(make.chain("rsa"), curious)) == good)
    check("cortam sem se despedir", ask(server(make.chain("rsa"), rude=True)) == "Network(Cut)")

    # Tudo o que o servidor manda conta: trocar um bit em qualquer sítio tem de se notar.
    places = [3, 6, 12, 50, 80, 90, 120, 140, 200, 400, 900, 1200, 1300, 1400, 1500, 1600]
    answers = [ask(meddler(rsa, place), path="/grande") for place in places + [5_000, 100_000, 1_000_000]]
    check("mexer no que passa nota-se sempre", all(answer != digest(BIG) and "200" not in answer for answer in answers), answers)
    listener = socket.create_server(("127.0.0.1", 0))
    threading.Thread(target=lambda: listener.accept()[0].sendall(b"HTTP/1.1 400 Bad Request\r\n\r\n" * 9), daemon=True).start()
    check("um servidor que não fala https", ask(listener.getsockname()[1]) == "Broken")

    renew_keys(client, make)


def renew_keys(client: str, make: Certificates) -> None:
    """Só o comando do OpenSSL deixa pedir chaves novas a meio."""
    if not subprocess.run(["openssl", "version"], capture_output=True, text=True).stdout.startswith("OpenSSL"):
        print("-- chaves novas a meio: fica por testar, porque este openssl nao sabe pedir isso")
        return
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    chain, key = make.chain("rsa")
    command = ["openssl", "s_server", "-accept", f"127.0.0.1:{port}", "-cert", chain, "-key", key, "-tls1_3", "-naccept", "1"]
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0)
    seen = b""
    while b"ACCEPT" not in seen:
        seen += process.stdout.read(1000)
    asking = subprocess.Popen([client, f"127.0.0.1:{port}", "casa.teste", make.path("raiz.der"), "/", "0"], stdout=subprocess.PIPE, text=True)
    while b"\r\n\r\n" not in seen:
        seen += process.stdout.read(1000)
    for line in (b"HTTP/1.1 200 OK\nContent-Length: 15\n\n", b"k\n", b"ola ", b"K\n", b"em ", b"K\n", b"segredo\n"):
        process.stdin.write(line)
        time.sleep(0.1)
    answer = asking.communicate(timeout=15)[0].strip()
    process.stdin.close()
    process.wait(timeout=10)
    check("chaves novas a meio", answer == digest(SMALL), answer)


if __name__ == "__main__":
    main(sys.argv[1])
