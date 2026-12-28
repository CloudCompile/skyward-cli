//! Skyward client built on the real Family/Student Access protocol.
//!
//! Flow (confirmed against a live district portal, Nov 2026):
//!
//! 1. GET  web/seplog01.w           -> login form + hidden anti-anon fields (hAnon)
//! 2. POST web/skyporthttp.w        -> the login form itself posts here with
//!    requestAction=eel&codeType=tryLogin&codeValue=login. Response is a
//!    caret-delimited token list inside <li>: dwd^webrecid^wfaaclrecid^wfaacl^
//!    nameid^duserid^usertype^homepage^...^enc^encses^...
//! 3. POST web/sfgradebook001.w etc. with those tokens as form fields (plus
//!    pg=<page>) -> normal HTML pages.
//!
//! Sessions are short lived and a second login can evict the first, so we log
//! in once per run and never keep cookies on disk.

use std::env;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use indexmap::IndexMap;
use regex::Regex;
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, USER_AGENT};

use crate::parse;

// A placeholder, not a real district: which Skyward instance to talk to is a
// per-user setting. Pass --base, set SKYWARD_BASE, or put `base=` in the config.
pub const DEFAULT_BASE: &str = "https://skyward.example.org/Sky/web/";
pub const LOGIN_PAGE: &str = "seplog01.w";
pub const LOGIN_POST: &str = "skyporthttp.w";
pub const GRADEBOOK: &str = "sfgradebook001.w";
pub const GRADEBOOK_DIALOG: &str = "sfgradebook002.w";
pub const SCHEDULE: &str = "sfschedule001.w";
pub const ATTENDANCE: &str = "sfattendance001.w";
pub const HOME: &str = "sfhome01.w";

pub const USER_AGENT_STR: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

// Token order in the skyporthttp.w reply (positional, per Progress's
// extrainfo protocol). Only the ones we use are named.
pub const TOKEN_NAMES: [&str; 16] = [
    "dwd",
    "webrecid",
    "wfaaclrecid",
    "wfaacl",
    "nameid",
    "duserid",
    "usertype",
    "homepage",
    "fromHomePage",
    "hasMessaging",
    "x1",
    "x2",
    "x3",
    "enc",
    "encses",
    "loginHistoryId",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkywardError {
    /// Bad username/password, or the account needs a security code (MFA).
    Login(String),
    /// The portal answered a page request with the login page.
    SessionExpired(String),
    /// Anything the portal rejects or we cannot parse.
    Other(String),
}

impl fmt::Display for SkywardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkywardError::Login(m) | SkywardError::SessionExpired(m) | SkywardError::Other(m) => {
                f.write_str(m)
            }
        }
    }
}

impl std::error::Error for SkywardError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    pub security_code: String,
}

impl Credentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
            security_code: String::new(),
        }
    }

    pub fn with_security_code(mut self, code: impl Into<String>) -> Self {
        self.security_code = code.into();
        self
    }
}

// ── form scraping ────────────────────────────────────────────────────────

fn attr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?s)([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap())
}

fn attrs(tag: &str) -> IndexMap<String, String> {
    attr_re()
        .captures_iter(tag)
        .map(|m| {
            let value = m
                .get(2)
                .or_else(|| m.get(3))
                .map(|x| x.as_str())
                .unwrap_or("");
            (m[1].to_lowercase(), value.to_string())
        })
        .collect()
}

