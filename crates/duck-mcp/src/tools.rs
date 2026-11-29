//! As ferramentas do servidor: descrição (o que o cliente mostra ao modelo)
//! e o que cada uma faz. As respostas são texto pensado para um modelo
//! ler: tabelas separadas por tabulação, endereços A1 e valores como a
//! grade mostra.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use duck_calc::Engine;
use duck_calc::eval::Full;
use duck_core::{CellRange, CellValue, Sheet, Value as CV};
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::a1;
use crate::doc::{Doc, Docs, Typed, ext};
use crate::view;

/// Células lidas de uma vez, no padrão e no máximo.
const READ_DEFAULT: usize = 1_000;
const READ_MAX: usize = 20_000;
/// Células escritas de uma vez, no máximo.
const WRITE_MAX: usize = 100_000;
/// Colunas descritas pelo resumo.
const SUMMARY_COLS: u32 = 60;
/// Valores de uma matriz mostrados pelo `calcular`.
const CALC_MAX: usize = 5_000;

pub type Res = Result<String, String>;

pub fn list() -> Value {
    let arquivo = json!({
        "type": "string",
        "description": "Caminho absoluto do arquivo (.xlsx, .xlsm, .xlsb ou .csv)."
    });
    let aba = json!({
        "type": "string",
        "description": "Nome da aba. Sem ele, a primeira aba visível."
    });
    json!([
        {
            "name": "abrir_planilha",
            "title": "Abrir planilha",
            "description": "Abre (ou relê) uma planilha e mostra as abas, o tamanho usado de cada uma, as \
                tabelas, os nomes definidos e se há mudanças não salvas. Comece por aqui.",
            "inputSchema": {"type": "object", "properties": {"arquivo": arquivo}, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "resumo_aba",
            "title": "Resumo da aba",
            "description": "Descreve uma aba sem trazer todas as células: a linha de cabeçalho, e para cada \
                coluna quantas células têm valor, o tipo (número, texto, data), soma, mínimo, máximo e \
                média dos números, exemplos dos textos e quantos são distintos, mais algumas linhas de \
                amostra. Use antes de responder perguntas sobre os dados.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo, "aba": aba,
                "amostra": {"type": "integer", "description": "Linhas de amostra (padrão 5, até 50)."}
            }, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "ler_intervalo",
            "title": "Ler intervalo",
            "description": "Lê células como tabela separada por tabulação (letras das colunas na primeira \
                linha, número da linha na primeira coluna), com os valores como a grade mostra. Sem \
                intervalo, lê a área usada da aba. Intervalos grandes são cortados; a resposta diz de \
                onde continuar.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo, "aba": aba,
                "intervalo": {"type": "string", "description": "Ex.: A1:F50, C:C, 2:10, B7."},
                "formulas": {"type": "boolean", "description": "Mostra também a fórmula das células que têm uma (padrão false)."},
                "limite": {"type": "integer", "description": "Máximo de células (padrão 1000, até 20000)."}
            }, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "buscar",
            "title": "Buscar",
            "description": "Procura um texto em todas as células (ou numa aba), sem diferenciar maiúsculas \
                nem acentos, no valor como a grade mostra. Devolve os endereços e os valores.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo, "aba": aba,
                "texto": {"type": "string"},
                "inteira": {"type": "boolean", "description": "Só células cujo conteúdo é exatamente o texto (padrão false)."},
                "limite": {"type": "integer", "description": "Máximo de resultados (padrão 50, até 1000)."}
            }, "required": ["arquivo", "texto"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "calcular",
            "title": "Calcular fórmula",
            "description": "Calcula uma fórmula com o motor do Duck Sheets sobre os dados atuais, sem gravar \
                nada na planilha. Use para responder perguntas com números exatos (totais, médias, \
                contagens, buscas) em vez de somar de cabeça: ex. =SOMASES(Vendas!C:C;Vendas!A:A;\"SP\"), \
                =CONT.SE(B:B;\">100\"), =FILTRO(A2:C100;C2:C100>50). Aceita nomes de função em português \
                (com ;) ou em inglês (com ,). Fórmulas que espalham devolvem a matriz inteira.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo,
                "aba": {"type": "string", "description": "Aba das referências sem nome de aba (padrão: primeira visível)."},
                "formula": {"type": "string"}
            }, "required": ["arquivo", "formula"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "escrever_celulas",
            "title": "Escrever células",
            "description": "Escreve valores a partir de uma célula, linha por linha. Cada texto é tratado \
                como se fosse digitado no Duck Sheets: começando com = é fórmula (português ou inglês), \
                \"1.234,50\", \"15%\" e \"28/11/2026\" viram número, porcentagem e data, e null apaga a \
                célula; números e booleanos do JSON entram direto. Para texto que parece número, comece \
                com apóstrofo ('007). As fórmulas dependentes são recalculadas. As mudanças ficam só na \
                memória até salvar; desfazer volta a última escrita.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo, "aba": aba,
                "celula": {"type": "string", "description": "Canto superior esquerdo, ex.: A1."},
                "valores": {
                    "type": "array",
                    "description": "Linhas; cada linha é uma lista de valores (texto, número, booleano ou null).",
                    "items": {"type": "array", "items": {"type": ["string", "number", "boolean", "null"]}}
                }
            }, "required": ["arquivo", "celula", "valores"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        },
        {
            "name": "criar_aba",
            "title": "Criar aba",
            "description": "Cria uma aba vazia no fim da planilha (só na memória até salvar).",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo, "nome": {"type": "string"}
            }, "required": ["arquivo", "nome"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        },
        {
            "name": "criar_planilha",
            "title": "Criar planilha",
            "description": "Cria um arquivo .xlsx novo, vazio, com as abas pedidas (padrão: Planilha1), e já \
                o grava no disco. Depois use escrever_celulas e salvar.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": {"type": "string", "description": "Caminho absoluto do .xlsx a criar."},
                "abas": {"type": "array", "items": {"type": "string"}},
                "sobrescrever": {"type": "boolean", "description": "Substitui um arquivo que já existe (padrão false)."}
            }, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        },
        {
            "name": "salvar",
            "title": "Salvar",
            "description": "Grava as mudanças no disco, no próprio arquivo ou em outro (destino = salvar como). \
                O arquivo é gravado num temporário, conferido célula a célula e só então substitui o \
                original. Recusa gravar por cima se o arquivo mudou no disco depois de aberto, a menos \
                que sobrescrever seja true.",
            "inputSchema": {"type": "object", "properties": {
                "arquivo": arquivo,
                "destino": {"type": "string", "description": "Caminho absoluto de outro arquivo (.xlsx, .xlsm ou .csv)."},
                "sobrescrever": {"type": "boolean", "description": "Grava mesmo se o destino existe ou mudou no disco (padrão false)."}
            }, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        },
        {
            "name": "desfazer",
            "title": "Desfazer",
            "description": "Desfaz a última escrita ou criação de aba ainda não salva.",
            "inputSchema": {"type": "object", "properties": {"arquivo": arquivo}, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        },
        {
            "name": "descartar_mudancas",
            "title": "Descartar mudanças",
            "description": "Joga fora tudo que não foi salvo; a próxima leitura relê o arquivo do disco.",
            "inputSchema": {"type": "object", "properties": {"arquivo": arquivo}, "required": ["arquivo"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        },
        {
            "name": "planilhas_abertas",
            "title": "Planilhas abertas",
            "description": "Lista as planilhas abertas neste servidor e as que têm mudanças não salvas.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }
    ])
}

pub fn call(docs: &mut Docs, name: &str, args: &Value) -> Res {
    match name {
        "abrir_planilha" => open(docs, args),
        "resumo_aba" => summary(docs, args),
        "ler_intervalo" => read(docs, args),
        "buscar" => search(docs, args),
        "calcular" => calculate(docs, args),
        "escrever_celulas" => write(docs, args),
        "criar_aba" => new_sheet(docs, args),
        "criar_planilha" => create(docs, args),
        "salvar" => save(docs, args),
        "desfazer" => undo(docs, args),
        "descartar_mudancas" => discard(docs, args),
        "planilhas_abertas" => Ok(opened(docs)),
        _ => Err(format!("Ferramenta desconhecida: {name}")),
    }
}

// ---------------------------------------------------------------------------
// Argumentos
// ---------------------------------------------------------------------------

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn need<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    text(args, key).ok_or_else(|| format!("Falta o argumento \"{key}\"."))
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn count(args: &Value, key: &str, default: usize, max: usize) -> usize {
    args.get(key).and_then(Value::as_u64).map_or(default, |n| (n as usize).clamp(1, max))
}

fn used(sheet: &Sheet) -> Option<CellRange> {
    (sheet.rows() > 0 && sheet.cols() > 0).then(|| CellRange {
        first_row: 0,
        first_col: 0,
        last_row: sheet.rows() - 1,
        last_col: sheet.cols() - 1,
    })
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn unsaved(doc: &Doc) -> &'static str {
    if doc.dirty() { " Há mudanças não salvas." } else { "" }
}

// ---------------------------------------------------------------------------
// Leitura
// ---------------------------------------------------------------------------

fn open(docs: &mut Docs, args: &Value) -> Res {
    let path = need(args, "arquivo")?;
    let doc = docs.get(path)?;
    Ok(describe(doc))
}

fn describe(doc: &Doc) -> String {
    let mut out = String::new();
    let bytes = std::fs::metadata(&doc.path).map_or(0, |m| m.len());
    let _ = writeln!(
        out,
        "Arquivo: {} ({:.1} MB){}",
        doc.path.display(),
        bytes as f64 / 1e6,
        if doc.dirty() {
            format!(", {} mudança(s) não salva(s)", doc.changes.max(1))
        } else {
            String::new()
        }
    );
    let _ = writeln!(out, "Abas ({}):", doc.wb.sheets.len());
    for (i, s) in doc.wb.sheets.iter().enumerate() {
        let _ = write!(out, "{}. \"{}\"", i + 1, s.name);
        if s.hidden {
            out.push_str(" (oculta)");
        }
        match used(s) {
            None => out.push_str(": vazia"),
            Some(r) => {
                let _ = write!(
                    out,
                    ": {} ({} linhas × {} colunas)",
                    a1::range_name(&r),
                    thousands(s.rows() as u64),
                    thousands(s.cols() as u64)
                );
                let f = s.formula_cells();
                if f > 0 {
                    let _ = write!(out, ", {} fórmulas", thousands(f));
                }
            }
        }
        if !s.layout.tables.is_empty() {
            let t: Vec<String> = s
                .layout
                .tables
                .iter()
                .map(|t| format!("{} ({})", t.name, a1::range_name(&t.range)))
                .collect();
            let _ = write!(out, "; tabelas: {}", t.join(", "));
        }
        out.push('\n');
    }
    let names: Vec<&duck_core::DefinedName> = doc.wb.extras.names.iter().filter(|n| !n.hidden).collect();
    if !names.is_empty() {
        let _ = writeln!(out, "Nomes definidos ({}):", names.len());
        for n in names.iter().take(40) {
            let scope =
                n.sheet.and_then(|i| doc.wb.sheets.get(i as usize)).map(|s| format!(" (aba {})", s.name));
            let _ = writeln!(
                out,
                "- {}{} = {}",
                n.name,
                scope.unwrap_or_default(),
                duck_calc::locale::to_pt(&n.formula)
            );
        }
        if names.len() > 40 {
            let _ = writeln!(out, "- … e mais {}", names.len() - 40);
        }
    }
    out
}

/// Estatística de uma coluna.
#[derive(Default)]
struct ColStats {
    filled: u64,
    numbers: u64,
    dates: u64,
    texts: u64,
    bools: u64,
    errors: u64,
    formulas: u64,
    sum: f64,
    min: f64,
    max: f64,
    date_min: f64,
    date_max: f64,
    distinct: HashSet<String>,
    /// Passou de [`DISTINCT_MAX`] textos distintos.
    many: bool,
    examples: Vec<String>,
}

const DISTINCT_MAX: usize = 1_000;

fn column_stats(doc: &Doc, sheet: &Sheet, col: u32, rows: std::ops::Range<u32>) -> ColStats {
    let mut st = ColStats {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        date_min: f64::INFINITY,
        date_max: f64::NEG_INFINITY,
        ..Default::default()
    };
    let mut is_date: HashMap<u16, bool> = HashMap::new();
    sheet.for_each_value(col, rows, &doc.wb.shared_strings, |_, cell| {
        st.filled += 1;
        if cell.formula {
            st.formulas += 1;
        }
        match cell.value {
            CV::Number(x) => {
                let date = *is_date.entry(cell.style).or_insert_with(|| {
                    duck_core::NumFmt::parse(view::num_fmt(&doc.wb.styles, cell.style)).is_date()
                });
                if date {
                    st.dates += 1;
                    st.date_min = st.date_min.min(x);
                    st.date_max = st.date_max.max(x);
                } else {
                    st.numbers += 1;
                    st.sum += x;
                    st.min = st.min.min(x);
                    st.max = st.max.max(x);
                }
            }
            CV::Text(t) => {
                st.texts += 1;
                if !st.many && !st.distinct.contains(t) {
                    if st.distinct.len() >= DISTINCT_MAX {
                        st.many = true;
                    } else {
                        st.distinct.insert(t.to_string());
                        if st.examples.len() < 5 {
                            st.examples.push(t.chars().take(60).collect());
                        }
                    }
                }
            }
            CV::Bool(_) => st.bools += 1,
            CV::Error(_) => st.errors += 1,
            CV::Empty => st.filled -= 1,
        }
        true
    });
    st
}

/// A primeira linha com valor parece um cabeçalho (só textos, e há mais
/// linhas embaixo)?
fn header_row(doc: &Doc, sheet: &Sheet) -> (u32, bool) {
    let cols = sheet.cols().min(SUMMARY_COLS);
    let first = (0..cols)
        .filter_map(|c| {
            let mut at = None;
            sheet.for_each_value(c, 0..sheet.rows().min(1_000), &doc.wb.shared_strings, |r, _| {
                at = Some(r);
                false
            });
            at
        })
        .min()
        .unwrap_or(0);
    let mut texts = 0;
    let mut others = 0;
    for c in 0..cols {
        match sheet.cell(first, c, &doc.wb.shared_strings).value {
            CV::Text(_) => texts += 1,
            CV::Empty => {}
            _ => others += 1,
        }
    }
    (first, texts > 0 && others == 0 && first + 1 < sheet.rows())
}

fn summary(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let si = doc.sheet_index(text(args, "aba"))?;
    let sheet = &doc.wb.sheets[si];
    let Some(area) = used(sheet) else {
        return Ok(format!("A aba \"{}\" está vazia.", sheet.name));
    };
    let samples = count(args, "amostra", 5, 50);
    let (first, has_header) = header_row(doc, sheet);
    let data_from = if has_header { first + 1 } else { first };
    let cols = sheet.cols().min(SUMMARY_COLS);
    let stats: Vec<ColStats> =
        (0..cols).into_par_iter().map(|c| column_stats(doc, sheet, c, data_from..sheet.rows())).collect();

    let mut out = String::new();
    let _ = writeln!(
        out,
        "Aba \"{}\": área usada {} ({} linhas × {} colunas).{}",
        sheet.name,
        a1::range_name(&area),
        thousands(sheet.rows() as u64),
        thousands(sheet.cols() as u64),
        unsaved(doc)
    );
    if has_header {
        let _ = writeln!(
            out,
            "Cabeçalho na linha {}; dados nas linhas {} a {}.",
            first + 1,
            data_from + 1,
            sheet.rows()
        );
    } else {
        let _ = writeln!(out, "Sem cabeçalho claro; dados a partir da linha {}.", first + 1);
    }
    for t in &sheet.layout.tables {
        let _ = writeln!(out, "Tabela {}: {}", t.name, a1::range_name(&t.range));
    }
    out.push_str("\nColunas:\n");
    for (c, st) in stats.iter().enumerate() {
        let c = c as u32;
        if st.filled == 0 && !has_header {
            continue;
        }
        let title = if has_header { view::display(doc, sheet, first, c) } else { String::new() };
        let _ = write!(out, "{}", a1::col_name(c));
        if !title.is_empty() {
            let _ = write!(out, " \"{}\"", view::cell_field(&title));
        }
        if st.filled == 0 {
            out.push_str(": vazia\n");
            continue;
        }
        let _ = write!(out, ": {} com valor", thousands(st.filled));
        let mut parts = Vec::new();
        if st.numbers > 0 {
            parts.push(format!(
                "{} números (soma {}; mín {}; máx {}; média {})",
                thousands(st.numbers),
                view::general(st.sum),
                view::general(st.min),
                view::general(st.max),
                view::general(st.sum / st.numbers as f64)
            ));
        }
        if st.dates > 0 {
            let d = |x: f64| view::number(x, "dd/mm/yyyy", doc.wb.date1904);
            parts.push(format!("{} datas (de {} a {})", thousands(st.dates), d(st.date_min), d(st.date_max)));
        }
        if st.texts > 0 {
            let distinct = if st.many {
                format!("mais de {}", thousands(DISTINCT_MAX as u64))
            } else {
                thousands(st.distinct.len() as u64)
            };
            let ex: Vec<String> =
                st.examples.iter().map(|e| format!("\"{}\"", view::cell_field(e))).collect();
            parts.push(format!(
                "{} textos ({distinct} distintos; ex.: {})",
                thousands(st.texts),
                ex.join(", ")
            ));
        }
        if st.bools > 0 {
            parts.push(format!("{} lógicos", thousands(st.bools)));
        }
        if st.errors > 0 {
            parts.push(format!("{} erros", thousands(st.errors)));
        }
        if st.formulas > 0 {
            parts.push(format!("{} com fórmula", thousands(st.formulas)));
        }
        let _ = writeln!(out, ": {}", parts.join("; "));
    }
    if sheet.cols() > cols {
        let _ = writeln!(out, "… e mais {} colunas (use ler_intervalo).", sheet.cols() - cols);
    }
    let last = (data_from + samples as u32).min(sheet.rows());
    if last > data_from || has_header {
        let rg = CellRange {
            first_row: first,
            first_col: 0,
            last_row: last.max(first + 1) - 1,
            last_col: cols - 1,
        };
        let _ = writeln!(out, "\nAmostra ({}):", a1::range_name(&rg));
        table(&mut out, doc, sheet, &rg, false);
    }
    Ok(out)
}

/// Uma tabela separada por tabulação: letras das colunas em cima, números
/// das linhas à esquerda.
fn table(out: &mut String, doc: &Doc, sheet: &Sheet, rg: &CellRange, formulas: bool) {
    for c in rg.first_col..=rg.last_col {
        out.push('\t');
        out.push_str(&a1::col_name(c));
    }
    out.push('\n');
    for r in rg.first_row..=rg.last_row {
        let _ = write!(out, "{}", r + 1);
        for c in rg.first_col..=rg.last_col {
            out.push('\t');
            let shown = view::display(doc, sheet, r, c);
            match formulas.then(|| view::formula(sheet, r, c)).flatten() {
                Some(f) => {
                    let _ = write!(out, "{} → {}", view::cell_field(&f), view::cell_field(&shown));
                }
                None => out.push_str(&view::cell_field(&shown)),
            }
        }
        out.push('\n');
    }
}

fn read(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let si = doc.sheet_index(text(args, "aba"))?;
    let sheet = &doc.wb.sheets[si];
    let asked = match text(args, "intervalo").map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            // `Aba!A1:B2` também vale.
            let s = s.rsplit_once('!').map_or(s, |(_, r)| r);
            a1::parse_range(s)
                .ok_or_else(|| format!("Intervalo inválido: \"{s}\" (use algo como A1:D20)."))?
        }
        None => match used(sheet) {
            Some(r) => r,
            None => return Ok(format!("A aba \"{}\" está vazia.", sheet.name)),
        },
    };
    let limit = count(args, "limite", READ_DEFAULT, READ_MAX);
    // Só o que tem dados: colunas e linhas inteiras param na área usada.
    let mut rg = asked;
    rg.last_row = rg.last_row.min(sheet.rows().saturating_sub(1));
    rg.last_col = rg.last_col.min(sheet.cols().saturating_sub(1));
    if sheet.rows() == 0 || rg.first_row > rg.last_row || rg.first_col > rg.last_col {
        return Ok(format!("Nada em {} na aba \"{}\".", a1::range_name(&asked), sheet.name));
    }
    let ncols = (rg.last_col - rg.first_col + 1) as usize;
    let mut cut = None;
    if ncols > limit {
        rg.last_col = rg.first_col + limit as u32 - 1;
        rg.last_row = rg.first_row;
        cut = Some("colunas demais para o limite; peça menos colunas");
    }
    let nrows = (limit / ncols.min(limit)).max(1) as u32;
    let full_last = rg.last_row;
    if rg.last_row - rg.first_row + 1 > nrows {
        rg.last_row = rg.first_row + nrows - 1;
    }
    let mut out = String::new();
    let _ = writeln!(out, "Aba \"{}\", {}:{}", sheet.name, a1::range_name(&rg), unsaved(doc));
    table(&mut out, doc, sheet, &rg, flag(args, "formulas"));
    if rg.last_row < full_last {
        let next = CellRange { first_row: rg.last_row + 1, last_row: full_last, ..rg };
        let _ = writeln!(
            out,
            "\n(cortado no limite de {limit} células; continue com intervalo {})",
            a1::range_name(&CellRange { last_row: (next.first_row + nrows - 1).min(full_last), ..next })
        );
    }
    if let Some(why) = cut {
        let _ = writeln!(out, "\n({why})");
    }
    Ok(out)
}

fn search(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let wanted = view::fold(need(args, "texto")?.trim());
    if wanted.is_empty() {
        return Err("Informe o texto a buscar.".into());
    }
    let whole = flag(args, "inteira");
    let limit = count(args, "limite", 50, 1_000);
    let sheets: Vec<usize> = match text(args, "aba") {
        Some(_) => vec![doc.sheet_index(text(args, "aba"))?],
        None => (0..doc.wb.sheets.len()).collect(),
    };
    let jobs: Vec<(usize, u32)> =
        sheets.iter().flat_map(|&s| (0..doc.wb.sheets[s].cols()).map(move |c| (s, c))).collect();
    let mut hits: Vec<(usize, u32, u32, String)> = jobs
        .par_iter()
        .flat_map_iter(|&(s, c)| {
            let sheet = &doc.wb.sheets[s];
            let mut found = Vec::new();
            sheet.for_each_value(c, 0..sheet.rows(), &doc.wb.shared_strings, |r, _| {
                let shown = view::display(doc, sheet, r, c);
                let f = view::fold(&shown);
                if if whole { f.trim() == wanted } else { f.contains(&wanted) } {
                    found.push((s, r, c, shown));
                }
                found.len() < 10 * limit
            });
            found
        })
        .collect();
    hits.sort_by_key(|h| (h.0, h.1, h.2));
    let total = hits.len();
    if total == 0 {
        return Ok("Nada encontrado.".into());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} célula(s) encontrada(s){}:",
        thousands(total as u64),
        if total > limit { format!(", mostrando {limit}") } else { String::new() }
    );
    for (s, r, c, shown) in hits.into_iter().take(limit) {
        let shown: String = shown.chars().take(200).collect();
        let _ =
            writeln!(out, "{}!{}\t{}", doc.wb.sheets[s].name, a1::cell_name(r, c), view::cell_field(&shown));
    }
    Ok(out)
}

