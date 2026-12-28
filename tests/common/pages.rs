//! Synthetic Skyward pages with the same structure as the real portal.
//!
//! Built by hand rather than copied from a live session so no student data
//! lives in the repo. Shapes were verified against the real pages: login
//! detailform, `sff.sv()` inline state, and the `sf_gridObjects` JSON the
//! gradebook hands to the browser.

use serde_json::{json, Value};

pub const STUDENT_ID: &str = "111111";
pub const ENTITY_ID: &str = "222";

pub fn login_page() -> String {
    r#"<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN">
<html><head><title>Skyward: Loading page... (05.26.10.00.02-12.8)</title></head>
<body>
<form style='display:none;' name='navform' method='post' action='sepadm01.w'>
<input type="hidden" name="nameid" id="nameid" value="-1" />
<input type="hidden" name="ButtonID" id="ButtonID" value="" />
</form>
<form name='detailform' id='detailform' action='' method='post'>
<label class='EditLabelL' for='login'><div id='lblUsername'>Username</div></label><input type='text' class='EditInput' name='login' id='login'  autocomplete='off' tabIndex='5' style='width:163px; ' maxlength='50' aria-label='Username' size='28'  />
<label class='EditLabelL' for='password'><div id='lblPassword'>Password</div></label><input type='password' class='EditInput' name='password' id='password'  autocomplete='off' tabIndex='10' style='width:163px; ' maxlength='100' aria-label='Password' size='28'  />
<input type='text' class='EditInput' name='securityCode' id='securityCode' tabIndex='11' maxlength='50' aria-label='Security Code' size='28' />
<input type="checkbox" class="" name="cTrustDevice" id="cTrustDevice" tabIndex="11" />
<input type="hidden" name="SecurityMenuID" id="SecurityMenuID" value="0" />
<input type="hidden" name="nameid" id="nameid" value="-1" />
<input type="hidden" name="CurrentProgram" id="CurrentProgram" value="skyportlogin.w" />
<input type="hidden" name="Browser" id="Browser" value="IE" />
<input type="hidden" name="BrowserPlatform" id="BrowserPlatform" value="Win32" />
<input type="hidden" name="noheader" id="noheader" value="yes" />
<input type="hidden" name="duserid" id="duserid" value="-1" />
<input type="hidden" name="HomePage" id="HomePage" value="sepadm01.w" />
<input type="hidden" name="loginID" id="loginID" value="-1" />
<input type="hidden" name="hAnon" id="hAnon" value="aN0nT0k3n" />
<input type="hidden" name="pageused" id="pageused" value="Desktop" />
<input type="hidden" name="hforgotLoginPage" id="hforgotLoginPage" value="seplog01" />
<input type="hidden" name="qfileretr000" value="" />
</form>
<script type="text/javascript">
function tryLogin() { getExtraInfo('skyporthttp.w','tryLogin','login',''); }
</script>
</body></html>"#
        .to_string()
}

fn shell(title: &str, body: &str, pages: Vec<(String, Value)>) -> String {
    let state = [
        ("sessionid", "200000130000001"),
        ("encses", "SeSsIoNkEyAbCdEf"),
        ("dwd", "1001"),
        ("nameid", STUDENT_ID),
        ("gridCount", "1"),
    ];
    let sv = state
        .iter()
        .map(|(k, v)| format!("sff.sv('{k}', '{v}');"))
        .collect::<Vec<_>>()
        .join("\n");
    let grids: Vec<(String, Value)> = pages
        .into_iter()
        .filter(|(k, _)| k.starts_with("stuGradesGrid_"))
        .collect();
    let objs = if grids.is_empty() {
        String::new()
    } else {
        let merged = Value::Object(
            grids
                .into_iter()
                .collect::<serde_json::Map<String, Value>>(),
        );
        format!(
            "sff.sv('sf_gridObjects',$.extend((sff.getValue('sf_gridObjects') || {{}}), {}));",
            serde_json::to_string(&merged).unwrap()
        )
    };
    format!(
        r#"<!doctype html>
<html lang='en'>
<head><meta http-equiv='Content-Type' charset='ISO-8859-1'>
<meta name="robots" content="noindex, nofollow">
<title>{title}</title>
<script type='text/javascript'>
var sffDefer = [];
</script>
</head>
<body>
{body}
<input id='reloadValue' type='hidden' name='reloadValue' value='' />
<script type='text/javascript' data-rel='sff'>{sv}
{objs}</script>
</body></html>"#
    )
}

