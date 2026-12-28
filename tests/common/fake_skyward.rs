//! A tiny fake Skyward, reproducing the real portal's protocol.
//!
//! Matches what the real portal does (Nov 2026):
//!
//!   GET  /Sky/web/seplog01.w   login form (detailform) with hidden state
//!   POST /Sky/web/skyporthttp.w  the login form itself posts here
//!                                (requestAction=eel&codeType=tryLogin&...)
//!                                -> "<li>dwd^webrecid^wfaaclrecid^...^enc^encses^...</li>"
//!   POST /Sky/web/<page>.w     any page, with those tokens as form fields and pg=<page>
//!   POST /Sky/web/httploader.p?file=<page>   AJAX calls; requires sessionid
//!
//! The rendered school data lives in common::pages so tests can assert on it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::pages;

pub const USER: &str = "1234567";
pub const PASSWORD: &str = "correct horse";
pub const TOKENS: [&str; 15] = [
    "1001",
    "2000001",
    "30000001",
    "40000001",
    "111111",
    USER,
    "2",
    "sfhome01.w",
    "false",
    "no ",
    "no",
    "no",
    "",
    "EnCaBcDxYzWqRsTu",
    "SeSsIoNkEyAbCdEf",
];

pub type Form = HashMap<String, Vec<String>>;
pub type RecordedRequest = (String, String, Form);

struct State {
    requests: Mutex<Vec<RecordedRequest>>,
    logged_in: AtomicBool,
    pages_served: Mutex<Vec<String>>,
}

pub struct FakeSkyward {
    state: Arc<State>,
    base: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn first<'a>(form: &'a Form, key: &str) -> Option<&'a str> {
    form.get(key).and_then(|v| v.first()).map(String::as_str)
}

fn query_first(query: &Form, key: &str) -> String {
    first(query, key).unwrap_or("").to_string()
}

fn handle_request(state: &State, method: &str, path: &str, form: &Form) -> (u16, String) {
    state
        .requests
        .lock()
        .unwrap()
        .push((method.to_string(), path.to_string(), form.clone()));
    let (path_only, query_str) = match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    };
    let page = path_only.rsplit('/').next().unwrap_or(path_only);
    let query = parse_qs(query_str);
    if method == "GET" && page == "seplog01.w" {
        return (200, pages::login_page());
    }
    if method == "POST" && page == "skyporthttp.w" {
        let user = first(form, "login").unwrap_or("");
        let pw = first(form, "password").unwrap_or("");
        if !form.contains_key("hAnon") {
            return (200, "<li>Invalid login or password.</li>".to_string());
        }
        if user != USER || pw != PASSWORD {
            return (200, "<li>Invalid login or password.</li>".to_string());
        }
        if first(form, "securityCode") == Some("MFA") {
            return (200, "<li>Please enter the security code.</li>".to_string());
        }
        state.logged_in.store(true, Ordering::SeqCst);
        return (200, format!("<li>{}</li>", TOKENS.join("^")));
    }
    if !state.logged_in.load(Ordering::SeqCst) || first(form, "nameid") != Some("111111") {
        return (200, pages::login_page());
    }
    if page == "httploader.p" {
        let target = query_first(&query, "file");
        if !form.contains_key("sessionid") {
            return (200, pages::ajax_error("Session is invalid"));
        }
        let action = first(form, "action").unwrap_or("");
        if target == "sfgradebook002.w" && action == "viewGPARank" {
            state.pages_served.lock().unwrap().push("gpa".to_string());
            return (200, pages::gpa_dialog());
        }
        return (200, pages::ajax_error("Unknown request"));
    }
    let body = match page {
        "sfgradebook001.w" => Some(pages::gradebook()),
        "sfschedule001.w" => Some(pages::schedule()),
        "sfattendance001.w" => Some(pages::attendance()),
        "sfhome01.w" => Some(pages::home()),
        _ => None,
    };
    match body {
        Some(body) => {
            state.pages_served.lock().unwrap().push(page.to_string());
            (200, body)
        }
        None => (404, "<html><body>not found</body></html>".to_string()),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_qs(raw: &str) -> Form {
    let mut form: Form = HashMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        form.entry(percent_decode(k))
            .or_default()
            .push(percent_decode(v));
    }
    form
}

fn handle_connection(stream: TcpStream, state: Arc<State>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].to_string();
    let path = parts[1].to_string();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            content_length = rest.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length];
    let mut read = 0;
    while read < content_length {
        match reader.read(&mut body[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => break,
        }
    }
    body.truncate(read);
    let raw = String::from_utf8_lossy(&body).to_string();
    let form = parse_qs(&raw);
    let (code, resp_body) = handle_request(&state, &method, &path, &form);
    let reason = if code == 200 { "OK" } else { "Not Found" };
    let response = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        resp_body.len(),
        resp_body
    );
    let mut writer = stream;
    let _ = writer.write_all(response.as_bytes());
    let _ = writer.flush();
}

impl FakeSkyward {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake skyward");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let addr: SocketAddr = listener.local_addr().expect("local addr");
        let state = Arc::new(State {
            requests: Mutex::new(Vec::new()),
            logged_in: AtomicBool::new(false),
            pages_served: Mutex::new(Vec::new()),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let state_clone = state.clone();
        let stop_clone = stop.clone();
        let thread = thread::spawn(move || {
            while !stop_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = state_clone.clone();
                        thread::spawn(move || handle_connection(stream, st));
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            state,
            base: format!("http://127.0.0.1:{}/Sky/web/", addr.port()),
            stop,
            thread: Some(thread),
        }
    }

    pub fn base(&self) -> String {
        self.base.clone()
    }

    pub fn logged_in(&self) -> bool {
        self.state.logged_in.load(Ordering::SeqCst)
    }

    pub fn set_logged_in(&self, value: bool) {
        self.state.logged_in.store(value, Ordering::SeqCst);
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state.requests.lock().unwrap().clone()
    }

    pub fn pages_served(&self) -> Vec<String> {
        self.state.pages_served.lock().unwrap().clone()
    }
}

impl Drop for FakeSkyward {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
