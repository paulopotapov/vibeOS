"""Certificados inventados para os testes, feitos com o comando `openssl`."""

import pathlib
import subprocess

RSA = ("rsa:2048",)
P256 = ("ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-pkeyopt", "ec_param_enc:named_curve")
P384 = ("ec", "-pkeyopt", "ec_paramgen_curve:secp384r1", "-pkeyopt", "ec_param_enc:named_curve")
AUTHORITY = "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign"
SITE = "basicConstraints=CA:FALSE\nkeyUsage=digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName="


class Certificates:
    def __init__(self, folder: str) -> None:
        self.folder = pathlib.Path(folder)

    def path(self, name: str) -> str:
        return str(self.folder / name)

    def openssl(self, *arguments: str) -> None:
        subprocess.run(["openssl", *arguments], check=True, capture_output=True, cwd=self.folder)

    def make(self, name: str, key: tuple[str, ...], extensions: str, by: str | None = None, digest: str = "sha256") -> None:
        """Sem `by`, assina-se a si próprio."""
        (self.folder / f"{name}.ext").write_text(extensions + "\n")
        self.openssl("req", "-new", "-newkey", *key, "-nodes", "-keyout", f"{name}.key", "-subj", f"/CN={name}", "-out", f"{name}.csr")
        signer = ("-CA", f"{by}.pem", "-CAkey", f"{by}.key", "-CAcreateserial") if by else ("-signkey", f"{name}.key")
        self.openssl(
            "x509", "-req", "-in", f"{name}.csr", *signer, f"-{digest}", "-days", "30", "-extfile", f"{name}.ext", "-out", f"{name}.pem"
        )

    def chain(self, name: str, *others: str) -> tuple[str, str]:
        """Um ficheiro com o certificado e os que o seguram, e o da chave."""
        path = self.folder / f"{name}-chain.pem"
        path.write_text("".join((self.folder / f"{each}.pem").read_text() for each in (name, *others)))
        return str(path), self.path(f"{name}.key")
