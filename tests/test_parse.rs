//! Parser tests against synthetic pages shaped like the real portal.

mod common;

use chrono::NaiveDate;
use common::pages;
use indexmap::IndexMap;
use skyward::parse;

#[test]
fn test_student() {
    let s = parse::parse_student(&pages::gradebook());
    assert_eq!(s.name, "Student");
    assert_eq!(s.school, "Example High School");
    assert_eq!(s.student_id, pages::STUDENT_ID);
}

#[test]
fn test_classes_have_teacher_period_time() {
    let classes = parse::parse_gradebook(&pages::gradebook());
    let names: Vec<&str> = classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Algebra I", "Biology", "English 10"]);
    let a = &classes[0];
    assert_eq!(
        (a.period.as_str(), a.time.as_str(), a.teacher.as_str()),
        ("1", "8:00 AM - 8:50 AM", "Ms. Addams")
    );
    assert_eq!(a.section, "01");
}

#[test]
fn test_term_grades_and_current() {
    let classes = parse::parse_gradebook(&pages::gradebook());
    let (algebra, bio, english) = (&classes[0], &classes[1], &classes[2]);
    let grades: IndexMap<String, String> = [
        ("Q1".to_string(), "A".to_string()),
        ("Q2".to_string(), "".to_string()),
        ("S1".to_string(), "A".to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(algebra.grades, grades);
    assert_eq!(algebra.current(), "A");
    assert_eq!(bio.current(), "B", "S1 beats Q2 when both posted");
    assert_eq!(english.current(), "A");
}

#[test]
fn test_assignments_with_due_and_term() {
    let classes = parse::parse_gradebook(&pages::gradebook());
    let algebra = &classes[0];
    let names: Vec<&str> = algebra
        .assignments
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["Quiz 1", "Quiz 2", "Homework Set 3"]);
    let hw = algebra.assignments.last().unwrap();
    assert_eq!(hw.due, "11/12/2026");
    assert_eq!(hw.term, "Q2");
    assert_eq!(hw.grade, "");
    let first_terms: IndexMap<String, String> =
        [("Q1".to_string(), "A".to_string())].into_iter().collect();
    assert_eq!(algebra.assignments[0].terms, first_terms);
    assert_eq!(algebra.assignments[0].grade, "A");
}

#[test]
fn test_period_times() {
    let times = parse::period_times(&pages::gradebook());
    let expected: IndexMap<String, String> = [
        ("1".to_string(), "8:00 AM - 8:50 AM".to_string()),
        ("2".to_string(), "9:00 AM - 9:50 AM".to_string()),
        ("3".to_string(), "10:00 AM - 10:50 AM".to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(times, expected);
}

#[test]
fn test_schedule_cells() {
    let sch = parse::parse_schedule(&pages::schedule());
    let first: Vec<_> = sch.iter().filter(|c| c.period == "1").collect();
    let terms: std::collections::HashSet<&str> = first.iter().map(|c| c.term.as_str()).collect();
    assert_eq!(terms, ["1", "2"].into_iter().collect());
    assert_eq!(first[0].name, "Algebra I");
    assert_eq!(first[0].teacher, "Ms. Addams");
    assert_eq!(first[0].room, "101");
    assert_eq!(first[0].days, "M,T,W,R,F");
    assert_eq!(first[0].school, "Example High School");
    // empty slots are skipped entirely
    assert!(!sch.iter().any(|c| c.period == "5"));
    let lunch = sch.iter().find(|c| c.name == "Lunch").unwrap();
    assert_eq!(lunch.teacher, "");
    assert_eq!(lunch.room, "Cafeteria");
}

#[test]
fn test_current_term_from_date_ranges() {
    let page = pages::schedule();
    assert_eq!(
        parse::current_term(&page, NaiveDate::from_ymd_opt(2026, 9, 15)),
        "1"
    );
    assert_eq!(
        parse::current_term(&page, NaiveDate::from_ymd_opt(2026, 12, 1)),
        "2"
    );
    assert_eq!(
        parse::current_term(&page, NaiveDate::from_ymd_opt(2027, 5, 1)),
        ""
    );
}

#[test]
fn test_current_term_across_century() {
    let page = r#"<div id="grid_9_DAYS"><span>(12/01/99 - 01/30/00)</span></div>"#;
    assert_eq!(
        parse::current_term(page, NaiveDate::from_ymd_opt(2099, 12, 15)),
        "9"
    );
    assert_eq!(
        parse::current_term(page, NaiveDate::from_ymd_opt(2100, 1, 10)),
        "9"
    );
}

#[test]
fn test_attendance() {
    let entries = parse::parse_attendance(&pages::attendance());
    let reasons: Vec<&str> = entries.iter().map(|e| e.reason.as_str()).collect();
    assert_eq!(reasons, ["Excused (Doctor Visit)", "Unexcused"]);
    assert_eq!(entries[1].period, "3");
    assert_eq!(entries[1].cls, "English 10");
    assert!(parse::parse_attendance_today(&pages::attendance()).contains("No Absences or Tardies"));
}

#[test]
fn test_gpa_dialog() {
    let g = parse::parse_gpa(&pages::gpa_dialog());
    assert_eq!(g.school_year, "2026-2027");
    assert_eq!(g.unweighted(), Some(3.75));
    assert_eq!(g.weighted(), None);
    assert_eq!(g.rank(), "42 of 310");
    assert_eq!(g.rows[0].credits, Some(12.5));
    assert_eq!(g.rows.len(), 1, "year divider rows are not GPA rows");
}

#[test]
fn test_gpa_text_fallback() {
    let g = parse::parse_gpa("<div>Normal 3.50000 2.000 0.000 9 of 100</div>");
    assert_eq!(g.unweighted(), Some(3.5));
    assert_eq!(g.rank(), "9 of 100");
}

#[test]
fn test_parse_empty_page_is_safe() {
    assert!(parse::parse_gradebook("<html></html>").is_empty());
    assert!(parse::parse_schedule("").is_empty());
    assert!(parse::parse_attendance("").is_empty());
    assert_eq!(
        parse::parse_student("<!doctype html><title>Family Access</title>").name,
        ""
    );
}
