//! `duck-mcp`: o servidor MCP do Duck Sheets.
//!
//! Fala o Model Context Protocol por stdio (uma mensagem JSON-RPC por
//! linha), para clientes como o Claude Desktop e o Claude Code. Abre as
//! planilhas sem janela, com o mesmo leitor, motor de cálculo e gravador do
//! Duck Sheets: dá para perguntar sobre os dados, calcular fórmulas,
//! escrever células e criar arquivos. Nada é gravado no disco antes de
//! `salvar`.
//!
//! Só a resposta vai para a saída padrão; avisos vão para a saída de erro.

mod a1;
mod doc;
mod tools;
mod view;

use std::io::{BufRead, Write};

use serde_json::{Value, json};

/// Versões do protocolo que este servidor entende (a mais nova primeiro).
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Servidor do Duck Sheets para planilhas (.xlsx, .xlsm, .xlsb, .csv) no computador \
do usuário. Use caminhos absolutos. Para entender um arquivo, chame abrir_planilha e depois resumo_aba; leia \
trechos com ler_intervalo e ache valores com buscar. Para responder perguntas com números, prefira calcular \
com uma fórmula (SOMASES, CONT.SES, MÉDIASES, PROCX, FILTRO...) a somar valores lidos: o resultado sai do \
motor de cálculo, exato. escrever_celulas, criar_aba e desfazer mudam só a cópia em memória; nada vai para o \
disco antes de salvar. Antes de salvar por cima de um arquivo do usuário, confirme com ele.";

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "--versao") {
        println!("duck-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    let mut docs = doc::Docs::default();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let out: Vec<Value> = batch.iter().filter_map(|m| handle(&mut docs, m)).collect();
                (!out.is_empty()).then_some(Value::Array(out))
            }
            Ok(msg) => handle(&mut docs, &msg),
            Err(e) => Some(error(Value::Null, -32700, &format!("JSON inválido: {e}"))),
        };
        if let Some(r) = reply {
            let text = serde_json::to_string(&r).unwrap_or_default();
            if writeln!(stdout, "{text}").and_then(|()| stdout.flush()).is_err() {
                break;
            }
        }
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Responde uma mensagem. Notificações (sem `id`) não têm resposta.
fn handle(docs: &mut doc::Docs, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(Value::as_str);
    let id = msg.get("id").cloned();
    let Some(id) = id else {
        // Notificação (`notifications/initialized`, `notifications/cancelled`...)
        // ou resposta a algo que o servidor não pediu.
        return None;
    };
    let Some(method) = method else {
        return Some(error(id, -32600, "Mensagem sem \"method\"."));
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOLS[0]);
            let version = PROTOCOLS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "duck-sheets", "title": "Duck Sheets", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools::list()}),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "Falta o nome da ferramenta."));
            };
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tools::call(docs, name, &args)));
            let (text, failed) = match outcome {
                Ok(Ok(t)) => (t, false),
                Ok(Err(e)) => (e, true),
                Err(p) => {
                    let why = p
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    eprintln!("duck-mcp: erro interno em {name}: {why}");
                    // O modelo dessa planilha pode ter ficado pela metade.
                    let lost = args
                        .get("arquivo")
                        .and_then(Value::as_str)
                        .and_then(|p| docs.remove(p))
                        .is_some_and(|d| d.dirty());
                    let mut t = format!("Erro interno do Duck Sheets em {name}: {why}.");
                    if lost {
                        t.push_str(" A planilha foi fechada e as mudanças não salvas se perderam.");
                    }
                    (t, true)
                }
            };
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        // Sem recursos nem prompts: listas vazias para clientes que perguntam.
        "resources/list" => json!({"resources": []}),
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "prompts/list" => json!({"prompts": []}),
        _ => return Some(error(id, -32601, &format!("Método desconhecido: {method}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}