pub fn form_fields(page_html: &str) -> IndexMap<String, String> {
    static FORM_RE: OnceLock<Regex> = OnceLock::new();
    static INPUT_RE: OnceLock<Regex> = OnceLock::new();
    let form_re = FORM_RE.get_or_init(|| Regex::new(r"(?is)<form\b[^>]*>.*?</form>").unwrap());
    let input_re = INPUT_RE.get_or_init(|| Regex::new(r"(?is)<input\b([^>]*)>").unwrap());
    let mut out: IndexMap<String, String> = IndexMap::new();
    for form in form_re.captures_iter(page_html) {
        for tag in input_re.captures_iter(&form[0]) {
            let a = attrs(&tag[1]);
            let name = a
                .get("name")
                .or_else(|| a.get("id"))
                .cloned()
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let kind = a
                .get("type")
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| "text".to_string());
            if (kind == "checkbox" || kind == "radio") && !a.contains_key("checked") {
                continue;
            }
            let value = a.get("value").cloned().unwrap_or_default();
            out.insert(name, html_escape::decode_html_entities(&value).to_string());
        }
    }
    out
}

pub fn inline_state(page_html: &str) -> IndexMap<String, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"sff\.sv\('([^']+)',\s*'([^']*)'\)").unwrap());
    let mut out = IndexMap::new();
    for m in re.captures_iter(page_html) {
        out.insert(m[1].to_string(), m[2].to_string());
    }
    out
}

// ── client ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Session {
    pub tokens: IndexMap<String, String>,
    pub state: IndexMap<String, String>,
    pub user_agent: String,
}

impl Session {
    pub fn payload(
        &self,
        page: &str,
        extra: &[(String, String)],
        ajax: bool,
    ) -> Vec<(String, String)> {
        let mut data = self.tokens.clone();
        let mut state = self.state.clone();
        if !ajax {
            // sessionid is an AJAX-only parameter; the page forms reject it.
            state.shift_remove("sessionid");
        }
        for (k, v) in state {
            if v.chars().count() < 64 {
                data.insert(k, v);
            }
        }
        data.insert("pg".to_string(), page.to_string());
        for (k, v) in extra {
            data.insert(k.clone(), v.clone());
        }
        data.into_iter().collect()
    }
}

pub struct SkywardClient {
    pub base: String,
    pub root: String,
    pub timeout: Duration,
    http: Client,
    pub session: Option<Session>,
    cache: IndexMap<String, String>,
}