fn calculate(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let si = doc.sheet_index(text(args, "aba"))? as u32;
    let typed = need(args, "formula")?.trim();
    let typed = typed.strip_prefix('=').unwrap_or(typed);
    if typed.is_empty() {
        return Err("Informe a fórmula.".into());
    }
    let en = duck_calc::locale::from_pt(typed);
    let result = doc.with_book(|book| {
        let f = duck_calc::check::prepare(&en, si, 0, 0, book)?;
        let eng = Engine::names_only(book);
        Ok::<_, String>((f.clone(), eng.eval_text(book, &f, si, 0, 0)))
    })?;
    let (f, full) = result;
    let shown = format!("={}", duck_calc::locale::to_pt(&f));
    let mut out = String::new();
    match full {
        None => return Err(format!("{shown}: o motor ainda não calcula alguma parte desta fórmula.")),
        Some(Full::One(v)) => {
            let _ = write!(out, "{shown}\n= {}", value_with_type(&v));
        }
        Some(Full::Many { rows, cols, v }) => {
            let _ = writeln!(out, "{shown}\n= matriz de {rows} linhas × {cols} colunas:");
            let max_rows = (CALC_MAX / cols.max(1) as usize).max(1) as u32;
            for r in 0..rows.min(max_rows) {
                let line: Vec<String> =
                    (0..cols).map(|c| view::cell_field(&view::value(&v[(r * cols + c) as usize]))).collect();
                let _ = writeln!(out, "{}", line.join("\t"));
            }
            if rows > max_rows {
                let _ = writeln!(out, "(mostrando {max_rows} de {rows} linhas)");
            }
        }
    }
    Ok(out)
}