// ── gradebook ────────────────────────────────────────────────────────────

const CLASSES: [(&str, &str, &str, &str, &str, &str); 3] = [
    (
        "900001",
        "01",
        "Algebra I",
        "1",
        "8:00 AM - 8:50 AM",
        "Ms. Addams",
    ),
    (
        "900002",
        "02",
        "Biology",
        "2",
        "9:00 AM - 9:50 AM",
        "Mr. Bode",
    ),
    (
        "900003",
        "03",
        "English 10",
        "3",
        "10:00 AM - 10:50 AM",
        "Dr. Curry",
    ),
];

fn class_table(
    cor: &str,
    sec: &str,
    name: &str,
    period: &str,
    window: &str,
    teacher: &str,
) -> String {
    format!(
        r#"<table id="classDesc_{STUDENT_ID}_{cor}_0_{sec}"><tr><td class="vAt" style="width:16px" rowspan="3"><a id='exp_{cor}_{sec}_{STUDENT_ID}' name='exp_{cor}_{sec}_{STUDENT_ID}' class='sf_expander' href="javascript:void(0)"></a></td><td><span class='bld classDesc'><a id='cls{cor}' name='cls{cor}' href="javascript:void(0)" aria-haspopup='dialog'>{name}</a></span></td></tr><tr><td style="padding-left:10px"><label class="sf_labelRight">Period</label>{period}<span class='fXs fWn'>({window})</span></td></tr><tr><td style="padding-left:10px"><a id='tch{cor}' name='tch{cor}' href="javascript:void(0)" aria-haspopup='dialog'>{teacher}</a></td></tr></table>"#
    )
}

fn grade_cell(cor: &str, sec: &str, grade: &str) -> String {
    if grade.is_empty() {
        return "<td class='sf_highlightYellow emptyGrade'><div class='gW'></div></td>".to_string();
    }
    format!(
        "<td class='pB'><div class='gW'><a id='showGradeInfo' name='showGradeInfo' data-sId='{STUDENT_ID}' data-eId='{ENTITY_ID}' data-cNI='{cor}' data-trk='0' data-sec='{sec}' data-gId='1' data-bkt='TERM 1' data-lit='Q1' data-isEoc='no' href=\"javascript:void(0)\">{grade}</a></div></td>"
    )
}

const TERM_HEADERS: [&str; 3] = ["Q1", "Q2", "S1"];

fn assignment_row(
    cor: &str,
    sec: &str,
    name: &str,
    due: &str,
    term: &str,
    grade: &str,
) -> Vec<Value> {
    let label = format!(
        "<td class=\"nPd aC\"><div class='bEw'><a id='showAssignmentInfo' name='showAssignmentInfo' data-eId='x' data-sId='{STUDENT_ID}' href=\"javascript:void(0)\">{name}</a></br><label class=\"sf_labelRight\">Due:</label><span class='fXs fIl'>{due}&nbsp;&nbsp;({term})</span></div></td>"
    );
    let mut row = vec![json!({"h": label})];
    for t in TERM_HEADERS {
        let g = if t == term { grade } else { "" };
        row.push(json!({"h": grade_cell(cor, sec, g)}));
    }
    row
}

type AssignmentFixture = (&'static str, &'static str, &'static str, &'static str);

