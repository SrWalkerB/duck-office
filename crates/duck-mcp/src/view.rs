//! Valores como o Duck Sheets mostra: com o formato de número da célula,
//! em português (`1.234,50`, `28/11/2026`, `VERDADEIRO`).

use duck_core::{CellValue, NumFmt, Sheet, Styles, Value};

use crate::doc::Doc;

pub fn bool_text(b: bool) -> &'static str {
    if b { "VERDADEIRO" } else { "FALSO" }
}

pub fn error_text(e: duck_core::CellError) -> String {
    duck_calc::locale::to_pt(e.as_str())
}

/// Código do formato de número de um estilo.
pub fn num_fmt(styles: &Styles, style: u16) -> &str {
    let id = styles.xfs.get(style as usize).map_or(0, |x| x.num_fmt);
    styles.num_fmt_code(id)
}

pub fn number(v: f64, code: &str, date1904: bool) -> String {
    let mut s = String::new();
    NumFmt::parse(code).format_number(v, date1904, &mut s);
    s
}

/// Número sem formato, em português (`1234,5`).
pub fn general(v: f64) -> String {
    let mut s = String::new();
    NumFmt::general().format_number(v, false, &mut s);
    s
}

/// O texto da célula como aparece na grade.
pub fn display(doc: &Doc, sheet: &Sheet, row: u32, col: u32) -> String {
    let cell = sheet.cell(row, col, &doc.wb.shared_strings);
    match cell.value {
        Value::Empty => String::new(),
        Value::Number(x) => number(x, num_fmt(&doc.wb.styles, cell.style), doc.wb.date1904),
        Value::Text(t) => t.to_string(),
        Value::Bool(b) => bool_text(b).into(),
        Value::Error(e) => error_text(e),
    }
}

/// Valor calculado solto (sem célula), sem formato.
pub fn value(v: &CellValue) -> String {
    match v {
        CellValue::Empty => String::new(),
        CellValue::Number(x) => general(*x),
        CellValue::Text(t) => t.clone(),
        CellValue::Bool(b) => bool_text(*b).into(),
        CellValue::Error(e) => error_text(*e),
    }
}

/// Fórmula da célula como o Excel em português mostra (`=SOMA(A1:A3)`).
pub fn formula(sheet: &Sheet, row: u32, col: u32) -> Option<String> {
    let f = duck_calc::cell_formula(sheet, row, col)?;
    Some(format!("={}", duck_calc::locale::to_pt(&f)))
}

/// Texto de célula numa linha de tabela separada por tabulação.
pub fn cell_field(s: &str) -> String {
    if s.contains(['\t', '\n', '\r']) {
        s.replace('\t', " ").replace("\r\n", "\\n").replace(['\n', '\r'], "\\n")
    } else {
        s.to_string()
    }
}

/// Minúsculas sem acentos, para buscar.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let base = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            c => {
                out.extend(c.to_lowercase());
                continue;
            }
        };
        out.push(base);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_ignores_case_and_accents() {
        assert_eq!(fold("Ação São PAULO"), "acao sao paulo");
    }

    #[test]
    fn numbers_in_portuguese() {
        assert_eq!(number(1234.5, "#,##0.00", false), "1.234,50");
        assert_eq!(general(0.5), "0,5");
        assert_eq!(number(46000.0, "dd/mm/yyyy", false), "09/12/2025");
    }
}