fn value_with_type(v: &CellValue) -> String {
    match v {
        CellValue::Text(t) => format!("\"{t}\" (texto)"),
        CellValue::Empty => "(vazio)".into(),
        other => view::value(other),
    }
}

// ---------------------------------------------------------------------------
// Escrita
// ---------------------------------------------------------------------------

fn typed(v: &Value) -> Result<Option<Typed>, String> {
    Ok(match v {
        Value::Null => None,
        Value::Bool(b) => Some(Typed::Bool(*b)),
        Value::Number(n) => Some(Typed::Number(n.as_f64().ok_or("número inválido")?)),
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(Typed::Text(s.clone())),
        _ => return Err("cada valor deve ser texto, número, booleano ou null".into()),
    })
}

fn write(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let si = doc.sheet_index(text(args, "aba"))?;
    let at = need(args, "celula")?;
    let at = at.rsplit_once('!').map_or(at, |(_, c)| c);
    let (row, col) =
        a1::parse_cell(at).ok_or_else(|| format!("Célula inválida: \"{at}\" (use algo como A1)."))?;
    let rows: Vec<Vec<Option<Typed>>> = match args.get("valores") {
        Some(Value::Array(lines)) if lines.iter().all(Value::is_array) => lines
            .iter()
            .map(|l| l.as_array().unwrap().iter().map(typed).collect::<Result<Vec<_>, _>>())
            .collect::<Result<_, _>>()?,
        // Uma linha só, ou um valor só.
        Some(Value::Array(line)) => vec![line.iter().map(typed).collect::<Result<_, _>>()?],
        Some(v) => vec![vec![typed(v)?]],
        None => return Err("Falta o argumento \"valores\".".into()),
    };
    let n: usize = rows.iter().map(Vec::len).sum();
    if n == 0 {
        return Err("Nenhum valor para escrever.".into());
    }
    if n > WRITE_MAX {
        return Err(format!("Valores demais de uma vez ({n}); o máximo é {WRITE_MAX}."));
    }
    let done = doc.write(si, row, col, &rows)?;
    let sheet = &doc.wb.sheets[si];
    let width = rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
    let rg = CellRange {
        first_row: row,
        first_col: col,
        last_row: row + rows.len() as u32 - 1,
        last_col: col + width - 1,
    };
    let mut out = format!(
        "{} célula(s) escrita(s) em \"{}\"!{}. Ainda não salvo: use salvar para gravar no arquivo.",
        done.cells,
        sheet.name,
        a1::range_name(&rg)
    );
    if !done.formulas.is_empty() {
        out.push_str("\nResultado das fórmulas:");
        for &(r, c) in done.formulas.iter().take(30) {
            let f = view::formula(sheet, r, c).unwrap_or_default();
            let _ = write!(out, "\n{}\t{} → {}", a1::cell_name(r, c), f, view::display(doc, sheet, r, c));
        }
        if done.formulas.len() > 30 {
            let _ = write!(out, "\n… e mais {}", done.formulas.len() - 30);
        }
    }
    Ok(out)
}

