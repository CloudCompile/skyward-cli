//! skyward — grades, assignments, schedule and attendance from Skyward.
//!
//! Point it at your district's Skyward Student/Family Access URL and it logs
//! in fresh every run (Skyward sessions die in minutes, so no cookie cache).

use chrono::{Local, NaiveDate};
use clap::{Args, Parser, Subcommand};
use indexmap::IndexMap;
use serde::Serialize;

use crate::client::{self, SkywardClient, SkywardError};
use crate::parse;
use crate::render;

const BASE_HELP: &str = "Skyward web base URL, e.g. https://skyward.example.org/Sky/web/ \
(or SKYWARD_BASE, or base= in the config file)";

#[derive(Parser)]
#[command(
    name = "skyward",
    about = "Skyward grades, assignments, schedule and attendance in your terminal.",
    arg_required_else_help = true,
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Current grades for every class.
    Grades(GradesArgs),
    /// Recent assignments, newest due date first.
    Assignments(AssignmentsArgs),
    /// Today's schedule with times and rooms.
    Schedule(ScheduleArgs),
    /// Attendance history (absences, tardies, excused periods).
    Attendance(AttendanceArgs),
}

#[derive(Args, Clone, Debug)]
struct CommonArgs {
    #[arg(long, value_name = "URL", help = BASE_HELP)]
    base: Option<String>,
    #[arg(long, short = 'u', help = "Username (or SKYWARD_USER)")]
    user: Option<String>,
    #[arg(long, short = 'p', help = "Password (or SKYWARD_PASS)")]
    password: Option<String>,
    #[arg(long, help = "MFA/security code if required")]
    security_code: Option<String>,
    #[arg(long = "json", help = "Machine-readable output")]
    json_out: bool,
}

#[derive(Args)]
struct GradesArgs {
    #[command(flatten)]
    common: CommonArgs,
    #[arg(long, help = "Include GPA and class rank")]
    gpa: bool,
}

#[derive(Args)]
struct AssignmentsArgs {
    #[command(flatten)]
    common: CommonArgs,
    #[arg(long, short = 'c', help = "Filter by course or teacher")]
    course: Option<String>,
    #[arg(long, short = 'n', help = "Max rows per course")]
    limit: Option<usize>,
    #[arg(long, short = 'm', help = "Only ungraded assignments")]
    missing: bool,
}

#[derive(Args)]
struct ScheduleArgs {
    #[command(flatten)]
    common: CommonArgs,
    #[arg(long, help = "e.g. 2026-11-20 (default: today)")]
    day: Option<String>,
}

#[derive(Args)]
struct AttendanceArgs {
    #[command(flatten)]
    common: CommonArgs,
}

pub fn run() -> i32 {
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::Grades(args) => cmd_grades(args),
        Commands::Assignments(args) => cmd_assignments(args),
        Commands::Schedule(args) => cmd_schedule(args),
        Commands::Attendance(args) => cmd_attendance(args),
    };
    match result {
        Ok(code) => code,
        Err(SkywardError::Login(msg)) => {
            eprintln!("login failed: {msg}");
            2
        }
        Err(e) => {
            eprintln!("skyward error: {e}");
            3
        }
    }
}

fn opts(common: &CommonArgs) -> Result<(SkywardClient, parse::Student), SkywardError> {
    let creds = client::resolve_credentials(
        common.user.as_deref(),
        common.password.as_deref(),
        common.security_code.as_deref(),
        true,
    )?;
    let base = client::resolve_base(common.base.as_deref());
    let mut c = SkywardClient::new(&base);
    c.login(&creds)?;
    let student = parse::parse_student(&c.gradebook(false)?);
    Ok((c, student))
}

fn print_json<T: Serialize>(value: &T) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("serialize json")
    );
}

#[derive(Serialize)]
struct GradesOut {
    student: parse::Student,
    classes: Vec<parse::ClassInfo>,
    gpa: Option<parse::Gpa>,
}

