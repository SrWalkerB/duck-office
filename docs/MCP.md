# Duck Sheets no Claude (MCP)

O `duck-mcp` é um servidor [MCP](https://modelcontextprotocol.io) que dá a um assistente de IA (Claude Desktop, Claude Code ou outro cliente MCP) acesso às suas planilhas. Ele abre os arquivos sem janela, com o mesmo leitor, motor de cálculo e gravador do Duck Sheets. Com ele você pode:

- **perguntar** sobre os dados ("qual estado vendeu mais em março?");
- **calcular** com o motor do Duck Sheets, sem a IA somar de cabeça;
- **escrever** valores e fórmulas, criar abas e criar planilhas novas.

Os arquivos ficam no seu computador e nada é enviado a outro lugar além do que o assistente lê para responder. Nada é gravado no disco antes de o assistente chamar `salvar`.

## Instalar

Compile o servidor:

```
cargo build --release -p duck-mcp
```

O executável fica em `target/release/duck-mcp` (`duck-mcp.exe` no Windows).

### Claude Code

```
claude mcp add duck-sheets -- C:\caminho\para\duck-mcp.exe
```

### Claude Desktop

Em **Configurações → Desenvolvedor → Editar configuração**, acrescente ao `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "duck-sheets": {
      "command": "C:\\caminho\\para\\duck-mcp.exe"
    }
  }
}
```

Reinicie o Claude Desktop. As ferramentas aparecem como **duck-sheets**.

## Ferramentas

| Ferramenta | O que faz |
|---|---|
| `abrir_planilha` | Abas, área usada, fórmulas, tabelas e nomes definidos do arquivo |
| `resumo_aba` | Cabeçalho, tipo de cada coluna, soma, mínimo, máximo e média dos números, exemplos dos textos e linhas de amostra |
| `ler_intervalo` | Células como tabela (valores como a grade mostra; fórmulas opcionais), com corte e indicação de onde continuar |
| `buscar` | Procura um texto em todas as abas, sem diferenciar maiúsculas nem acentos |
| `calcular` | Calcula uma fórmula avulsa sem gravar nada (`=SOMASES(...)`, `=FILTRO(...)`); devolve a matriz inteira quando espalha |
| `escrever_celulas` | Escreve linhas de valores a partir de uma célula, como se digitadas: fórmulas em português ou inglês, `1.234,50`, `15%`, `28/11/2026`; recalcula os dependentes |
| `criar_aba` | Aba vazia no fim |
| `criar_planilha` | `.xlsx` novo com as abas pedidas |
| `salvar` | Grava no próprio arquivo ou em outro ("salvar como"), com a conferência de antes de substituir |
| `desfazer` | Desfaz a última escrita ou aba criada |
| `descartar_mudancas` | Joga fora o que não foi salvo |
| `planilhas_abertas` | O que está aberto e o que tem mudanças não salvas |

## Como funciona

- **Uma cópia em memória por arquivo.** A primeira ferramenta que cita um arquivo o lê inteiro; as seguintes usam a cópia. Se o arquivo mudar no disco e não houver nada por salvar, ele é relido.
- **Escrita segura.** Uma fórmula com erro não deixa escrever nenhuma célula do pedido. `salvar` grava num temporário, relê e compara célula a célula antes de trocar o original, e recusa gravar por cima se outro programa salvou o arquivo depois que ele foi aberto (a menos que `sobrescrever` seja `true`).
- **Respostas compactas.** Leituras param em 1.000 células por padrão (até 20.000), e o resumo descreve colunas sem trazer as linhas.

Medido numa planilha sintética de 1 milhão de linhas × 10 colunas (67 MB, Windows, Ryzen 9 5950X): abrir 1,4 s; resumo 24 ms; `calcular` com `SOMA(B:B)` 4 ms; escrever uma célula e recalcular cerca de 120 ms; buscar em tudo 1,3 s.

## Limites desta versão

- Só arquivos locais; não conversa com a janela do Duck Sheets aberta (as mudanças aparecem no app depois de salvar e reabrir).
- Escreve valores e fórmulas, sem formatação (negrito, cores, bordas), mesclagens, gráficos, inserção de linhas ou classificação.
- Não confere a validação de dados nem a proteção das abas ao escrever.
- `.xlsb` é lido mas salvo como `.xlsx`; um `.csv` é salvo só como `.csv`.
- Cada escrita refaz o grafo de cálculo do arquivo inteiro: em pastas com milhões de fórmulas, escrever leva segundos.