fn new_sheet(docs: &mut Docs, args: &Value) -> Res {
    let doc = docs.get(need(args, "arquivo")?)?;
    let name = need(args, "nome")?;
    doc.add_sheet(name)?;
    Ok(format!("Aba \"{}\" criada (ainda não salvo).", name.trim()))
}

fn create(docs: &mut Docs, args: &Value) -> Res {
    let raw = need(args, "arquivo")?;
    let path = std::path::absolute(raw.trim()).map_err(|e| e.to_string())?;
    if ext(&path).as_deref() != Some("xlsx") {
        return Err("O arquivo novo precisa terminar em .xlsx.".into());
    }
    if path.exists() && !flag(args, "sobrescrever") {
        return Err(format!("{} já existe. Use sobrescrever=true para substituir.", path.display()));
    }
    if docs.list().any(|d| d.dirty() && d.path == path) {
        return Err("Esse arquivo está aberto aqui com mudanças não salvas.".into());
    }
    let names: Vec<String> = match args.get("abas").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => {
            a.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).collect()
        }
        _ => vec!["Planilha1".into()],
    };
    if let Some(dir) = path.parent()
        && !dir.exists()
    {
        return Err(format!("A pasta {} não existe.", dir.display()));
    }
    // Conferido antes de criar o arquivo.
    let mut seen = HashSet::new();
    for n in &names {
        if !seen.insert(n.to_lowercase()) {
            return Err(format!("A aba \"{n}\" aparece duas vezes."));
        }
    }
    let tmp = path.with_extension("duck-novo.xlsx");
    duck_xlsx::write::write_blank(&tmp).map_err(|e| e.to_string())?;
    let made = (|| {
        let mut doc = Doc::open(&tmp)?;
        doc.rename_new(0, &names[0])?;
        for n in &names[1..] {
            doc.add_sheet(n)?;
        }
        doc.save(&path, true)
    })();
    let _ = std::fs::remove_file(&tmp);
    made?;
    docs.remove(raw);
    let doc = Doc::open(&path)?;
    let text = format!("Planilha criada.\n{}", describe(&doc));
    docs.insert(doc);
    Ok(text)
}

