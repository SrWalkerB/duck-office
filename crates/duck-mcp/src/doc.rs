//! Uma planilha aberta pelo servidor: o modelo inteiro em memória, as
//! mudanças ainda não salvas e o recálculo depois de cada escrita.
//!
//! Nada vai para o disco antes de [`Doc::save`], e a gravação passa pela
//! mesma conferência do Duck Sheets (o arquivo é gravado num temporário,
//! relido e comparado antes de substituir o original).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use duck_calc::recalc::{SpillOut, Spills};
use duck_calc::{Book, Dirty, Engine, Graph};
use duck_core::input::{Input, parse_input};
use duck_core::{CellChange, CellRange, CellValue, Command, FormulaKind, Sheet, Workbook};
use duck_xlsx::{TabOrigin, TabOut, TabPlan};

/// Um passo que dá para desfazer.
enum Step {
    /// Células de uma aba: o comando que as devolve como eram.
    Cells(usize, Command),
    /// Aba criada no fim.
    NewTab,
}

pub struct Doc {
    /// Arquivo de onde o modelo veio (as partes intactas saem dele ao salvar).
    pub path: PathBuf,
    pub wb: Workbook,
    /// De onde vem cada aba ao salvar (do arquivo ou nova).
    origins: Vec<TabOrigin>,
    pub csv: bool,
    /// Abas criadas desde o último salvamento.
    tabs_changed: bool,
    /// Mudanças desde a última vez que foi salvo (ou aberto).
    pub changes: usize,
    /// Data de modificação do arquivo quando foi lido.
    modified: Option<SystemTime>,
    /// Matrizes dinâmicas: a área que cada uma ocupa.
    spills: Spills,
    undo: Vec<Step>,
}

/// O que uma escrita fez.
pub struct Written {
    pub cells: usize,
    /// Fórmulas escritas: (linha, coluna), para mostrar o resultado.
    pub formulas: Vec<(u32, u32)>,
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn is_csv(path: &Path) -> bool {
    ext(path).is_some_and(|e| matches!(e.as_str(), "csv" | "tsv" | "txt"))
}

pub fn ext(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase())
}

impl Doc {
    pub fn open(path: &Path) -> Result<Doc, String> {
        let modified = mtime(path);
        let csv = is_csv(path);
        let (wb, origins) = if csv {
            let sheet = duck_xlsx::csv::read_csv(path).map_err(|e| e.to_string())?;
            let wb = Workbook { sheets: vec![sheet], ..Default::default() };
            (wb, vec![TabOrigin::Blank])
        } else {
            let parts: Vec<TabOrigin> = duck_xlsx::Book::open(path)
                .map_err(|e| e.to_string())?
                .sheets()
                .into_iter()
                .map(|s| TabOrigin::File(s.part))
                .collect();
            let (wb, _) = duck_xlsx::open(path, &duck_xlsx::Options::default()).map_err(|e| e.to_string())?;
            (wb, parts)
        };
        let mut doc = Doc {
            path: path.to_path_buf(),
            wb,
            origins,
            csv,
            tabs_changed: false,
            changes: 0,
            modified,
            spills: Spills::new(),
            undo: Vec::new(),
        };
        doc.init_spills();
        Ok(doc)
    }

    /// O arquivo mudou no disco depois de lido (outro programa salvou)?
    pub fn changed_on_disk(&self) -> bool {
        self.modified.is_some() && mtime(&self.path) != self.modified
    }

    pub fn dirty(&self) -> bool {
        self.changes > 0 || self.tabs_changed
    }

