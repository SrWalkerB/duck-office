//! O servidor de ponta a ponta, como um cliente MCP o usa: JSON-RPC por
//! stdio, criando, escrevendo, calculando, salvando e relendo um arquivo.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Server {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Server {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_duck-mcp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("servidor");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Server { child, input, output, next: 0 }
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let msg = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        writeln!(self.input, "{msg}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.next);
        reply
    }

    /// Chama uma ferramenta: (texto, deu erro).
    fn tool(&mut self, name: &str, args: Value) -> (String, bool) {
        let r = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        let res = &r["result"];
        (res["content"][0]["text"].as_str().unwrap().to_string(), res["isError"].as_bool().unwrap())
    }

    fn ok(&mut self, name: &str, args: Value) -> String {
        let (text, err) = self.tool(name, args);
        assert!(!err, "{name}: {text}");
        text
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn create_write_calculate_save_and_reopen() {
    let dir = std::env::temp_dir().join(format!("duck-mcp-teste-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("vendas.xlsx");
    let f = file.to_str().unwrap();

    let mut s = Server::start();
    let init = s.rpc("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    // Notificação: sem resposta (a próxima linha é a do tools/list).
    writeln!(s.input, r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#).unwrap();
    let tools = s.rpc("tools/list", json!({}));
    assert!(tools["result"]["tools"].as_array().unwrap().len() >= 10);
    let unknown = s.rpc("nada/disso", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);

    s.ok("criar_planilha", json!({"arquivo": f, "abas": ["Vendas", "Resumo"], "sobrescrever": true}));
    s.ok(
        "escrever_celulas",
        json!({"arquivo": f, "aba": "Vendas", "celula": "A1", "valores": [
            ["Estado", "Valor"], ["SP", "1.234,50"], ["RJ", 100], ["SP", 15.5]
        ]}),
    );
    let written = s.ok(
        "escrever_celulas",
        json!({"arquivo": f, "aba": "Resumo", "celula": "A1", "valores": [
            ["SP", "=SOMASES(Vendas!B:B;Vendas!A:A;\"SP\")"], ["Estados", "=ÚNICO(Vendas!A2:A4)"]
        ]}),
    );
    assert!(written.contains("→ 1250"), "{written}");

    // Fórmula quebrada: nada é escrito.
    let (text, err) = s.tool(
        "escrever_celulas",
        json!({"arquivo": f, "aba": "Resumo", "celula": "C1", "valores": [["x", "=SOMA("]]}),
    );
    assert!(err && text.starts_with("Nada foi escrito"), "{text}");

    let calc =
        s.ok("calcular", json!({"arquivo": f, "aba": "Vendas", "formula": "=SUM(B2:B4)/COUNT(B2:B4)"}));
    assert!(calc.ends_with("= 450"), "{calc}");

    // Mudar um dado recalcula o resumo; desfazer volta.
    s.ok("escrever_celulas", json!({"arquivo": f, "aba": "Vendas", "celula": "B4", "valores": [[0]]}));
    assert!(
        s.ok("ler_intervalo", json!({"arquivo": f, "aba": "Resumo", "intervalo": "B1"})).contains("1234,5")
    );
    s.ok("desfazer", json!({"arquivo": f}));

    s.ok("salvar", json!({"arquivo": f}));
    s.ok("descartar_mudancas", json!({"arquivo": f}));

    // Relido do disco: os dados, o resultado e a matriz que espalha.
    let read = s.ok("ler_intervalo", json!({"arquivo": f, "aba": "Resumo", "formulas": true}));
    assert!(read.contains("=SOMASES(Vendas!B:B;Vendas!A:A;\"SP\") → 1250"), "{read}");
    assert!(read.contains("3\t\tRJ"), "{read}");
    let found = s.ok("buscar", json!({"arquivo": f, "texto": "rj"}));
    assert!(found.contains("Vendas!A3"), "{found}");

    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
