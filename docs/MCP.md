# Duck Sheets no Claude (MCP)

O `duck-mcp` é um servidor [MCP](https://modelcontextprotocol.io) que dá a um assistente de IA (Claude Desktop, Claude Code ou outro cliente MCP) acesso às suas planilhas. Ele abre os arquivos sem janela, com o mesmo leitor, motor de cálculo e gravador do Duck Sheets. Com ele você pode:

- **perguntar** sobre os dados ("qual estado vendeu mais em março?");
- **calcular** com o motor do Duck Sheets, sem a IA somar de cabeça;
- **escrever** valores e fórmulas, criar abas e criar planilhas novas.

Os arquivos ficam no seu computador e nada é enviado a outro lugar além do que o assistente lê para responder. Nada é gravado no disco antes de o assistente chamar `salvar`.

## Instalar

O `duck-mcp` vai junto em todos os pacotes do Duck Sheets ([docs/INSTALAR.md](INSTALAR.md)) e se atualiza com ele. Não abre janela: quem o liga é o Claude. Depois de instalar o Duck Sheets, aponte o Claude para ele:

| Pacote | Onde fica o `duck-mcp` |
|---|---|
| Windows, instalador (só para você) | `%LOCALAPPDATA%\Programs\Duck Sheets\duck-mcp.exe` |
| Windows, instalador (todos os usuários) | `C:\Program Files\Duck Sheets\duck-mcp.exe` |
| Windows, portátil | `duck-mcp.exe`, ao lado do `duck-sheets.exe` |
| macOS | `/Applications/Duck Sheets.app/Contents/MacOS/duck-mcp` |
| Linux, `.deb` e `.rpm` | `/usr/bin/duck-mcp` |
| Linux, `.tar.gz` | `duck-mcp`, ao lado do `duck-sheets` |
| Linux, AppImage | o próprio AppImage, com a opção `--mcp` |

Para conferir, `duck-mcp --version` mostra a versão.

### Claude Code

Com `--scope user`, ele fica disponível em todos os projetos.

Windows (PowerShell):

```powershell
claude mcp add --scope user duck-sheets -- "$env:LOCALAPPDATA\Programs\Duck Sheets\duck-mcp.exe"
```

macOS:

```sh
claude mcp add --scope user duck-sheets -- "/Applications/Duck Sheets.app/Contents/MacOS/duck-mcp"
```

Linux, com o `.deb` ou o `.rpm`:

```sh
claude mcp add --scope user duck-sheets -- duck-mcp
```

Com o AppImage, troque `duck-mcp` pelo caminho do AppImage seguido de `--mcp`.

### Claude Desktop

Em **Configurações → Desenvolvedor → Editar configuração**, acrescente ao `claude_desktop_config.json` o caminho completo. O arquivo não entende `%LOCALAPPDATA%`, e no Windows as barras vão dobradas.

Windows (troque `SEU-USUARIO` pelo nome da sua pasta em `C:\Users`):

```json
{
  "mcpServers": {
    "duck-sheets": {
      "command": "C:\\Users\\SEU-USUARIO\\AppData\\Local\\Programs\\Duck Sheets\\duck-mcp.exe"
    }
  }
}
```

macOS:

```json
{
  "mcpServers": {
    "duck-sheets": {
      "command": "/Applications/Duck Sheets.app/Contents/MacOS/duck-mcp"
    }
  }
}
```

Com o AppImage: `"command": "/caminho/para/duck-sheets-...-linux-x64.AppImage", "args": ["--mcp"]`.

Reinicie o Claude Desktop. As ferramentas aparecem como **duck-sheets**.

### Atualizações e avisos do sistema

- Quando o Duck Sheets se atualiza, o `duck-mcp` vem junto. O Claude segue com a versão que já estava aberta até ser reiniciado (no Claude Code, `/mcp` reconecta). No Windows, a cópia que estava em uso é renomeada para `duck-mcp-….antigo` e apagada na atualização seguinte.
- No macOS, abra o Duck Sheets uma vez antes e libere-o em **Ajustes do Sistema › Privacidade e Segurança** ([docs/INSTALAR.md](INSTALAR.md)). Se o Claude ainda disser que o `duck-mcp` foi bloqueado, rode `xattr -dr com.apple.quarantine "/Applications/Duck Sheets.app"` no Terminal.

### Compilar do código

```
cargo build --release -p duck-mcp
```

O executável fica em `target/release/duck-mcp` (`duck-mcp.exe` no Windows); use esse caminho nos comandos acima.

### Por que não uma extensão `.mcpb` do Claude Desktop

Uma extensão `.mcpb` instalaria com um clique, mas por enquanto não é publicada:

- **Ficaria velha.** A extensão leva a sua própria cópia do `duck-mcp`, que o Claude Desktop desempacota na pasta dele, fora da atualização assinada do Duck Sheets: o programa se atualizaria e o servidor do Claude não, até a pessoa baixar outra extensão.
- **Só serve ao Claude Desktop.** O Claude Code e os outros clientes MCP precisam do caminho de qualquer jeito; o executável instalado atende a todos.
- **Mais um pacote por versão, sem assinatura.** Seria um `.mcpb` com os binários dos três sistemas (ou um por sistema) a mais na release, e sem a assinatura paga da Microsoft e da Apple o Claude Desktop avisaria que não conhece o autor.

Vale rever quando a extensão puder entrar no diretório de extensões do Claude Desktop, que cuida das atualizações, ou quando os pacotes forem assinados.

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