impl SkywardClient {
    pub fn new(base: &str) -> Self {
        let base = if base.ends_with('/') {
            base.to_string()
        } else {
            format!("{base}/")
        };
        let root = match base.find("://") {
            Some(pos) => {
                let start = pos + 3;
                match base[start..].find('/') {
                    Some(rel) => base[..start + rel + 1].to_string(),
                    None => base.clone(),
                }
            }
            None => format!("{}/", base.trim_end_matches('/')),
        };
        let timeout = Duration::from_secs(30);
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_STR));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            ),
        );
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
        let http = Client::builder()
            .default_headers(headers)
            .timeout(timeout)
            .cookie_store(true)
            .build()
            .expect("build HTTP client");
        Self {
            base,
            root,
            timeout,
            http,
            session: None,
            cache: IndexMap::new(),
        }
    }

    pub fn url(&self, page: &str) -> String {
        if page.contains("://") {
            return page.to_string();
        }
        if page.starts_with('/') {
            return format!("{}{}", self.root.trim_end_matches('/'), page);
        }
        let last = page.rsplit('/').next().unwrap_or(page);
        format!("{}{}", self.base, last)
    }

    fn get_text(&self, page: &str) -> Result<String, SkywardError> {
        let resp = self
            .http
            .get(self.url(page))
            .send()
            .map_err(|e| SkywardError::Other(e.to_string()))?;
        response_text(resp)
    }

    fn post_form(&self, page: &str, data: &[(String, String)]) -> Result<String, SkywardError> {
        let resp = self
            .http
            .post(self.url(page))
            .form(data)
            .send()
            .map_err(|e| SkywardError::Other(e.to_string()))?;
        response_text(resp)
    }

    // ── login ────────────────────────────────────────────────────────────

    pub fn login(&mut self, creds: &Credentials) -> Result<(), SkywardError> {
        let page = self.get_text(LOGIN_PAGE)?;
        if !is_login_page(&page) {
            return Err(SkywardError::Login(
                "could not find the Skyward login form; wrong --base?".to_string(),
            ));
        }

        let mut data = form_fields(&page);
        data.insert("login".to_string(), creds.username.clone());
        data.insert("password".to_string(), creds.password.clone());
        data.insert("requestAction".to_string(), "eel".to_string());
        data.insert("codeType".to_string(), "tryLogin".to_string());
        data.insert("codeValue".to_string(), "login".to_string());
        data.insert("method".to_string(), "extrainfo".to_string());
        data.insert("CurrentProgram".to_string(), "skyportlogin.w".to_string());
        if !creds.security_code.is_empty() {
            data.insert("securityCode".to_string(), creds.security_code.clone());
        }
        // never bind this machine as trusted
        data.shift_remove("cTrustDevice");
        data.entry("screenWidth".to_string())
            .or_insert_with(|| "1920".to_string());
        data.entry("screenHeight".to_string())
            .or_insert_with(|| "1080".to_string());

        let pairs: Vec<(String, String)> = data.into_iter().collect();
        let body = self.post_form(LOGIN_POST, &pairs)?;
        let tokens = parse_tokens(&body)?;
        let mut state: IndexMap<String, String> = inline_state(&body)
            .into_iter()
            .filter(|(k, _)| {
                matches!(
                    k.as_str(),
                    "enc" | "encses" | "dwd" | "nameid" | "sessionid"
                )
            })
            .collect();
        if let Some(sid) = token_session_id(&tokens) {
            state.insert("sessionid".to_string(), sid);
        }
        // The reply itself carries fresh enc/encses; prefer it over the form's.
        for k in ["enc", "encses"] {
            if let Some(v) = tokens.get(k) {
                if !v.is_empty() {
                    state.insert(k.to_string(), v.clone());
                }
            }
        }
        self.session = Some(Session {
            tokens,
            state,
            user_agent: USER_AGENT_STR.to_string(),
        });
        self.cache.clear();
        Ok(())
    }

    // ── pages ────────────────────────────────────────────────────────────

    /// POST a page and return its HTML, keeping the inline state current.
    pub fn fetch(
        &mut self,
        page: &str,
        data: &[(String, String)],
        refresh: bool,
    ) -> Result<String, SkywardError> {
        if self.session.is_none() {
            return Err(SkywardError::Login("not logged in".to_string()));
        }
        let mut sorted = data.to_vec();
        sorted.sort();
        let key = format!("{page}|{sorted:?}");
        if !refresh {
            if let Some(v) = self.cache.get(&key) {
                return Ok(v.clone());
            }
        }
        let payload = {
            let session = self.session.as_ref().unwrap();
            session.payload(page, data, page.starts_with("httploader"))
        };
        let body = self.post_form(page, &payload)?;
        if is_login_page(&body) {
            return Err(SkywardError::SessionExpired(
                "Skyward returned the login page; the session ended mid-run".to_string(),
            ));
        }
        if body.contains("Unable to run web object file") || body.contains("<BR>Unable to") {
            return Err(SkywardError::Other(format!(
                "Skyward rejected the request for {page}"
            )));
        }
        let st = inline_state(&body);
        if let Some(session) = self.session.as_mut() {
            for k in ["sessionid", "encses", "enc"] {
                if let Some(v) = st.get(k) {
                    session.state.insert(k.to_string(), v.clone());
                }
            }
        }
        self.cache.insert(key, body.clone());
        Ok(body)
    }

    pub fn gradebook(&mut self, refresh: bool) -> Result<String, SkywardError> {
        self.fetch(GRADEBOOK, &[], refresh)
    }

    pub fn schedule(&mut self, refresh: bool) -> Result<String, SkywardError> {
        self.fetch(SCHEDULE, &[], refresh)
    }

    pub fn attendance(&mut self, refresh: bool) -> Result<String, SkywardError> {
        self.fetch(ATTENDANCE, &[], refresh)
    }

    pub fn home(&mut self, refresh: bool) -> Result<String, SkywardError> {
        self.fetch(HOME, &[], refresh)
    }

    /// POST an in-page dialog action to the gradebook page itself.
    ///
    /// This endpoint (`sfgradebook001.w` with `action` + `fromHttp=yes`) is
    /// distinct from the AJAX dialogs served by `httploader.p`; use
    /// [`SkywardClient::ajax`] for those (for example GPA / class rank).
    pub fn dialog(
        &mut self,
        action: &str,
        fields: &[(String, String)],
    ) -> Result<String, SkywardError> {
        let mut extra: Vec<(String, String)> = vec![
            ("action".to_string(), action.to_string()),
            ("fromHttp".to_string(), "yes".to_string()),
        ];
        extra.extend_from_slice(fields);
        self.fetch(GRADEBOOK, &extra, false)
    }

    /// Skyward's own AJAX call: POST httploader.p?file=<page>.
    ///
    /// This is what sff.request() does in the browser; dialogs (GPA, class
    /// rank, assignment details) only answer here. Needs `sessionid` from
    /// the page state, which the login reply and inline state provide.
    pub fn ajax(
        &mut self,
        page: &str,
        fields: &[(String, String)],
    ) -> Result<String, SkywardError> {
        let mut extra: Vec<(String, String)> = vec![
            ("ishttp".to_string(), "true".to_string()),
            ("requestId".to_string(), (self.cache.len() + 1).to_string()),
        ];
        extra.extend_from_slice(fields);
        self.fetch(&format!("httploader.p?file={page}"), &extra, false)
    }

    pub fn gpa(&mut self) -> Result<parse::Gpa, SkywardError> {
        let st = parse::parse_student(&self.gradebook(false)?);
        let html = self.ajax(
            GRADEBOOK_DIALOG,
            &[
                ("action".to_string(), "viewGPARank".to_string()),
                ("stuId".to_string(), st.student_id),
                ("entityId".to_string(), st.entity_id),
            ],
        )?;
        Ok(parse::parse_gpa(&html))
    }
}