struct GradeFixture {
    terms: [&'static str; 3],
    assignments: Vec<AssignmentFixture>,
}

fn grade_fixtures() -> Vec<GradeFixture> {
    vec![
        GradeFixture {
            terms: ["A", "", "A"],
            assignments: vec![
                ("Quiz 1", "09/10/2026", "Q1", "A"),
                ("Quiz 2", "10/01/2026", "Q1", "B"),
                ("Homework Set 3", "11/12/2026", "Q2", ""),
            ],
        },
        GradeFixture {
            terms: ["B", "C", "B"],
            assignments: vec![
                ("Cell Lab", "09/15/2026", "Q1", "B"),
                ("Genetics Test", "11/05/2026", "Q2", "C"),
            ],
        },
        GradeFixture {
            terms: ["A", "A", "A"],
            assignments: vec![
                ("Essay Draft", "10/20/2026", "Q1", "A"),
                ("Book Talk", "11/10/2026", "Q2", ""),
            ],
        },
    ]
}

pub fn gradebook() -> String {
    let fixtures = grade_fixtures();
    let mut rows: Vec<Value> = Vec::new();
    for (idx, (cor, sec, _name, _period, _window, _teacher)) in CLASSES.iter().enumerate() {
        let g = &fixtures[idx];
        let mut class_cells: Vec<Value> = vec![json!({
            "cId": format!("row{cor}"),
            "h": format!("<td scope=\"row\" class=\"cCl\">row{cor}</td>")
        })];
        for (ti, _) in TERM_HEADERS.iter().enumerate() {
            class_cells.push(json!({"h": grade_cell(cor, sec, g.terms[ti])}));
        }
        rows.push(json!({
            "h": format!("<tr group-parent=\"{STUDENT_ID}_{cor}_0_{sec}\" class=\"odd cPd\" data-rowNum='1'>"),
            "c": class_cells,
        }));
        for (aname, due, term, grade) in &g.assignments {
            rows.push(json!({
                "h": format!("<tr group-child=\"{STUDENT_ID}_{cor}_0_{sec}\" class=\"even bZe\">"),
                "c": assignment_row(cor, sec, aname, due, term, grade),
            }));
        }
    }
    let header_cells: Vec<Value> = vec![json!({"h": "<th class=\"cCl\">Class</th>"})]
        .into_iter()
        .chain(
            TERM_HEADERS
                .iter()
                .map(|t| json!({"h": format!("<th class=\"aCt\">{t}</th>")})),
        )
        .collect();
    let grid = json!({
        "id": format!("stuGradesGrid_{STUDENT_ID}_{ENTITY_ID}"),
        "p": false, "rpp": 0, "lc": 1, "t": "default", "z": true,
        "th": {"r": [{"h": "<tr class=\"cPd gHd\">", "c": header_cells}]},
        "tb": {"r": rows},
    });
    let tables: String = CLASSES
        .iter()
        .map(|c| class_table(c.0, c.1, c.2, c.3, c.4, c.5))
        .collect();
    let body = format!(
        r#"<div class="sfTag"><span class="notranslate">Student</span> (Example High School)&nbsp;</div>
<a id='gpaRank_GPA_&nbsp;/&nbsp;Class_Rank' name='gpaRank'>GPA / Class Rank</a>
{tables}
<div id="grid_stuGradesGrid_{STUDENT_ID}_{ENTITY_ID}_gridWrap" class="gridWrap"></div>
<script>sff.sv('studentId', '{STUDENT_ID}'); sff.sv('entity', '{ENTITY_ID}');
sff.sv('stuGradeGrids', '{STUDENT_ID}_{ENTITY_ID}');</script>"#
    );
    shell(
        "Family Access",
        &body,
        vec![(format!("stuGradesGrid_{STUDENT_ID}_{ENTITY_ID}"), grid)],
    )
}

// ── schedule ─────────────────────────────────────────────────────────────

fn cell(period: &str, term: &str, name: &str, teacher: &str, room: &str) -> String {
    if name.is_empty() {
        return format!(
            r#"<table id="grid_MATRIXStudentClasses_{STUDENT_ID}_{ENTITY_ID}_{period}_{term}" grid-table=""><td scope="row">&nbsp;</td></tr></table>"#
        );
    }
    format!(
        r#"<table id="grid_MATRIXStudentClasses_{STUDENT_ID}_{ENTITY_ID}_{period}_{term}" grid-table=""><tbody><tr class=""><td scope="row"><a id="c{period}{term}" href="javascript:void(0)">{name}</a><br><a id="t{period}{term}" href="javascript:void(0)">{teacher}</a><br><span tooltip='Days class meets'>Days M,T,W,R,F</span>&nbsp;&nbsp;&nbsp;Room {room}<br>Example High School</td></tr></table>"#
    )
}

const SCHEDULE: [(&str, &str, &str, &str, &str); 10] = [
    ("1", "1", "Algebra I", "Ms. Addams", "101"),
    ("1", "2", "Algebra I", "Ms. Addams", "101"),
    ("2", "1", "Biology", "Mr. Bode", "Lab 2"),
    ("2", "2", "Biology", "Mr. Bode", "Lab 2"),
    ("3", "1", "English 10", "Dr. Curry", "303"),
    ("3", "2", "English 10", "Dr. Curry", "303"),
    ("4", "1", "Lunch", "", "Cafeteria"),
    ("4", "2", "Lunch", "", "Cafeteria"),
    ("5", "1", "", "", ""),
    ("5", "2", "", "", ""),
];

pub fn schedule() -> String {
    let mut days = String::new();
    for term in ["1", "2"] {
        let range = if term == "1" {
            "09/01/26 - 11/14/26"
        } else {
            "11/15/26 - 01/28/27"
        };
        days += &format!(
            r#"<div id="grid_{term}_DAYS_gridWrap" class="gridWrap"><div class="sf_gridTableWrap"><table id="grid_{term}_DAYS" grid-table=""><tbody><tr class=""><td scope="row"><strong>Term {term}</strong><br><span>({range})</span></td></tr></tbody></table></div></div>"#
        );
    }
    let cells: String = SCHEDULE
        .iter()
        .map(|(p, t, n, tc, r)| cell(p, t, n, tc, r))
        .collect();
    let body = format!(
        r#"<div id="grid_todaysCurrentSchedule"><table><tr><td>Currently Scheduled Class</td></tr></table></div>{days}{cells}"#
    );
    shell("Family Access Schedule", &body, Vec::new())
}

// ── attendance ───────────────────────────────────────────────────────────

pub fn attendance() -> String {
    let rows = [
        ("Thu Nov 12, 2026", "Excused (Doctor Visit)", "2", "Biology"),
        ("Wed Nov 04, 2026", "Unexcused", "3", "English 10"),
    ];
    let trs: String = rows
        .iter()
        .map(|(d, r, p, c)| {
            format!(r#"<tr><td class="sf_rd">{d}</td><td>{r}</td><td>{p}</td><td>{c}</td></tr>"#)
        })
        .collect();
    let body = format!(
        r#"<table id="grid_todaysattendance"><tr><td>Today's Attendance: Wed Nov 18, 2026</td></tr>
<tr><td>Today's attendance listed by student name. No Absences or Tardies were recorded for Student.</td></tr></table>
<table id="grid_attendanceHistory{STUDENT_ID}_{ENTITY_ID}"><tr><td>Date</td><td>Reason</td><td>Period</td><td>Class</td></tr>{trs}</table>"#
    );
    shell("Family Access Attendance", &body, Vec::new())
}

pub fn home() -> String {
    shell(
        "Family Access",
        r#"<a class="sf_navMenuItem" data-nav="sfgradebook001.w">Gradebook</a>"#,
        Vec::new(),
    )
}

// ── AJAX ─────────────────────────────────────────────────────────────────

/// Mirrors httploader.p replies: HTML plus the closing httpCalls script.
pub fn gpa_dialog() -> String {
    r#"<html><body><div class="sfTag"><span class="notranslate">Student</span> (Example High School)</div>
<table grid-table=""><caption>GPA Type CUMULATIVE GPA CUMULATIVE EARNED CREDITS CUMULATIVE FAILED CREDITS Rank Rank Date</caption>
<tbody>
<tr><th>GPA Type</th><th>Cumulative GPA</th><th>Cumulative Earned Credits</th><th>Cumulative Failed Credits</th><th>Rank</th><th>Rank Date</th></tr>
<tr><td colspan="6"><strong>2026 - 2027 School Year</strong></td></tr>
<tr><td>Normal</td><td>3.75000</td><td>12.500</td><td>0.000</td><td>42 of 310</td><td>10/15/2026</td></tr>
</tbody></table><![CDATA[]]>
</body></html>"#
        .to_string()
}

pub fn ajax_error(msg: &str) -> String {
    format!(
        r#"<html><body><![CDATA[]]>
sff.httpCalls['1'] = {{ 'messages':[{{'message':{}}}], 'options':{{status:"error"}} }};
</html></body>"#,
        serde_json::to_string(msg).unwrap()
    )
}
