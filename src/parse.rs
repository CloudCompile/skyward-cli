//! Parsers for Skyward Family/Student Access pages.
//!
//! Skyward serves a fixed set of pages, each of which is plain HTML plus a
//! `sf_gridObjects` JSON blob describing the main data grid. The pages we use:
//!
//! - `sfgradebook001.w` — classes, term grades, every assignment
//! - `sfschedule001.w` — per-term schedule matrix (period x term)
//! - `sfattendance001.w` — attendance history
//! - `sfhome01.w` — student name / school, upcoming events
//!
//! Everything here is pure functions over HTML strings so it can be tested
//! against saved fixtures without a network.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use chrono::{Datelike, Local, NaiveDate};
use indexmap::IndexMap;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

// ── generic HTML helpers ─────────────────────────────────────────────────

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
}

fn ws_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

pub fn text(fragment: &str) -> String {
    let slashed = fragment.replace("\\/", "/");
    let stripped = tag_re().replace_all(&slashed, " ");
    let decoded = html_escape::decode_html_entities(&stripped);
    let plain = decoded.replace('\u{a0}', " ");
    ws_re().replace_all(&plain, " ").trim().to_string()
}

pub fn table_rows(markup: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr\s*>").unwrap());
    re.captures_iter(markup).map(|c| c[1].to_string()).collect()
}

pub fn cells(row: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").unwrap());
    re.captures_iter(row).map(|c| c[1].to_string()).collect()
}

pub fn find_table(markup: &str, table_id: &str) -> Option<String> {
    let re = Regex::new(&format!(
        r#"(?is)<table\b[^>]*\bid\s*=\s*(?:"{}"|'{}')[^>]*>(.*?)</table>"#,
        regex::escape(table_id),
        regex::escape(table_id)
    ))
    .ok()?;
    re.captures(markup).map(|c| c[1].to_string())
}

pub fn cell_text(cell: &Value) -> String {
    match cell {
        Value::Object(map) => text(map.get("h").and_then(Value::as_str).unwrap_or("")),
        Value::String(s) => text(s),
        other => text(&other.to_string()),
    }
}

