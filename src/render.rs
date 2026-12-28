//! Renderers for skyward output.
//!
//! Grade colors: A green, B blue, C yellow, D orange, F red, proficiency
//! codes (1-4) get a neutral color. Pending/blank grades are dim dashes.

use std::io::IsTerminal;
use std::sync::OnceLock;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Timelike};
use indexmap::IndexMap;
use regex::Regex;

use crate::parse::{Assignment, AttendanceEntry, ClassInfo, Gpa, ScheduledClass, Student};

fn colors_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal()
}

fn paint(text: &str, code: Option<&str>, enabled: bool) -> String {
    match code {
        Some(c) if enabled && !text.is_empty() => format!("\x1b[{c}m{text}\x1b[0m"),
        _ => text.to_string(),
    }
}

fn push_styled(out: &mut String, text: &str, code: &str, enabled: bool) {
    if text.is_empty() {
        return;
    }
    out.push_str(&paint(text, Some(code), enabled));
}

fn grade_style(grade: &str) -> Option<&'static str> {
    let key = grade
        .trim()
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or(' ');
    match key {
        'A' => Some("1;32"),
        'B' => Some("1;36"),
        'C' => Some("1;33"),
        'D' => Some("1;38;5;208"),
        'F' => Some("1;31"),
        '1' => Some("2"),
        '2' => Some("37"),
        '3' => Some("36"),
        '4' => Some("32"),
        _ => Some("1"),
    }
}

pub fn grade_text(grade: &str, dim_empty: bool) -> (String, Option<&'static str>) {
    if grade.is_empty() {
        return if dim_empty {
            ("–".to_string(), Some("2"))
        } else {
            (String::new(), None)
        };
    }
    (grade.to_string(), grade_style(grade))
}

fn header_line(student: &Student, extra: &str, colors: bool) -> String {
    let mut out = String::new();
    if !student.name.is_empty() {
        push_styled(&mut out, &student.name, "1", colors);
    }
    if !student.school.is_empty() {
        push_styled(&mut out, &format!("  ·  {}", student.school), "2", colors);
    }
    if !extra.is_empty() {
        push_styled(&mut out, &format!("  ·  {extra}"), "2", colors);
    }
    out
}

// ── table ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Justify {
    Left,
    Right,
    Center,
}

struct Column {
    header: String,
    justify: Justify,
    min_width: usize,
}

struct Table {
    columns: Vec<Column>,
    rows: Vec<Vec<(String, Option<&'static str>)>>,
}

fn pad_cell(text: &str, width: usize, justify: Justify) -> String {
    let len = text.chars().count();
    if len >= width {
        return text.to_string();
    }
    let gap = width - len;
    match justify {
        Justify::Left => format!("{text}{}", " ".repeat(gap)),
        Justify::Right => format!("{}{text}", " ".repeat(gap)),
        Justify::Center => {
            let left = gap / 2;
            let right = gap - left;
            format!("{}{text}{}", " ".repeat(left), " ".repeat(right))
        }
    }
}

impl Table {
    fn lines(&self, colors: bool) -> Vec<String> {
        let mut widths: Vec<usize> = self
            .columns
            .iter()
            .map(|c| c.header.chars().count().max(c.min_width))
            .collect();
        for row in &self.rows {
            for (i, (text, _)) in row.iter().enumerate() {
                if i < widths.len() {
                    widths[i] = widths[i].max(text.chars().count());
                }
            }
        }
        let mut lines = Vec::with_capacity(self.rows.len() + 1);
        let mut header = String::new();
        for (i, col) in self.columns.iter().enumerate() {
            if i > 0 {
                header.push_str("  ");
            }
            let padded = pad_cell(&col.header, widths[i], col.justify);
            header.push_str(&paint(&padded, Some("2"), colors));
        }
        lines.push(header);
        for row in &self.rows {
            let mut line = String::new();
            for (i, col) in self.columns.iter().enumerate() {
                if i > 0 {
                    line.push_str("  ");
                }
                let (text, style) = row.get(i).cloned().unwrap_or_else(|| (String::new(), None));
                let padded = pad_cell(&text, widths[i], col.justify);
                line.push_str(&paint(&padded, style, colors));
            }
            lines.push(line);
        }
        lines
    }