    /// Índice da aba pelo nome (sem diferenciar maiúsculas); sem nome, a
    /// primeira visível.
    pub fn sheet_index(&self, name: Option<&str>) -> Result<usize, String> {
        let sheets = &self.wb.sheets;
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            None => Ok(sheets.iter().position(|s| !s.hidden).unwrap_or(0)),
            Some(n) => {
                sheets.iter().position(|s| s.name.to_lowercase() == n.to_lowercase()).ok_or_else(|| {
                    let names: Vec<String> = sheets.iter().map(|s| format!("\"{}\"", s.name)).collect();
                    format!("Não existe a aba \"{n}\". Abas: {}.", names.join(", "))
                })
            }
        }
    }

    /// O motor de cálculo sobre o modelo atual (só leitura).
    pub fn with_book<R>(&self, f: impl FnOnce(&Book) -> R) -> R {
        let refs: Vec<&Sheet> = self.wb.sheets.iter().collect();
        let mut book = Book::new(refs, &self.wb.shared_strings, &self.wb.extras, self.wb.date1904);
        book.set_now(duck_calc::eval::now_serial());
        book.path = Some(self.path.to_string_lossy().into_owned());
        f(&book)
    }

    fn init_spills(&mut self) {
        self.spills.clear();
        for (i, s) in self.wb.sheets.iter().enumerate() {
            for (r, c, rg, dynamic) in s.array_formulas() {
                if dynamic {
                    self.spills.insert((i as u32, r, c), rg);
                }
            }
        }
    }

    /// Recalcula o que depende de `dirty` (e o que as matrizes espalharem).
    fn recalc(&mut self, mut dirty: Vec<(u32, u32, u32)>) {
        for _ in 0..16 {
            if dirty.is_empty() {
                return;
            }
            let spills = self.spills.clone();
            let out = self.with_book(|book| {
                let eng = Engine::new(book);
                let graph = Graph::build_with(book, &eng, &spills);
                graph.recalc_with(
                    book,
                    &eng,
                    &Dirty::Cells(std::mem::take(&mut dirty)),
                    &AtomicBool::new(false),
                    &spills,
                )
            });
            let mut per_sheet: Vec<Vec<(u32, u32, CellValue)>> = vec![Vec::new(); self.wb.sheets.len()];
            for (s, r, c, v) in out.overlay.drain() {
                if let Some(list) = per_sheet.get_mut(s as usize) {
                    list.push((r, c, v));
                }
            }
            for (i, vals) in per_sheet.into_iter().enumerate() {
                if !vals.is_empty() {
                    self.wb.sheets[i].set_calc_values(vals);
                }
            }
            dirty = self.apply_spills(out.spills);
        }
    }

    /// O que as matrizes espalharam: valores nas vizinhas, área nova da
    /// fórmula e limpeza do que sobrou da área antiga (como o Duck Sheets).
    /// Devolve as células que mudaram.
    fn apply_spills(&mut self, spills: Vec<SpillOut>) -> Vec<(u32, u32, u32)> {
        let mut dirty = Vec::new();
        for sp in spills {
            let key = (sp.sheet, sp.row, sp.col);
            let old = self.spills.get(&key).copied();
            let strings = &self.wb.shared_strings;
            let Some(sheet) = self.wb.sheets.get_mut(sp.sheet as usize) else { continue };
            let mut vals: Vec<(u32, u32, CellValue)> = Vec::new();
            if let Some(o) = old {
                for r in o.first_row..=o.last_row {
                    for c in o.first_col..=o.last_col {
                        let inside = sp.range.is_some_and(|n| n.contains(r, c));
                        if !inside
                            && (r, c) != (sp.row, sp.col)
                            && sheet.raw(r, c).formula == 0
                            && sheet.has_value(r, c)
                        {
                            vals.push((r, c, CellValue::Empty));
                        }
                    }
                }
            }
            for (r, c, v) in sp.values {
                if owned(sheet.cell(r, c, strings).value) != v {
                    vals.push((r, c, v));
                }
            }
            dirty.extend(vals.iter().map(|v| (sp.sheet, v.0, v.1)));
            sheet.set_spill_values(vals);
            if sp.fixed {
                continue;
            }
            let single =
                CellRange { first_row: sp.row, first_col: sp.col, last_row: sp.row, last_col: sp.col };
            let area = sp.range.unwrap_or(single);
            sheet.set_formula_kind(sp.row, sp.col, FormulaKind::Array { range: area, dynamic: true });
            match sp.range {
                Some(rg) if rg != single => {
                    self.spills.insert(key, rg);
                }
                _ => {
                    self.spills.remove(&key);
                }
            }
        }
        dirty
    }

    /// Escreve `rows` a partir de (`row`, `col`). Cada valor é como se fosse
    /// digitado no Duck Sheets: `=` começa uma fórmula (em português ou
    /// inglês), números e datas no formato brasileiro viram números, e
    /// `None` apaga a célula. Tudo ou nada: uma fórmula com erro não deixa
    /// escrever nenhuma célula.
    pub fn write(
        &mut self,
        si: usize,
        row: u32,
        col: u32,
        rows: &[Vec<Option<Typed>>],
    ) -> Result<Written, String> {
        let date1904 = self.wb.date1904;
        let today = duck_core::input::today();
        // Primeiro tudo é conferido; só depois alguma célula muda.
        let mut planned: Vec<(u32, u32, Input)> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        self.with_book(|book| {
            for (dr, line) in rows.iter().enumerate() {
                for (dc, v) in line.iter().enumerate() {
                    let (r, c) = (row + dr as u32, col + dc as u32);
                    if r > crate::a1::MAX_ROW || c > crate::a1::MAX_COL {
                        errors.push(format!("{} passa do limite da planilha", crate::a1::cell_name(r, c)));
                        continue;
                    }
                    let input = match v {
                        None => Input::Value(CellValue::Empty, None),
                        Some(Typed::Number(x)) => Input::Value(CellValue::Number(*x), None),
                        Some(Typed::Bool(b)) => Input::Value(CellValue::Bool(*b), None),
                        Some(Typed::Text(t)) => parse_input(t, date1904, today),
                    };
                    let input = match input {
                        Input::Formula(f) => {
                            let en = duck_calc::locale::from_pt(&f);
                            match duck_calc::check::prepare(&en, si as u32, r, c, book) {
                                Ok(f) => Input::Formula(f),
                                Err(e) => {
                                    errors.push(format!("{}: {e}", crate::a1::cell_name(r, c)));
                                    continue;
                                }
                            }
                        }
                        other => other,
                    };
                    planned.push((r, c, input));
                }
            }
        });
        if !errors.is_empty() {
            errors.truncate(20);
            return Err(format!("Nada foi escrito. {}", errors.join("; ")));
        }
        let mut changes = Vec::with_capacity(planned.len());
        let mut formulas = Vec::new();
        for (r, c, input) in planned {
            let base = self.wb.sheets[si].raw(r, c).style;
            changes.push(match input {
                Input::Formula(f) => {
                    formulas.push((r, c));
                    CellChange {
                        row: r,
                        col: c,
                        value: CellValue::Empty,
                        formula: Some(f),
                        style: Some(base),
                    }
                }
                Input::Value(value, fmt) => {
                    let styles = &mut self.wb.styles;
                    let current = styles.xfs.get(base as usize).map_or(0, |x| x.num_fmt);
                    let mut style = base;
                    if let Some(f) = fmt
                        && should_apply(styles, current, f)
                    {
                        style = styles.derive_xf(base, |x| x.num_fmt = f);
                    } else if matches!(&value, CellValue::Text(t) if t.contains('\n'))
                        && !styles.xfs.get(base as usize).is_some_and(|x| x.alignment.wrap)
                    {
                        style = styles.derive_xf(base, |x| x.alignment.wrap = true);
                    }
                    CellChange { row: r, col: c, value, formula: None, style: Some(style) }
                }
            });
        }
        let n = changes.len();
        if n == 0 {
            return Ok(Written { cells: 0, formulas });
        }
        let cmd = Command::SetCells(changes);
        let cells: Vec<(u32, u32, u32)> = cmd.cells().into_iter().map(|(r, c)| (si as u32, r, c)).collect();
        let inverse = cmd.apply(&mut self.wb.sheets[si]);
        self.undo.push(Step::Cells(si, inverse));
        self.changes += 1;
        self.recalc(cells);
        Ok(Written { cells: n, formulas })
    }

    /// Cria uma aba vazia no fim.
    pub fn add_sheet(&mut self, name: &str) -> Result<usize, String> {
        let name = name.trim();
        check_sheet_name(name)?;
        if self.wb.sheets.iter().any(|s| s.name.to_lowercase() == name.to_lowercase()) {
            return Err(format!("Já existe uma aba chamada \"{name}\"."));
        }
        if self.csv {
            return Err("Um arquivo .csv tem uma aba só. Salve como .xlsx para ter mais abas.".into());
        }
        let mut sheet = Sheet::new(name);
        sheet.tab_id = self.wb.sheets.iter().map(|s| s.tab_id).max().unwrap_or(0) + 1;
        self.wb.sheets.push(sheet);
        self.origins.push(TabOrigin::Blank);
        self.tabs_changed = true;
        self.undo.push(Step::NewTab);
        Ok(self.wb.sheets.len() - 1)
    }

    /// Renomeia uma aba (só usado ao criar o arquivo: as fórmulas que citam
    /// a aba não são ajustadas).
    pub fn rename_new(&mut self, i: usize, name: &str) -> Result<(), String> {
        check_sheet_name(name)?;
        self.wb.sheets[i].name = name.to_string();
        self.tabs_changed = true;
        Ok(())
    }

    /// Desfaz o último passo. `None` se não há o que desfazer.
    pub fn undo(&mut self) -> Option<String> {
        match self.undo.pop()? {
            Step::Cells(si, cmd) => {
                let cells: Vec<(u32, u32, u32)> =
                    cmd.cells().into_iter().map(|(r, c)| (si as u32, r, c)).collect();
                let n = cells.len();
                cmd.apply(&mut self.wb.sheets[si]);
                self.changes = self.changes.saturating_sub(1);
                self.recalc(cells);
                Some(format!("Desfeita a escrita de {n} células na aba \"{}\".", self.wb.sheets[si].name))
            }
            Step::NewTab => {
                let s = self.wb.sheets.pop()?;
                self.origins.pop();
                self.tabs_changed = self.origins.iter().any(|o| matches!(o, TabOrigin::Blank)) && !self.csv;
                self.init_spills();
                Some(format!("Desfeita a criação da aba \"{}\".", s.name))
            }
        }
    }

    /// Grava em `dest` (o próprio arquivo, ou outro: "salvar como") e relê
    /// de lá. `overwrite`: grava mesmo se o arquivo mudou no disco depois de
    /// lido.
    pub fn save(&mut self, dest: &Path, overwrite: bool) -> Result<String, String> {
        if !overwrite && self.changed_on_disk() && same_file(dest, &self.path) {
            return Err(format!(
                "O arquivo {} mudou no disco depois de aberto aqui (outro programa salvou). Use \
                 descartar_mudancas para reler, ou salvar com sobrescrever=true para gravar por cima.",
                self.path.display()
            ));
        }
        let t = std::time::Instant::now();
        let dest_csv = is_csv(dest);
        if dest_csv || self.csv {
            if !dest_csv {
                return Err("Um .csv aberto aqui só pode ser salvo como .csv nesta versão.".into());
            }
            if self.wb.sheets.len() > 1 {
                return Err("O .csv guarda uma aba só; esta planilha tem mais.".into());
            }
            let fmt =
                std::fs::read(&self.path).map(|b| duck_xlsx::csv::detect_format(&b)).unwrap_or_default();
            duck_xlsx::csv::write_csv(dest, &self.wb.sheets[0], &self.wb.shared_strings, fmt)
                .map_err(|e| e.to_string())?;
        } else {
            let tabs = TabPlan {
                tabs: self
                    .wb
                    .sheets
                    .iter()
                    .zip(&self.origins)
                    .map(|(s, o)| TabOut {
                        origin: o.clone(),
                        name: s.name.clone(),
                        id: s.tab_id,
                        hidden: s.hidden,
                    })
                    .collect(),
                names: self.wb.extras.names.clone(),
            };
            let refs: Vec<Option<&Sheet>> = self.wb.sheets.iter().map(Some).collect();
            let opts = duck_xlsx::SaveOptions { tabs: Some(tabs), overwrite: true, ..Default::default() };
            duck_xlsx::save_file(&self.path, dest, &refs, &self.wb.shared_strings, &self.wb.styles, &opts)
                .map_err(|e| e.to_string())?;
        }
        let elapsed = t.elapsed();
        // Relido do disco: o modelo volta a ser exatamente o do arquivo.
        *self = Doc::open(dest).map_err(|e| format!("Salvo, mas não deu para reler: {e}"))?;
        Ok(format!("Salvo em {} ({} ms).", dest.display(), elapsed.as_millis()))
    }
}