fn response_text(resp: reqwest::blocking::Response) -> Result<String, SkywardError> {
    let status = resp.status();
    if !status.is_success() {
        return Err(SkywardError::Other(format!("HTTP {}", status)));
    }
    resp.text().map_err(|e| SkywardError::Other(e.to_string()))
}

// ── token parsing ────────────────────────────────────────────────────────

/// Turn the skyporthttp.w reply into a field map for subsequent pages.
///
/// Success looks like '<li>dwd^webrecid^...^enc^encses^...</li>'; failure is
/// '<li>Invalid login or password.</li>'. Unless it has >= 8 carets it's an
/// error message we surface verbatim.
pub fn parse_tokens(response_text: &str) -> Result<IndexMap<String, String>, SkywardError> {
    static TAGS_RE: OnceLock<Regex> = OnceLock::new();
    static MFA_RE: OnceLock<Regex> = OnceLock::new();
    let tags_re = TAGS_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let mfa_re = MFA_RE.get_or_init(|| Regex::new(r"(?i)security|code|mfa|factor").unwrap());
    let stripped = tags_re.replace_all(response_text, "");
    let body = html_escape::decode_html_entities(&stripped)
        .trim()
        .to_string();
    let parts: Vec<&str> = body.split('^').collect();
    if parts.len() < 8 {
        let msg = if body.trim().is_empty() {
            "login failed".to_string()
        } else {
            body.trim().to_string()
        };
        if mfa_re.is_match(&msg) {
            return Err(SkywardError::Login(format!("{msg} (try --security-code)")));
        }
        return Err(SkywardError::Login(msg));
    }
    let mut tokens: IndexMap<String, String> = IndexMap::new();
    for (i, name) in TOKEN_NAMES.iter().enumerate() {
        if i < parts.len() && !parts[i].is_empty() {
            tokens.insert((*name).to_string(), parts[i].to_string());
        }
    }
    tokens
        .entry("homepage".to_string())
        .or_insert_with(|| HOME.to_string());
    Ok(tokens)
}

