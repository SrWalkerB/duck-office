//! Referências no estilo A1 (`B7`, `A1:D20`, `C:C`, `3:5`), base 0 por dentro.

use duck_core::CellRange;

/// Última linha e coluna do Excel (base 0).
pub const MAX_ROW: u32 = 1_048_575;
pub const MAX_COL: u32 = 16_383;

/// Nome da coluna (`0` → `A`, `27` → `AB`).
pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 {
        s.push(b'A' + ((c - 1) % 26) as u8);
        c = (c - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Endereço da célula (`(0, 0)` → `A1`).
pub fn cell_name(row: u32, col: u32) -> String {
    format!("{}{}", col_name(col), row + 1)
}

pub fn range_name(r: &CellRange) -> String {
    if r.first_row == r.last_row && r.first_col == r.last_col {
        cell_name(r.first_row, r.first_col)
    } else {
        format!("{}:{}", cell_name(r.first_row, r.first_col), cell_name(r.last_row, r.last_col))
    }
}

/// Coluna pelas letras (`AB` → `27`).
fn parse_col(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 {
        return None;
    }
    let mut c: u32 = 0;
    for b in s.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        c = c * 26 + (b.to_ascii_uppercase() - b'A') as u32 + 1;
    }
    (c >= 1 && c - 1 <= MAX_COL).then(|| c - 1)
}

fn parse_row(s: &str) -> Option<u32> {
    let r: u32 = s.parse().ok()?;
    (r >= 1 && r - 1 <= MAX_ROW).then(|| r - 1)
}

/// Uma ponta de intervalo: célula, coluna inteira ou linha inteira.
#[derive(Clone, Copy)]
enum End {
    Cell(u32, u32),
    Col(u32),
    Row(u32),
}

fn parse_end(s: &str) -> Option<End> {
    let s = s.trim().replace('$', "");
    let split = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let (letters, digits) = s.split_at(split);
    match (letters.is_empty(), digits.is_empty()) {
        (false, false) => Some(End::Cell(parse_row(digits)?, parse_col(letters)?)),
        (false, true) => Some(End::Col(parse_col(letters)?)),
        (true, false) => Some(End::Row(parse_row(digits)?)),
        (true, true) => None,
    }
}

/// Uma célula (`B7`).
pub fn parse_cell(s: &str) -> Option<(u32, u32)> {
    match parse_end(s)? {
        End::Cell(r, c) => Some((r, c)),
        _ => None,
    }
}

/// Um intervalo (`A1:D20`, `B7`, `C:C`, `3:5`).
pub fn parse_range(s: &str) -> Option<CellRange> {
    let (a, b) = match s.split_once(':') {
        Some((a, b)) => (parse_end(a)?, parse_end(b)?),
        None => {
            let e = parse_end(s)?;
            (e, e)
        }
    };
    let (r0, c0, r1, c1) = match (a, b) {
        (End::Cell(r0, c0), End::Cell(r1, c1)) => (r0, c0, r1, c1),
        (End::Col(c0), End::Col(c1)) => (0, c0, MAX_ROW, c1),
        (End::Row(r0), End::Row(r1)) => (r0, 0, r1, MAX_COL),
        _ => return None,
    };
    Some(CellRange {
        first_row: r0.min(r1),
        first_col: c0.min(c1),
        last_row: r0.max(r1),
        last_col: c0.max(c1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_parsing() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(MAX_COL), "XFD");
        assert_eq!(cell_name(6, 1), "B7");
        assert_eq!(parse_cell("b7"), Some((6, 1)));
        assert_eq!(parse_cell("$B$7"), Some((6, 1)));
        assert_eq!(parse_cell("B"), None);
        assert_eq!(parse_cell("XFE1"), None);
        let r = parse_range("D20:A1").unwrap();
        assert_eq!(range_name(&r), "A1:D20");
        let c = parse_range("C:C").unwrap();
        assert_eq!((c.first_col, c.last_col, c.first_row, c.last_row), (2, 2, 0, MAX_ROW));
        let rows = parse_range("3:5").unwrap();
        assert_eq!((rows.first_row, rows.last_row, rows.last_col), (2, 4, MAX_COL));
        assert!(parse_range("A1:C").is_none());
    }
}