fn save(docs: &mut Docs, args: &Value) -> Res {
    let path = need(args, "arquivo")?;
    let overwrite = flag(args, "sobrescrever");
    if !docs.is_open(path) {
        return Err("Essa planilha não está aberta aqui; não há o que salvar.".into());
    }
    let doc = docs.get(path)?;
    let dest = match text(args, "destino").map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => std::path::absolute(d).map_err(|e| e.to_string())?,
        None => {
            if !doc.dirty() {
                return Ok("Nada a salvar: não há mudanças.".into());
            }
            doc.path.clone()
        }
    };
    let same = crate::doc::same_file(&dest, &doc.path);
    match ext(&dest).as_deref() {
        Some("xlsx" | "xlsm" | "csv" | "tsv" | "txt") => {}
        Some("xlsb") => return Err("Arquivos .xlsb não são gravados; salve como .xlsx.".into()),
        _ => return Err("O destino precisa ser .xlsx, .xlsm ou .csv.".into()),
    }
    if !same && dest.exists() && !overwrite {
        return Err(format!("{} já existe. Use sobrescrever=true para substituir.", dest.display()));
    }
    let mut doc = docs.remove(path).expect("aberta");
    let result = doc.save(&dest, overwrite || !same);
    docs.insert(doc);
    result
}

fn undo(docs: &mut Docs, args: &Value) -> Res {
    let path = need(args, "arquivo")?;
    if !docs.is_open(path) {
        return Ok("Nada a desfazer.".into());
    }
    let doc = docs.get(path)?;
    Ok(doc.undo().unwrap_or_else(|| "Nada a desfazer.".into()))
}

fn discard(docs: &mut Docs, args: &Value) -> Res {
    let path = need(args, "arquivo")?;
    match docs.remove(path) {
        Some(d) if d.dirty() => Ok("Mudanças descartadas; o arquivo no disco ficou como estava.".into()),
        _ => Ok("Não havia mudanças para descartar.".into()),
    }
}

fn opened(docs: &Docs) -> String {
    let mut list: Vec<&Doc> = docs.list().collect();
    if list.is_empty() {
        return "Nenhuma planilha aberta.".into();
    }
    list.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = String::new();
    for d in list {
        let _ =
            writeln!(out, "{}{}", d.path.display(), if d.dirty() { " (mudanças não salvas)" } else { "" });
    }
    out
}
