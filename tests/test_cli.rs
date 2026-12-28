//! CLI tests: run each command end-to-end against the fake portal.

mod common;

use std::collections::HashSet;
use std::process::{Command, Output};

use common::fake_skyward::{FakeSkyward, PASSWORD, USER};
use serde_json::Value;

fn base_cmd(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_skyward"));
    cmd.args(args)
        .env("SKYWARD_CONFIG", "/nonexistent/skyward-cli-test-config")
        .env_remove("SKYWARD_USER")
        .env_remove("SKYWARD_PASS")
        .env_remove("SKYWARD_SECURITY_CODE")
        .env_remove("SKYWARD_BASE")
        .env_remove("SKYWARD_CONFIG_DIR")
        .env("NO_COLOR", "1");
    cmd
}

fn run(fake: &FakeSkyward, args: &[&str]) -> Output {
    let mut cmd = base_cmd(args);
    let base = fake.base();
    cmd.args(["--base", &base, "-u", USER, "-p", PASSWORD]);
    cmd.output().expect("run skyward")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn test_grades_table() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["grades"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    for needle in [
        "Algebra I",
        "Biology",
        "English 10",
        "Ms. Addams",
        "Student",
    ] {
        assert!(out.contains(needle), "missing {needle} in:\n{out}");
    }
    assert!(out.contains("grades"));
}

#[test]
fn test_grades_json() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["grades", "--json"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let data: Value = serde_json::from_str(&stdout(&r)).unwrap();
    assert_eq!(data["student"]["name"], "Student");
    let names: Vec<&str> = data["classes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Algebra I", "Biology", "English 10"]);
    assert!(data["gpa"].is_null());
}

#[test]
fn test_grades_json_with_gpa() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["grades", "--json", "--gpa"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let data: Value = serde_json::from_str(&stdout(&r)).unwrap();
    assert_eq!(data["gpa"]["rows"][0]["gpa"].as_f64(), Some(3.75));
    assert!(fake.pages_served().iter().any(|p| p == "gpa"));
}

#[test]
fn test_grades_gpa_line() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["grades", "--gpa"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    assert!(out.contains("GPA"));
    assert!(out.contains("3.75"));
    assert!(out.contains("42 of 310"));
}

#[test]
fn test_bad_password_exits_2() {
    let fake = FakeSkyward::start();
    let base = fake.base();
    let r = base_cmd(&["grades", "--base", &base, "-u", USER, "-p", "wrong"])
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(2));
    assert!(text(&r).contains("login failed"));
}

#[test]
fn test_assignments_all() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["assignments"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    assert!(out.contains("Quiz 1"));
    assert!(out.contains("Book Talk"));
}

#[test]
fn test_assignments_course_filter_and_limit() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["assignments", "--course", "biology", "-n", "1"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    assert!(out.contains("Biology"));
    assert!(!out.contains("Algebra I"));
    let rows: Vec<&str> = out.lines().filter(|ln| ln.contains("2026")).collect();
    assert_eq!(rows.len(), 1, "expected one dated row in:\n{out}");
}

#[test]
fn test_assignments_missing_only() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["assignments", "--missing", "--json"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let data: Value = serde_json::from_str(&stdout(&r)).unwrap();
    let mut listed: HashSet<&str> = HashSet::new();
    for course in data["courses"].as_array().unwrap() {
        for a in course["assignments"].as_array().unwrap() {
            listed.insert(a["name"].as_str().unwrap());
        }
    }
    let expected: HashSet<&str> = ["Homework Set 3", "Book Talk"].into_iter().collect();
    assert_eq!(listed, expected);
}

#[test]
fn test_schedule() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["schedule", "--day", "2026-12-01"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    assert!(out.contains("term 2"), "output:\n{out}");
    assert!(out.contains("Algebra I"));
    assert!(out.contains("8:00 AM - 8:50 AM"));
    assert!(out.contains("Cafeteria"));
}

#[test]
fn test_schedule_bad_day() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["schedule", "--day", "tomorrow"]);
    assert_eq!(r.status.code(), Some(1));
    assert!(text(&r).contains("YYYY-MM-DD"));
}

#[test]
fn test_schedule_json() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["schedule", "--day", "2026-12-01", "--json"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let data: Value = serde_json::from_str(&stdout(&r)).unwrap();
    assert_eq!(data["term"], "2");
    assert_eq!(data["times"]["3"], "10:00 AM - 10:50 AM");
}

#[test]
fn test_attendance() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["attendance"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let out = text(&r);
    assert!(out.contains("Excused (Doctor Visit)"));
    assert!(out.contains("Unexcused"));
    assert!(out.contains("Today's Attendance"));
}

#[test]
fn test_attendance_json() {
    let fake = FakeSkyward::start();
    let r = run(&fake, &["attendance", "--json"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let data: Value = serde_json::from_str(&stdout(&r)).unwrap();
    let entries = data["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["date"], "Thu Nov 12, 2026");
}

#[test]
fn test_help_lists_commands() {
    let r = base_cmd(&["--help"]).output().unwrap();
    assert_eq!(r.status.code(), Some(0));
    let out = text(&r);
    for cmd in ["grades", "assignments", "schedule", "attendance"] {
        assert!(out.contains(cmd), "help missing {cmd}:\n{out}");
    }
}