/// Valores escritos pelo cliente, já com o tipo do JSON.
#[derive(Clone, Debug)]
pub enum Typed {
    Number(f64),
    Bool(bool),
    Text(String),
}

pub fn owned(v: duck_core::Value) -> CellValue {
    match v {
        duck_core::Value::Empty => CellValue::Empty,
        duck_core::Value::Number(x) => CellValue::Number(x),
        duck_core::Value::Text(s) => CellValue::Text(s.to_string()),
        duck_core::Value::Bool(b) => CellValue::Bool(b),
        duck_core::Value::Error(e) => CellValue::Error(e),
    }
}

/// Caminho absoluto e resolvido, sem o prefixo `\\?\` que o Windows põe
/// (o caminho fica como o usuário conhece). Se o arquivo não existe, o
/// caminho como veio.
pub fn canonical(p: &Path) -> PathBuf {
    let Ok(c) = p.canonicalize() else { return p.to_path_buf() };
    match c.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => c,
    }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    canonical(a) == canonical(b)
}

fn check_sheet_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().count() > 31 {
        return Err("O nome da aba precisa ter de 1 a 31 caracteres.".into());
    }
    if name.contains(['[', ']', ':', '*', '?', '/', '\\']) || name.starts_with('\'') || name.ends_with('\'') {
        return Err("O nome da aba não pode ter [ ] : * ? / \\ nem começar ou terminar com apóstrofo.".into());
    }
    Ok(())
}

