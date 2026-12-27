# Exemplo Python no vibeOS: lê dados.txt, calcula estatísticas e grava resultado.txt.
# Corre-se com Ctrl+R no editor, ou no terminal:
#   cd /exemplos
#   relatorio.py

def ler_dados(caminho):
    itens = []
    with open(caminho, "r") as ficheiro:
        for linha in ficheiro.read().split("\n"):
            linha = linha.strip()
            if linha == "" or linha.startswith("#"):
                continue
            partes = linha.split(";")
            if len(partes) == 2:
                nome = partes[0].strip()
                valor = float(partes[1].strip())
                itens.append((nome, valor))
    return itens


def formatar_valor(valor):
    sinal = ""
    if valor < 0:
        sinal = "-"
        valor = -valor
    centimos = int(valor * 100 + 0.5)
    euros = centimos // 100
    resto = centimos % 100
    if resto < 10:
        return sinal + str(euros) + ".0" + str(resto)
    return sinal + str(euros) + "." + str(resto)


def gerar_relatorio(itens):
    if len(itens) == 0:
        return "Sem dados para analisar."

    total = 0.0
    menor = itens[0]
    maior = itens[0]
    for nome, valor in itens:
        total = total + valor
        if valor < menor[1]:
            menor = (nome, valor)
        if valor > maior[1]:
            maior = (nome, valor)

    media = total / len(itens)
    linhas = [
        "Resumo de despesas",
        "------------------",
        "Registos: " + str(len(itens)),
        "Total:    " + formatar_valor(total),
        "Média:    " + formatar_valor(media),
        "Mínimo:   " + formatar_valor(menor[1]) + " (" + menor[0] + ")",
        "Máximo:   " + formatar_valor(maior[1]) + " (" + maior[0] + ")",
    ]
    return "\n".join(linhas)


def main():
    itens = ler_dados("dados.txt")
    texto = gerar_relatorio(itens)
    with open("resultado.txt", "w") as saida:
        saida.write(texto + "\n")
    print(texto)


main()