/// sessionid the framework sends on AJAX calls (webrecid + wfaaclrecid).
///
/// Returns `None` when either token is missing, so callers do not send an
/// empty session id to `httploader.p` by accident.
pub fn token_session_id(tokens: &IndexMap<String, String>) -> Option<String> {
    match (tokens.get("webrecid"), tokens.get("wfaaclrecid")) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => Some(format!("{a}{b}")),
        _ => None,
    }
}

/// Skyward quotes attributes with single quotes; match both.
pub fn is_login_page(body: &str) -> bool {
    static PW_RE: OnceLock<Regex> = OnceLock::new();
    static FORM_RE: OnceLock<Regex> = OnceLock::new();
    let pw_re = PW_RE.get_or_init(|| Regex::new(r#"id=['"]password['"]"#).unwrap());
    let form_re = FORM_RE.get_or_init(|| Regex::new(r#"id=['"]detailform['"]"#).unwrap());
    pw_re.is_match(body) && form_re.is_match(body)
}

// ── credentials ──────────────────────────────────────────────────────────

pub fn config_path() -> PathBuf {
    let base = env::var("SKYWARD_CONFIG_DIR")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join(".config").join("skyward")
        });
    base.join("config")
}

/// Read ~/.config/skyward/config (KEY=value lines, # comments).
pub fn load_config() -> IndexMap<String, String> {
    let path = env::var("SKYWARD_CONFIG")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(config_path);
    let mut out = IndexMap::new();
    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return out,
    };
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || !line.contains('=') {
            continue;
        }
        let (k, v) = line.split_once('=').unwrap();
        let value = v.trim().trim_matches('"').trim_matches('\'').to_string();
        out.insert(k.trim().to_lowercase(), value);
    }
    out
}

/// CLI flag > SKYWARD_BASE > config `base=` > placeholder.
pub fn resolve_base(base: Option<&str>) -> String {
    let cfg = load_config();
    let value = base
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env::var("SKYWARD_BASE").ok().filter(|s| !s.is_empty()))
        .or_else(|| cfg.get("base").cloned().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| DEFAULT_BASE.to_string());
    value.trim().to_string()
}

/// CLI flag > environment > config file > prompt.
///
/// SKYWARD_USER, SKYWARD_PASS, SKYWARD_SECURITY_CODE also work, which keeps
/// secrets out of shell history when you'd rather export them.
pub fn resolve_credentials(
    username: Option<&str>,
    password: Option<&str>,
    security_code: Option<&str>,
    prompt: bool,
) -> Result<Credentials, SkywardError> {
    let cfg = load_config();
    let user_raw = username
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env::var("SKYWARD_USER").ok().filter(|s| !s.is_empty()))
        .or_else(|| cfg.get("username").cloned().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let mut user = user_raw.trim().to_string();
    let mut pw = password
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env::var("SKYWARD_PASS").ok().filter(|s| !s.is_empty()))
        .or_else(|| cfg.get("password").cloned().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let code = security_code
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            env::var("SKYWARD_SECURITY_CODE")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .or_else(|| cfg.get("security_code").cloned().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    if prompt && user.is_empty() {
        use std::io::{self, Write};
        print!("Skyward username: ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
        user = line.trim().to_string();
    }
    if prompt && pw.is_empty() {
        pw = rpassword::prompt_password("Skyward password: ").unwrap_or_default();
    }
    if user.is_empty() || pw.is_empty() {
        return Err(SkywardError::Login(format!(
            "no credentials: pass --user/--password, set SKYWARD_USER/SKYWARD_PASS, or write {} with username=/password= lines",
            config_path().display()
        )));
    }
    Ok(Credentials {
        username: user,
        password: pw,
        security_code: code,
    })
}
