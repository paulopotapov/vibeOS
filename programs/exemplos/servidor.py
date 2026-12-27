# Um servidor HTTP em Python no vibeOS.
# Corre-se no terminal: python /exemplos/servidor.py
import http, json, math

def atender(metodo, caminho):
    if caminho == "/api":
        return (200, "application/json", json.dumps({"ok": True, "pi": math.pi}))
    if caminho == "/":
        html = "<!doctype html><title>vibeOS</title><body style='font-family: sans-serif; background: #14161f; color: white; padding: 2em'><h1>Olá do Python no vibeOS!</h1><p><a href='/api' style='color: #7ee787'>/api</a>"
        return (200, "text/html; charset=utf-8", html)
    return (404, "text/plain; charset=utf-8", "Nao encontrado\n")

print("Servidor Python na porta 8000. Ctrl+C para parar.")
http.serve(8000, atender)