fn cmd_grades(args: GradesArgs) -> Result<i32, SkywardError> {
    let (mut c, student) = opts(&args.common)?;
    let classes = parse::parse_gradebook(&c.gradebook(false)?);
    let g = if args.gpa { Some(c.gpa()?) } else { None };
    if args.common.json_out {
        let out = GradesOut {
            student,
            classes,
            gpa: g,
        };
        print_json(&out);
        return Ok(0);
    }
    render::render_grades(&student, &classes, g.as_ref());
    Ok(0)
}

#[derive(Serialize)]
struct CourseOut {
    course: String,
    period: String,
    teacher: String,
    current: String,
    assignments: Vec<parse::Assignment>,
}

#[derive(Serialize)]
struct AssignmentsOut {
    student: parse::Student,
    courses: Vec<CourseOut>,
}

fn cmd_assignments(args: AssignmentsArgs) -> Result<i32, SkywardError> {
    let (mut c, student) = opts(&args.common)?;
    let classes = parse::parse_gradebook(&c.gradebook(false)?);
    if args.common.json_out {
        let mut courses = Vec::new();
        for cl in &classes {
            if let Some(course) = &args.course {
                let lower = course.to_lowercase();
                if !cl.name.to_lowercase().contains(&lower)
                    && !cl.teacher.to_lowercase().contains(&lower)
                {
                    continue;
                }
            }
            let mut items: Vec<parse::Assignment> = cl.assignments.clone();
            if args.missing {
                items.retain(|a| a.grade.is_empty());
            }
            if let Some(limit) = args.limit {
                if limit > 0 {
                    items.truncate(limit);
                }
            }
            courses.push(CourseOut {
                course: cl.name.clone(),
                period: cl.period.clone(),
                teacher: cl.teacher.clone(),
                current: cl.current(),
                assignments: items,
            });
        }
        let out = AssignmentsOut { student, courses };
        print_json(&out);
        return Ok(0);
    }
    render::render_assignments(
        &student,
        &classes,
        args.course.as_deref(),
        args.limit,
        args.missing,
    );
    Ok(0)
}

#[derive(Serialize)]
struct ScheduleOut {
    student: parse::Student,
    term: String,
    date: String,
    classes: Vec<parse::ScheduledClass>,
    times: IndexMap<String, String>,
}

fn cmd_schedule(args: ScheduleArgs) -> Result<i32, SkywardError> {
    let when = match &args.day {
        Some(day) => match NaiveDate::parse_from_str(day, "%Y-%m-%d") {
            Ok(d) => d,
            Err(_) => {
                eprintln!("bad --day '{day}'; use YYYY-MM-DD");
                return Ok(1);
            }
        },
        None => Local::now().date_naive(),
    };
    let (mut c, student) = opts(&args.common)?;
    let gb = c.gradebook(false)?;
    let sch_page = c.schedule(false)?;
    let sch = parse::parse_schedule(&sch_page);
    let term = parse::current_term(&sch_page, None);
    let times = parse::period_times(&gb);
    if args.common.json_out {
        let out = ScheduleOut {
            student,
            term,
            date: when.format("%Y-%m-%d").to_string(),
            classes: sch,
            times,
        };
        print_json(&out);
        return Ok(0);
    }
    render::render_schedule(&student, &sch, &term, &times, Some(when));
    Ok(0)
}

#[derive(Serialize)]
struct AttendanceOut {
    student: parse::Student,
    today: String,
    entries: Vec<parse::AttendanceEntry>,
}

fn cmd_attendance(args: AttendanceArgs) -> Result<i32, SkywardError> {
    let (mut c, student) = opts(&args.common)?;
    let page = c.attendance(false)?;
    let entries = parse::parse_attendance(&page);
    let today_line = parse::parse_attendance_today(&page);
    if args.common.json_out {
        let out = AttendanceOut {
            student,
            today: today_line,
            entries,
        };
        print_json(&out);
        return Ok(0);
    }
    render::render_attendance(&student, &entries, &today_line);
    Ok(0)
}