pub fn tables(markup: &str) -> Vec<(String, String)> {
    static TABLE_RE: OnceLock<Regex> = OnceLock::new();
    static ID_RE: OnceLock<Regex> = OnceLock::new();
    let table_re =
        TABLE_RE.get_or_init(|| Regex::new(r"(?is)<table\b([^>]*)>(.*?)</table>").unwrap());
    let id_re = ID_RE.get_or_init(|| Regex::new(r#"\bid\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
    let mut out = Vec::new();
    for m in table_re.captures_iter(markup) {
        if let Some(i) = id_re.captures(&m[1]) {
            let id = i
                .get(1)
                .or_else(|| i.get(2))
                .map(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            out.push((id, m[2].to_string()));
        }
    }
    out
}

pub fn grid_object(markup: &str, name_prefix: &str) -> Option<Value> {
    let i = markup.find("sff.sv('sf_gridObjects'")?;
    let rest = &markup[i..];
    let re = Regex::new(&format!(
        r#"['"]{}[^'"]*['"]\s*:\s*\{{"#,
        regex::escape(name_prefix)
    ))
    .ok()?;
    let m = re.find(rest)?;
    let j = i + m.end() - 1;
    serde_json::Deserializer::from_str(&markup[j..])
        .into_iter::<Value>()
        .next()?
        .ok()
}

// ── student identity ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Student {
    pub name: String,
    pub school: String,
    pub student_id: String,
    pub entity_id: String,
}

pub fn parse_student(gradebook_html: &str) -> Student {
    let mut s = Student::default();
    for key in ["studentId", "entity"] {
        let re = Regex::new(&format!(r"sff\.sv\('{}', '([^']*)'", key)).unwrap();
        if let Some(m) = re.captures(gradebook_html) {
            if key == "studentId" {
                s.student_id = m[1].to_string();
            } else {
                s.entity_id = m[1].to_string();
            }
        }
    }
    static GRIDS_RE: OnceLock<Regex> = OnceLock::new();
    let grids_re =
        GRIDS_RE.get_or_init(|| Regex::new(r"sff\.sv\('stuGradeGrids', '(\d+)_(\d+)'").unwrap());
    if let Some(m) = grids_re.captures(gradebook_html) {
        if s.student_id.is_empty() {
            s.student_id = m[1].to_string();
        }
        if s.entity_id.is_empty() {
            s.entity_id = m[2].to_string();
        }
    }
    static OBJECTS_RE: OnceLock<Regex> = OnceLock::new();
    let objects_re = OBJECTS_RE.get_or_init(|| {
        Regex::new(r#"sf_gridObjects.*?"id":"stuGradesGrid_(\d+)_(\d+)""#).unwrap()
    });
    if let Some(m) = objects_re.captures(gradebook_html) {
        if s.student_id.is_empty() {
            s.student_id = m[1].to_string();
        }
        if s.entity_id.is_empty() {
            s.entity_id = m[2].to_string();
        }
    }
    static HEADER_RE: OnceLock<Regex> = OnceLock::new();
    let header_re = HEADER_RE.get_or_init(|| {
        Regex::new(r#"<div class="sfTag"><span[^>]*>([^<]+)</span>\s*\(([^)]+)\)"#).unwrap()
    });
    if let Some(m) = header_re.captures(gradebook_html) {
        s.name = text(&m[1]);
        s.school = text(&m[2]);
    }
    if s.name.is_empty() {
        static NAME_RE: OnceLock<Regex> = OnceLock::new();
        let name_re = NAME_RE
            .get_or_init(|| Regex::new(r"\b([A-Z][a-z]+(?: [A-Z]\.)? [A-Z][a-z]+)\s{2,}").unwrap());
        if let Some(m) = name_re.captures(gradebook_html) {
            s.name = m[1].to_string();
        }
    }
    s
}

// ── gradebook ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct ClassInfo {
    pub name: String,
    pub period: String,
    pub time: String,
    pub teacher: String,
    pub cor_num_id: String,
    pub section: String,
    pub grades: IndexMap<String, String>,
    pub assignments: Vec<Assignment>,
}

impl ClassInfo {
    /// Best "right now" grade: last non-empty term, preferring S1/S2.
    pub fn current(&self) -> String {
        for term in ["S2", "S1", "S2E", "S1E"] {
            if let Some(v) = self.grades.get(term) {
                if !v.is_empty() {
                    return v.clone();
                }
            }
        }
        self.grades
            .values()
            .rfind(|v| !v.is_empty())
            .cloned()
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Assignment {
    pub name: String,
    pub grade: String,
    pub terms: IndexMap<String, String>,
    pub due: String,
    pub term: String,
    pub cls: String,
    pub period: String,
}

pub fn parse_gradebook(markup: &str) -> Vec<ClassInfo> {
    static CLASS_TABLE_RE: OnceLock<Regex> = OnceLock::new();
    static CLASS_NAME_RE: OnceLock<Regex> = OnceLock::new();
    static PERIOD_RE: OnceLock<Regex> = OnceLock::new();
    static COR_RE: OnceLock<Regex> = OnceLock::new();
    static GROUP_PARENT_RE: OnceLock<Regex> = OnceLock::new();
    static ANCHOR_RE: OnceLock<Regex> = OnceLock::new();
    static DUE_RE: OnceLock<Regex> = OnceLock::new();
    static ANAME_RE: OnceLock<Regex> = OnceLock::new();

    let class_table_re = CLASS_TABLE_RE.get_or_init(|| {
        Regex::new(r#"(?is)<table\b[^>]*\bid=['"]classDesc_[^'"]*['"][^>]*>(.*?)</table>"#).unwrap()
    });
    let class_name_re = CLASS_NAME_RE
        .get_or_init(|| Regex::new(r"(?s)classDesc[^>]*>\s*<a\b[^>]*>(.*?)</a>").unwrap());
    let period_re = PERIOD_RE
        .get_or_init(|| Regex::new(r"Period\s*([0-9A-Za-z]+)?\s*(?:\(([^)]*)\))?").unwrap());
    let cor_re = COR_RE.get_or_init(|| Regex::new(r#"id=['"]exp_(\d+)_([^_]+)_"#).unwrap());
    let group_parent_re =
        GROUP_PARENT_RE.get_or_init(|| Regex::new(r#"group-[a-z]+="[^"]*?_(\d+)_"#).unwrap());
    let anchor_re = ANCHOR_RE.get_or_init(|| Regex::new(r"(?s)<a\b[^>]*>(.*?)</a>").unwrap());
    let due_re = DUE_RE.get_or_init(|| Regex::new(r"(Due:\s*[\d/]+)\s*\((\w+)\)").unwrap());
    let aname_re = ANAME_RE.get_or_init(|| Regex::new(r"\s*Due:.*$").unwrap());

    let mut classes: IndexMap<String, ClassInfo> = IndexMap::new();
    for cm in class_table_re.captures_iter(markup) {
        let body = &cm[1];
        let rows = table_rows(body);
        let mut name = String::new();
        let mut period = String::new();
        let mut time = String::new();
        let mut teacher = String::new();
        for (idx, row) in rows.iter().enumerate() {
            let row_cells = cells(row);
            let plain = text(&row_cells.join(" "));
            if idx == 0 {
                name = match class_name_re.captures(row) {
                    Some(m) => text(&m[1]),
                    None => plain,
                };
                continue;
            }
            if let Some(pm) = period_re.captures(&plain) {
                period = pm.get(1).map(|x| x.as_str()).unwrap_or("").to_string();
                time = pm.get(2).map(|x| x.as_str()).unwrap_or("").to_string();
            } else if !plain.is_empty() && teacher.is_empty() {
                teacher = plain;
            }
        }
        if name.is_empty() {
            continue;
        }
        let (cor_num_id, section) = match cor_re.captures(body) {
            Some(m) => (m[1].to_string(), m[2].to_string()),
            None => (String::new(), String::new()),
        };
        let key = if cor_num_id.is_empty() {
            name.clone()
        } else {
            cor_num_id.clone()
        };
        classes.insert(
            key,
            ClassInfo {
                name,
                period,
                time,
                teacher,
                cor_num_id,
                section,
                grades: IndexMap::new(),
                assignments: Vec::new(),
            },
        );
    }

    let grid = match grid_object(markup, "stuGradesGrid_") {
        Some(g) => g,
        None => return classes.into_values().collect(),
    };

    let header_rows = grid
        .get("th")
        .and_then(|v| v.get("r"))
        .and_then(Value::as_array);
    let header: Vec<String> = match header_rows.and_then(|r| r.first()) {
        Some(row) => row
            .get("c")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .map(|c| text(c.get("h").and_then(Value::as_str).unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let terms: Vec<String> = header.iter().skip(1).cloned().collect();

    let mut tb_rows: Vec<Value> = grid
        .get("tb")
        .and_then(|v| v.get("r"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // gridObjects rows reference other rows by cId; resolve and join on them.
    let mut rows_by_id: HashMap<String, Value> = HashMap::new();
    for row in &tb_rows {
        if let Some(h) = row.get("h").and_then(Value::as_str) {
            rows_by_id.insert(h.to_string(), row.clone());
        }
    }
    for row in tb_rows.iter_mut() {
        if let Some(obj) = row.as_object_mut() {
            if let Some(Value::Array(cs)) = obj.get("c") {
                let resolved: Vec<Value> = cs
                    .iter()
                    .map(|c| match c {
                        Value::String(s) => rows_by_id.get(s).cloned().unwrap_or_else(|| c.clone()),
                        other => other.clone(),
                    })
                    .collect();
                obj.insert("c".to_string(), Value::Array(resolved));
            }
        }
    }

    let by_cor: HashMap<String, String> = classes
        .iter()
        .filter(|(_, c)| !c.cor_num_id.is_empty())
        .map(|(k, c)| (c.cor_num_id.clone(), k.clone()))
        .collect();
    let mut order: Vec<String> = Vec::new();
    let mut current: Option<String> = None;

    for row in &tb_rows {
        if !row.is_object() {
            continue;
        }
        let row_html = row.get("h").and_then(Value::as_str).unwrap_or("");
        let row_cells: &[Value] = row
            .get("c")
            .and_then(Value::as_array)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let is_class_row = row_html.contains("group-parent=");
        let is_assignment = row_html.contains("group-child=");
        if is_class_row {
            let cor = group_parent_re
                .captures(row_html)
                .map(|m| m[1].to_string())
                .unwrap_or_default();
            current = by_cor.get(&cor).cloned();
            if let Some(key) = &current {
                if !order.contains(key) {
                    order.push(key.clone());
                }
                if let Some(cls) = classes.get_mut(key) {
                    for (lit, cell) in terms.iter().zip(row_cells.iter().skip(1)) {
                        let h = cell.get("h").and_then(Value::as_str).unwrap_or("");
                        let val = if h.contains("emptyGrade") {
                            String::new()
                        } else if h.contains("<a") {
                            anchor_re
                                .captures(h)
                                .map(|m| text(&m[1]))
                                .unwrap_or_default()
                        } else {
                            text(h)
                        };
                        if !lit.is_empty() {
                            cls.grades.insert(lit.clone(), val);
                        }
                    }
                }
            }
            continue;
        }
        if current.is_none() || !is_assignment {
            continue;
        }
        let key = current.clone().unwrap();
        let mut label = row_cells.first().map(cell_text).unwrap_or_default();
        if let Some(first) = row_cells.first() {
            if let Some(obj) = first.as_object() {
                let h = text(obj.get("h").and_then(Value::as_str).unwrap_or(""));
                if !h.is_empty() {
                    label = h;
                }
            }
        }
        if label.is_empty() {
            continue;
        }
        let aname = aname_re.replace_all(&label, "").trim().to_string();
        let (due, term) = match due_re.captures(&label) {
            Some(am) => (
                am[1].replace("Due:", "").trim().to_string(),
                am[2].to_string(),
            ),
            None => (String::new(), String::new()),
        };
        let mut a_terms: IndexMap<String, String> = IndexMap::new();
        for (lit, cell) in terms.iter().zip(row_cells.iter().skip(1)) {
            let v = cell_text(cell);
            if !v.is_empty() {
                a_terms.insert(lit.clone(), v);
            }
        }
        let a_grade = a_terms.values().next().cloned().unwrap_or_default();
        if let Some(cls) = classes.get_mut(&key) {
            let name = cls.name.clone();
            let period = cls.period.clone();
            cls.assignments.push(Assignment {
                name: aname,
                grade: a_grade,
                terms: a_terms,
                due,
                term,
                cls: name,
                period,
            });
        }
    }

    let mut ordered: Vec<ClassInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for key in &order {
        if let Some(c) = classes.get(key) {
            ordered.push(c.clone());
            seen.insert(c.cor_num_id.clone());
        }
    }
    for (_, c) in classes.iter() {
        if !seen.contains(&c.cor_num_id) {
            ordered.push(c.clone());
        }
    }
    ordered
}

// ── GPA ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize)]
pub struct GpaRow {
    pub kind: String,
    pub gpa: Option<f64>,
    pub credits: Option<f64>,
    pub failed_credits: Option<f64>,
    pub rank: String,
    pub rank_of: String,
    pub rank_date: String,
    pub school_year: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Gpa {
    pub rows: Vec<GpaRow>,
    pub school_year: String,
}

impl Gpa {
    pub fn unweighted(&self) -> Option<f64> {
        for r in &self.rows {
            if r.kind.to_lowercase().starts_with("normal") || r.kind.is_empty() {
                return r.gpa;
            }
        }
        None
    }

    pub fn weighted(&self) -> Option<f64> {
        for r in &self.rows {
            if r.kind.to_lowercase().contains("weight") {
                return r.gpa;
            }
        }
        None
    }

    pub fn rank(&self) -> String {
        for r in &self.rows {
            if !r.rank.is_empty() {
                return format!("{} of {}", r.rank, r.rank_of).trim().to_string();
            }
        }
        String::new()
    }
}

fn num(s: &str) -> Option<f64> {
    s.replace(',', "").parse::<f64>().ok()
}

fn col(cells: &[String], idx: &[(String, usize)], names: &[&str]) -> String {
    for n in names {
        for (h, pos) in idx {
            if h.contains(n) && *pos < cells.len() {
                return cells[*pos].clone();
            }
        }
    }
    String::new()
}

pub fn parse_gpa(html_fragment: &str) -> Gpa {
    static YEAR_RE: OnceLock<Regex> = OnceLock::new();
    static DIVIDER_RE: OnceLock<Regex> = OnceLock::new();
    static RANK_RE: OnceLock<Regex> = OnceLock::new();
    static FALLBACK_RE: OnceLock<Regex> = OnceLock::new();

    let year_re = YEAR_RE.get_or_init(|| Regex::new(r"(\d{4})\s*-\s*(\d{4}) School Year").unwrap());
    let divider_re =
        DIVIDER_RE.get_or_init(|| Regex::new(r"^\d{4}\s*-\s*\d{4} School Year").unwrap());
    let rank_re = RANK_RE.get_or_init(|| Regex::new(r"^(\S+)\s+of\s+(\S+)").unwrap());
    let fallback_re = FALLBACK_RE.get_or_init(|| {
        Regex::new(r"(Normal|Weighted)\s+([0-9.]+)\s+([0-9.]+)\s+([0-9.]+)\s+(\d+)\s+of\s+(\d+)")
            .unwrap()
    });

    let mut g = Gpa::default();
    let plain = text(html_fragment);
    if let Some(m) = year_re.captures(&plain) {
        g.school_year = format!("{}-{}", &m[1], &m[2]);
    }
    for (_, body) in tables(html_fragment) {
        let rows = table_rows(&body);
        if rows.is_empty() {
            continue;
        }
        let header: Vec<String> = cells(&rows[0])
            .iter()
            .map(|c| text(c).to_lowercase())
            .collect();
        if !header.iter().any(|h| h.contains("gpa")) {
            continue;
        }
        let mut idx: Vec<(String, usize)> = Vec::new();
        for (i, name) in header.iter().enumerate() {
            if let Some(entry) = idx.iter_mut().find(|(n, _)| n == name) {
                entry.1 = i;
            } else {
                idx.push((name.clone(), i));
            }
        }
        for row in rows.iter().skip(1) {
            let row_cells: Vec<String> = cells(row).iter().map(|c| text(c)).collect();
            if row_cells.iter().all(|c| c.is_empty()) {
                continue;
            }
            if !row_cells.is_empty() && divider_re.is_match(&row_cells[0]) {
                continue;
            }
            let raw_rank = col(&row_cells, &idx, &["rank"]);
            let (rank, rank_of) = match rank_re.captures(&raw_rank) {
                Some(rm) => (rm[1].to_string(), rm[2].to_string()),
                None => (raw_rank, String::new()),
            };
            let mut kind = col(&row_cells, &idx, &["gpa type", "type"]);
            if kind.is_empty() {
                kind = row_cells.first().cloned().unwrap_or_default();
            }
            g.rows.push(GpaRow {
                kind,
                gpa: num(&col(&row_cells, &idx, &["cumulative gpa", "gpa"])),
                credits: num(&col(&row_cells, &idx, &["earned"])),
                failed_credits: num(&col(&row_cells, &idx, &["failed"])),
                rank,
                rank_of,
                rank_date: col(&row_cells, &idx, &["rank date", "date"]),
                school_year: String::new(),
            });
        }
    }
    if g.rows.is_empty() {
        if let Some(m) = fallback_re.captures(&plain) {
            g.rows.push(GpaRow {
                kind: m[1].to_string(),
                gpa: num(&m[2]),
                credits: num(&m[3]),
                failed_credits: num(&m[4]),
                rank: m[5].to_string(),
                rank_of: m[6].to_string(),
                rank_date: String::new(),
                school_year: String::new(),
            });
        }
    }
    g
}

// ── schedule ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct ScheduledClass {
    pub period: String,
    pub term: String,
    pub name: String,
    pub teacher: String,
    pub room: String,
    pub school: String,
    pub days: String,
}

pub fn period_times(gradebook_html: &str) -> IndexMap<String, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?is)>\s*Period\s*</label>\s*(\d+)\s*<span[^>]*>\(?\s*(\d{1,2}:\d{2}\s*[AP]M\s*-\s*\d{1,2}:\d{2}\s*[AP]M)",
        )
        .unwrap()
    });
    let mut out: IndexMap<String, String> = IndexMap::new();
    for m in re.captures_iter(gradebook_html) {
        let time = ws_re().replace_all(&m[2], " ").to_string();
        out.entry(m[1].to_string()).or_insert(time);
    }
    out
}

pub fn parse_schedule(markup: &str) -> Vec<ScheduledClass> {
    static CELL_RE: OnceLock<Regex> = OnceLock::new();
    static ANCHOR_RE: OnceLock<Regex> = OnceLock::new();
    static NBSP_RE: OnceLock<Regex> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    static ROOM_TAIL_RE: OnceLock<Regex> = OnceLock::new();
    static ROOM_RE: OnceLock<Regex> = OnceLock::new();

    let cell_re = CELL_RE
        .get_or_init(|| Regex::new(r"grid_MATRIXStudentClasses_\d+_\d+_(\d+)_(\d+)$").unwrap());
    let anchor_re = ANCHOR_RE.get_or_init(|| Regex::new(r"(?s)<a\b[^>]*>(.*?)</a>").unwrap());
    let nbsp_re = NBSP_RE.get_or_init(|| Regex::new(r"&nbsp;+").unwrap());
    let br_re = BR_RE.get_or_init(|| Regex::new(r"<br\s*/?>").unwrap());
    let room_tail_re = ROOM_TAIL_RE.get_or_init(|| Regex::new(r"(?i)\s*Room\s+.*$").unwrap());
    let room_re = ROOM_RE.get_or_init(|| Regex::new(r"(?i)Room\s+(\S.*)$").unwrap());

    let mut out: Vec<ScheduledClass> = Vec::new();
    for (tid, body) in tables(markup) {
        let cap = match cell_re.captures(&tid) {
            Some(c) => c,
            None => continue,
        };
        let anchors: Vec<String> = anchor_re
            .captures_iter(&body)
            .map(|c| text(&c[1]))
            .collect();
        if anchors.is_empty() || anchors[0].is_empty() {
            continue;
        }
        let plain = nbsp_re.replace_all(&body, " | ");
        let plain = br_re.replace_all(&plain, " | ");
        let parts: Vec<String> = plain
            .split('|')
            .map(text)
            .filter(|x| !x.is_empty())
            .collect();
        let mut days = String::new();
        let mut room = String::new();
        let mut school = String::new();
        for part in &parts {
            let lower = part.to_lowercase();
            if lower.starts_with("days ") {
                let tail = &part[5..];
                days = room_tail_re.replace_all(tail, "").trim().to_string();
                if let Some(rm) = room_re.captures(part) {
                    room = rm[1].trim().to_string();
                }
            } else if lower.starts_with("room ") {
                room = part[5..].trim().to_string();
            } else if part.ends_with("School") && !part.starts_with("Room") {
                school = part.clone();
            }
        }
        out.push(ScheduledClass {
            period: cap[1].to_string(),
            term: cap[2].to_string(),
            name: anchors[0].clone(),
            teacher: anchors.get(1).cloned().unwrap_or_default(),
            room,
            days,
            school,
        });
    }
    out.sort_by_key(|c| {
        (
            c.period.parse::<i64>().unwrap_or(99),
            c.term.parse::<i64>().unwrap_or(99),
        )
    });
    out
}

/// Interpret a two-digit year relative to `today` (nearest century), so the
/// parser keeps working across century boundaries instead of assuming 20xx.
fn expand_two_digit_year(two_digit: i32, today: NaiveDate) -> i32 {
    let current_century = (today.year() / 100) * 100;
    let mut year = current_century + two_digit;
    if year < today.year() - 50 {
        year += 100;
    } else if year > today.year() + 50 {
        year -= 100;
    }
    year
}

pub fn current_term(markup: &str, today: Option<NaiveDate>) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r#"grid_(\d+)_DAYS["']?[^>]*>.*?(\d{2})/(\d{2})/(\d{2})\s*[-–]\s*(\d{2})/(\d{2})/(\d{2})"#,
        )
        .unwrap()
    });
    let today = today.unwrap_or_else(|| Local::now().date_naive());
    for m in re.captures_iter(markup) {
        let start = NaiveDate::from_ymd_opt(
            expand_two_digit_year(m[4].parse::<i32>().unwrap_or(0), today),
            m[2].parse::<u32>().unwrap_or(0),
            m[3].parse::<u32>().unwrap_or(0),
        );
        let end = NaiveDate::from_ymd_opt(
            expand_two_digit_year(m[7].parse::<i32>().unwrap_or(0), today),
            m[5].parse::<u32>().unwrap_or(0),
            m[6].parse::<u32>().unwrap_or(0),
        );
        if let (Some(start), Some(end)) = (start, end) {
            if start <= today && today <= end {
                return m[1].to_string();
            }
        }
    }
    String::new()
}

// ── attendance ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct AttendanceEntry {
    pub date: String,
    pub reason: String,
    pub period: String,
    pub cls: String,
}

pub fn parse_attendance(markup: &str) -> Vec<AttendanceEntry> {
    let mut out = Vec::new();
    for (tid, body) in tables(markup) {
        if !tid.starts_with("grid_attendanceHistory") {
            continue;
        }
        let rows = table_rows(&body);
        for row in rows.iter().skip(1) {
            let row_cells: Vec<String> = cells(row).iter().map(|c| text(c)).collect();
            if row_cells.is_empty() || row_cells[0].is_empty() {
                continue;
            }
            out.push(AttendanceEntry {
                date: row_cells[0].clone(),
                reason: row_cells.get(1).cloned().unwrap_or_default(),
                period: row_cells.get(2).cloned().unwrap_or_default(),
                cls: row_cells.get(3).cloned().unwrap_or_default(),
            });
        }
    }
    out
}

pub fn parse_attendance_today(markup: &str) -> String {
    let body = match find_table(markup, "grid_todaysattendance") {
        Some(b) if !b.is_empty() => b,
        _ => return String::new(),
    };
    let rows: Vec<String> = table_rows(&body).iter().map(|r| text(r)).collect();
    rows.join(" ")
}

// ── events / misc ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub title: String,
    pub when: String,
    pub kind: String,
}

pub fn parse_events(markup: &str) -> Vec<Event> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?s)class=['"][^'"]*sf_evtTitle[^'"]*['"][^>]*>(.*?)</"#).unwrap()
    });
    let mut out = Vec::new();
    for m in re.captures_iter(markup) {
        let t = text(&m[1]);
        if !t.is_empty() {
            out.push(Event {
                title: t,
                when: String::new(),
                kind: String::new(),
            });
        }
    }
    out
}