/// O formato que veio com o valor digitado (data, porcentagem) entra na
/// célula? Como o Duck Sheets: só se a célula não tem um formato que já
/// serve.
fn should_apply(styles: &duck_core::Styles, current: u16, new: u16) -> bool {
    use duck_core::input::fmt;
    if current == 0 {
        return true;
    }
    let code = |id| duck_core::NumFmt::parse(styles.num_fmt_code(id));
    let cur = code(current);
    if cur.is_general() {
        return true;
    }
    let is_pct =
        |id: u16, f: &duck_core::NumFmt| id == fmt::PERCENT || id == fmt::PERCENT_DEC || f.is_percent();
    match new {
        fmt::DATE | fmt::TIME | fmt::TIME_SEC | fmt::DATE_TIME => !cur.is_date(),
        fmt::PERCENT | fmt::PERCENT_DEC => !is_pct(current, &cur),
        _ => false,
    }
}

/// As planilhas abertas, pelo caminho.
#[derive(Default)]
pub struct Docs {
    open: HashMap<PathBuf, Doc>,
}

impl Docs {
    /// Caminho absoluto e normalizado (a chave do mapa).
    pub fn key(path: &str) -> Result<PathBuf, String> {
        let p = path.trim().trim_matches('"');
        if p.is_empty() {
            return Err("Informe o caminho do arquivo.".into());
        }
        let p = std::path::absolute(p).map_err(|e| e.to_string())?;
        Ok(canonical(&p))
    }

    /// A planilha aberta em `path`, lendo do disco se ainda não estava (ou
    /// se o arquivo mudou e não há nada por salvar aqui).
    pub fn get(&mut self, path: &str) -> Result<&mut Doc, String> {
        let key = Self::key(path)?;
        let reload = self.open.get(&key).is_some_and(|d| !d.dirty() && d.changed_on_disk());
        if reload || !self.open.contains_key(&key) {
            if !key.exists() {
                return Err(format!("Arquivo não encontrado: {}", key.display()));
            }
            let doc = Doc::open(&key)?;
            self.open.insert(key.clone(), doc);
        }
        Ok(self.open.get_mut(&key).unwrap())
    }

    pub fn insert(&mut self, doc: Doc) {
        let key = canonical(&doc.path);
        self.open.insert(key, doc);
    }

    pub fn remove(&mut self, path: &str) -> Option<Doc> {
        self.open.remove(&Self::key(path).ok()?)
    }

    pub fn is_open(&self, path: &str) -> bool {
        Self::key(path).is_ok_and(|k| self.open.contains_key(&k))
    }

    pub fn list(&self) -> impl Iterator<Item = &Doc> {
        self.open.values()
    }
}
