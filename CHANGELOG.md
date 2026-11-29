# Novidades

## Próxima versão

### Novidades

- **Duck Sheets no Claude (MCP)**: o novo `duck-mcp` deixa um assistente de IA abrir suas planilhas, responder perguntas sobre os dados, calcular fórmulas com o motor do Duck Sheets, escrever valores e fórmulas, criar abas e planilhas novas. Nada é gravado sem pedir para salvar. Vai junto nos instaladores dos três sistemas e se atualiza com o programa; para ligá-lo ao Claude Desktop ou ao Claude Code, veja [docs/MCP.md](docs/MCP.md).

## 1.0.0-beta.2

### Correções

- **Filtro**: linhas digitadas logo embaixo de uma lista filtrada agora aparecem no painel do filtro e entram no filtro, como no Excel.
- **Edição na célula**: enquanto você digita, o texto já aparece com o alinhamento (centro ou direita), a cor de fundo, a cor do texto e a fonte da célula.

## 1.0.0-beta.1

A primeira versão do **Duck Sheets** para baixar: planilhas `.xlsx`, `.xlsm`, `.xlsb` e `.csv`, nativo no Windows, no Linux e no macOS.

### O que já faz

- **Abre arquivos gigantes sem travar**: a primeira tela aparece enquanto o resto carrega.
- **Calcula como o Excel**: 442 funções, matrizes dinâmicas, LAMBDA e fórmulas em português.
- **Edita e salva sem perder o resto do arquivo**: o que não mudou é copiado byte a byte, e o arquivo é conferido antes de substituir o original.
- **Painéis**: gráficos, imagens, formas, tabelas dinâmicas, segmentações, linhas do tempo, controles, macros VBA e Modelo de Dados.
- **O dia a dia**: filtro e classificação, validação, notas, proteção, colar especial, substituir, preencher, tema escuro.
- **Segurança**: cópias de recuperação se o programa fechar sem aviso, e um aviso se outro programa mudar o arquivo aberto.
- **Atualiza sozinho**: baixa a versão nova em segundo plano e instala ao fechar.

### O que ainda não faz

- Criar ou editar gráficos, imprimir e gerar PDF.
- Excluir objetos (gráficos, imagens e formas) e responder conversas.
- Gravar `.xlsb` (salva como `.xlsx` ou `.xlsm`) e abrir `.xls` ou arquivos com senha.
- Algumas funções: números complexos, PREVISÃO.ETS e REGEX.