    fn print(&self, colors: bool) {
        for line in self.lines(colors) {
            println!("{line}");
        }
    }
}

// ── grades ───────────────────────────────────────────────────────────────

fn terms_of(classes: &[ClassInfo]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for c in classes {
        for k in c.grades.keys() {
            if !seen.contains(k) {
                seen.push(k.clone());
            }
        }
    }
    seen
}

fn courses_table(classes: &[ClassInfo], terms: &[String], colors: bool) {
    let mut columns = vec![
        Column {
            header: "#".to_string(),
            justify: Justify::Right,
            min_width: 0,
        },
        Column {
            header: "Course".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
        Column {
            header: "Teacher".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
    ];
    for t in terms {
        columns.push(Column {
            header: t.clone(),
            justify: Justify::Center,
            min_width: 0,
        });
    }
    let mut rows = Vec::new();
    for c in classes {
        let mut row: Vec<(String, Option<&'static str>)> = vec![
            (c.period.clone(), None),
            (c.name.clone(), None),
            (c.teacher.clone(), Some("2")),
        ];
        for term in terms {
            let grade = c.grades.get(term).map(String::as_str).unwrap_or("");
            row.push(grade_text(grade, true));
        }
        rows.push(row);
    }
    Table { columns, rows }.print(colors);
}

fn gpa_line(gpa: &Gpa, colors: bool) -> String {
    let mut out = String::new();
    if let Some(u) = gpa.unweighted() {
        push_styled(&mut out, "GPA ", "2", colors);
        push_styled(&mut out, &format!("{u:.2}"), "1", colors);
    }
    if let Some(w) = gpa.weighted() {
        push_styled(&mut out, "  ·  weighted ", "2", colors);
        push_styled(&mut out, &format!("{w:.2}"), "1", colors);
    }
    if !gpa.rank().is_empty() {
        push_styled(&mut out, "  ·  rank ", "2", colors);
        push_styled(&mut out, &gpa.rank(), "1", colors);
    }
    out
}

pub fn render_grades(student: &Student, classes: &[ClassInfo], gpa: Option<&Gpa>) {
    let colors = colors_enabled();
    println!("{}", header_line(student, "grades", colors));
    println!();
    let terms = terms_of(classes);
    courses_table(classes, &terms, colors);
    if let Some(g) = gpa {
        if !g.rows.is_empty() || !g.rank().is_empty() {
            println!();
            println!("{}", gpa_line(g, colors));
        }
    }
}

// ── assignments ──────────────────────────────────────────────────────────

fn sort_due(assignments: &[Assignment]) -> Vec<Assignment> {
    let mut items = assignments.to_vec();
    items.sort_by(|a, b| {
        let key = |x: &Assignment| -> (u8, String) {
            match NaiveDate::parse_from_str(&x.due, "%m/%d/%Y") {
                Ok(d) => (0, d.format("%Y-%m-%d").to_string()),
                Err(_) => (1, x.name.to_lowercase()),
            }
        };
        key(b).cmp(&key(a))
    });
    items
}

pub fn render_assignments(
    student: &Student,
    classes: &[ClassInfo],
    only: Option<&str>,
    limit: Option<usize>,
    missing: bool,
) {
    let colors = colors_enabled();
    println!("{}", header_line(student, "assignments", colors));
    let mut shown_any = false;
    for c in classes {
        if let Some(only) = only {
            let needle = only.to_lowercase();
            if !c.name.to_lowercase().contains(&needle)
                && !c.teacher.to_lowercase().contains(&needle)
            {
                continue;
            }
        }
        let mut items = sort_due(&c.assignments);
        if missing {
            items.retain(|a| a.grade.is_empty());
        }
        if let Some(n) = limit {
            if n > 0 {
                items.truncate(n);
            }
        }
        if items.is_empty() {
            continue;
        }
        shown_any = true;
        println!();
        let mut title = String::new();
        if !c.period.is_empty() {
            push_styled(&mut title, &format!("P{} ", c.period), "2", colors);
        }
        push_styled(&mut title, &c.name, "1", colors);
        let current = c.current();
        if !current.is_empty() {
            let style = grade_style(&current).unwrap_or("2");
            push_styled(&mut title, &format!("  {current}"), style, colors);
        }
        println!("{title}");
        let columns = vec![
            Column {
                header: "Due".to_string(),
                justify: Justify::Left,
                min_width: 0,
            },
            Column {
                header: "Assignment".to_string(),
                justify: Justify::Left,
                min_width: 0,
            },
            Column {
                header: "Term".to_string(),
                justify: Justify::Center,
                min_width: 0,
            },
            Column {
                header: "Grade".to_string(),
                justify: Justify::Center,
                min_width: 0,
            },
        ];
        let rows = items
            .iter()
            .map(|a| {
                vec![
                    (
                        if a.due.is_empty() {
                            "—".to_string()
                        } else {
                            a.due.clone()
                        },
                        Some("2"),
                    ),
                    (a.name.clone(), None),
                    (
                        if a.term.is_empty() {
                            "—".to_string()
                        } else {
                            a.term.clone()
                        },
                        Some("2"),
                    ),
                    grade_text(&a.grade, true),
                ]
            })
            .collect();
        Table { columns, rows }.print(colors);
    }
    if !shown_any {
        println!("{}", paint("no matching assignments", Some("2"), colors));
    }
}

// ── schedule ─────────────────────────────────────────────────────────────

fn meets_on(days: &str, when: NaiveDate) -> bool {
    if days.is_empty() {
        return true;
    }
    let d = when.weekday().num_days_from_monday();
    days.split(',').any(|tok| {
        let mapped = match tok.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
            Some('M') => Some(0),
            Some('T') => Some(1),
            Some('W') => Some(2),
            Some('R') => Some(3),
            Some('F') => Some(4),
            Some('S') => Some(5),
            Some('U') => Some(6),
            _ => None,
        };
        mapped == Some(d)
    })
}

pub fn render_schedule(
    student: &Student,
    classes: &[ScheduledClass],
    term: &str,
    times: &IndexMap<String, String>,
    when: Option<NaiveDate>,
) {
    let colors = colors_enabled();
    let when = when.unwrap_or_else(|| Local::now().date_naive());
    let label = format!("{} {}", when.format("%a %b"), when.day());
    let extra = format!(
        "schedule · term {} · {label}",
        if term.is_empty() { "?" } else { term }
    );
    println!("{}", header_line(student, &extra, colors));
    println!();
    let columns = vec![
        Column {
            header: "".to_string(),
            justify: Justify::Left,
            min_width: 3,
        },
        Column {
            header: "Period".to_string(),
            justify: Justify::Right,
            min_width: 6,
        },
        Column {
            header: "Time".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
        Column {
            header: "Class".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
        Column {
            header: "Room".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
    ];
    let mut filtered: Vec<&ScheduledClass> = classes
        .iter()
        .filter(|c| term.is_empty() || c.term == term)
        .collect();
    filtered.sort_by_key(|c| c.period.parse::<i64>().unwrap_or(99));
    let now = Local::now().naive_local();
    let mut current_marked = false;
    let mut rows: Vec<Vec<(String, Option<&'static str>)>> = Vec::new();
    for c in filtered {
        let meets = meets_on(&c.days, when);
        let mut row_style: Option<&'static str> = if meets { None } else { Some("2") };
        let mut mark = "";
        let window = times.get(&c.period).map(String::as_str).unwrap_or("");
        if meets && !current_marked && is_now(window, now) {
            mark = "▸";
            row_style = Some("1");
            current_marked = true;
        }
        let time = if window.is_empty() { "—" } else { window };
        let room = if c.room.is_empty() { "—" } else { &c.room };
        rows.push(vec![
            (mark.to_string(), row_style),
            (c.period.clone(), row_style),
            (time.to_string(), row_style),
            (c.name.clone(), row_style),
            (room.to_string(), row_style),
        ]);
    }
    Table { columns, rows }.print(colors);
    if classes.is_empty() {
        println!(
            "{}",
            paint("no schedule posted for this term", Some("2"), colors)
        );
    }
}

fn is_now(window: &str, now: NaiveDateTime) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(\d{1,2}):(\d{2})\s*([AP]M)\s*-\s*(\d{1,2}):(\d{2})\s*([AP]M)").unwrap()
    });
    let m = match re.captures(window) {
        Some(m) => m,
        None => return false,
    };
    let to_dt = |h: &str, mi: &str, ap: &str| -> Option<NaiveDateTime> {
        let hour = h.parse::<u32>().ok()? % 12 + if ap.eq_ignore_ascii_case("PM") { 12 } else { 0 };
        let minute = mi.parse::<u32>().ok()?;
        now.with_hour(hour)?.with_minute(minute)
    };
    let start = to_dt(&m[1], &m[2], &m[3]);
    let end = to_dt(&m[4], &m[5], &m[6]);
    match (start, end) {
        (Some(start), Some(end)) => start <= now && now <= end,
        _ => false,
    }
}

// ── attendance ───────────────────────────────────────────────────────────

pub fn render_attendance(student: &Student, entries: &[AttendanceEntry], today_line: &str) {
    let colors = colors_enabled();
    println!("{}", header_line(student, "attendance", colors));
    if !today_line.is_empty() {
        println!();
        println!("{}", paint(today_line, Some("2"), colors));
    }
    println!();
    if entries.is_empty() {
        println!(
            "{}",
            paint("no absences or tardies on record", Some("2"), colors)
        );
        return;
    }
    let columns = vec![
        Column {
            header: "Date".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
        Column {
            header: "Reason".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
        Column {
            header: "Period".to_string(),
            justify: Justify::Center,
            min_width: 0,
        },
        Column {
            header: "Class".to_string(),
            justify: Justify::Left,
            min_width: 0,
        },
    ];
    let rows = entries
        .iter()
        .map(|e| {
            let lower = e.reason.to_lowercase();
            let style = if lower.contains("absent") || lower.contains("unexcused") {
                Some("31")
            } else {
                None
            };
            vec![
                (e.date.clone(), None),
                (e.reason.clone(), style),
                (
                    if e.period.is_empty() {
                        "—".to_string()
                    } else {
                        e.period.clone()
                    },
                    Some("2"),
                ),
                (e.cls.clone(), Some("2")),
            ]
        })
        .collect();
    Table { columns, rows }.print(colors);
}
