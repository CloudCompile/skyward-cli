//! Client tests: login protocol, session handling and config resolution.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::env_lock;
use common::fake_skyward::{FakeSkyward, PASSWORD, TOKENS, USER};
use indexmap::IndexMap;
use skyward::client as sky;

fn sid() -> String {
    format!("{}{}", TOKENS[1], TOKENS[2])
}

fn temp_path(tag: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("skyward-test-{}-{tag}-{n}", std::process::id()))
}

fn clear_credential_env() {
    std::env::remove_var("SKYWARD_USER");
    std::env::remove_var("SKYWARD_PASS");
    std::env::remove_var("SKYWARD_SECURITY_CODE");
    std::env::remove_var("SKYWARD_BASE");
    std::env::remove_var("SKYWARD_CONFIG_DIR");
}

#[test]
fn test_login_posts_tokens_to_skyporthttp() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    c.login(&sky::Credentials::new(USER, PASSWORD)).unwrap();
    let login_posts: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.1.ends_with("skyporthttp.w"))
        .collect();
    assert_eq!(login_posts.len(), 1);
    let form = &login_posts[0].2;
    // fields the real portal requires to accept a POST as a login attempt
    assert_eq!(form["requestAction"][0], "eel");
    assert_eq!(form["codeType"][0], "tryLogin");
    assert_eq!(form["hAnon"][0], "aN0nT0k3n");
    assert!(
        !form.contains_key("cTrustDevice"),
        "never trust the device silently"
    );
    let session = c.session.as_ref().unwrap();
    assert_eq!(session.tokens["nameid"], "111111");
    assert_eq!(session.state["sessionid"], sid());
}

#[test]
fn test_wrong_password_raises_with_portal_message() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    let err = c.login(&sky::Credentials::new(USER, "nope")).unwrap_err();
    assert!(
        matches!(err, sky::SkywardError::Login(ref m) if m.contains("Invalid login or password")),
        "unexpected error: {err:?}"
    );
}

#[test]
fn test_security_code_prompt_is_detected() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    let err = c
        .login(&sky::Credentials::new(USER, PASSWORD).with_security_code("MFA"))
        .unwrap_err();
    assert!(matches!(err, sky::SkywardError::Login(_)));
    assert!(err.to_string().to_lowercase().contains("security code"));
}

#[test]
fn test_session_expiry_is_detected() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    c.login(&sky::Credentials::new(USER, PASSWORD)).unwrap();
    fake.set_logged_in(false); // portal forgets us mid-run
    let err = c.fetch("sfgradebook001.w", &[], true).unwrap_err();
    assert!(matches!(err, sky::SkywardError::SessionExpired(_)));
}

#[test]
fn test_fetch_before_login_raises() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    let err = c.fetch("sfgradebook001.w", &[], false).unwrap_err();
    assert!(matches!(err, sky::SkywardError::Login(_)));
}

#[test]
fn test_fetch_round_trips_state_and_caches() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    c.login(&sky::Credentials::new(USER, PASSWORD)).unwrap();
    let a = c.gradebook(false).unwrap();
    let b = c.gradebook(false).unwrap();
    assert_eq!(a, b, "second call should come from cache");
    let posts: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.1.ends_with("sfgradebook001.w"))
        .collect();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].2["pg"], vec!["sfgradebook001.w".to_string()]);
    assert_eq!(posts[0].2["dwd"], vec!["1001".to_string()]);
    assert!(
        !posts[0].2.contains_key("sessionid"),
        "forms reject the AJAX-only sessionid"
    );
}

#[test]
fn test_ajax_sends_sessionid_and_can_fetch_gpa() {
    let fake = FakeSkyward::start();
    let mut c = sky::SkywardClient::new(&fake.base());
    c.login(&sky::Credentials::new(USER, PASSWORD)).unwrap();
    let gpa = c.gpa().unwrap();
    assert_eq!(gpa.unweighted(), Some(3.75));
    assert_eq!(gpa.rank(), "42 of 310");
    let ajax: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.1.contains("httploader.p"))
        .collect();
    assert!(!ajax.is_empty(), "gpa should go through httploader.p");
    let last = ajax.last().unwrap();
    assert_eq!(last.2["sessionid"], vec![sid()]);
    assert_eq!(last.2["ishttp"], vec!["true".to_string()]);
}

#[test]
fn test_parse_tokens_success_and_failure() {
    let tok = sky::parse_tokens("<li>1^2^3^4^5^u^2^sfhome01.w^false^no ^no^no^^enc^ses^lhi</li>")
        .unwrap();
    assert_eq!(tok["nameid"], "5");
    assert_eq!(tok["enc"], "enc");
    assert_eq!(tok["encses"], "ses");
    assert_eq!(tok["duserid"], "u");
    assert!(matches!(
        sky::parse_tokens("<li>Invalid login or password.</li>"),
        Err(sky::SkywardError::Login(_))
    ));
    assert!(matches!(
        sky::parse_tokens(""),
        Err(sky::SkywardError::Login(_))
    ));
}

#[test]
fn test_token_session_id() {
    let tokens: IndexMap<String, String> = [
        ("webrecid".to_string(), "a".to_string()),
        ("wfaaclrecid".to_string(), "b".to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(sky::token_session_id(&tokens), Some("ab".to_string()));
    assert_eq!(sky::token_session_id(&IndexMap::new()), None);
}

#[test]
fn test_resolve_credentials_precedence() {
    let _guard = env_lock();
    clear_credential_env();
    let cfg = temp_path("creds");
    fs::write(
        &cfg,
        "username=fromfile\npassword=filepw\n# comment\nsecurity_code=99\n",
    )
    .unwrap();
    std::env::set_var("SKYWARD_CONFIG", &cfg);
    let creds = sky::resolve_credentials(None, None, None, false).unwrap();
    assert_eq!(
        (
            creds.username.as_str(),
            creds.password.as_str(),
            creds.security_code.as_str()
        ),
        ("fromfile", "filepw", "99")
    );

    std::env::set_var("SKYWARD_USER", "fromenv");
    assert_eq!(
        sky::resolve_credentials(Some("flaguser"), None, None, false)
            .unwrap()
            .username,
        "flaguser"
    );
    assert_eq!(
        sky::resolve_credentials(None, None, None, false)
            .unwrap()
            .username,
        "fromenv"
    );
    assert_eq!(
        sky::resolve_credentials(None, None, None, false)
            .unwrap()
            .password,
        "filepw"
    );
    std::env::remove_var("SKYWARD_USER");
    std::env::remove_var("SKYWARD_CONFIG");
    let _ = fs::remove_file(&cfg);
}

#[test]
fn test_resolve_base_precedence() {
    let _guard = env_lock();
    clear_credential_env();
    let cfg = temp_path("base");
    fs::write(
        &cfg,
        "username=u\nbase=https://fromconfig.example/Sky/web/\n",
    )
    .unwrap();
    std::env::set_var("SKYWARD_CONFIG", &cfg);
    assert_eq!(
        sky::resolve_base(None),
        "https://fromconfig.example/Sky/web/"
    );
    assert_eq!(
        sky::resolve_base(Some("https://flag.example/Sky/web/")),
        "https://flag.example/Sky/web/"
    );
    std::env::remove_var("SKYWARD_CONFIG");
    let _ = fs::remove_file(&cfg);
}

#[test]
fn test_resolve_base_falls_back_to_placeholder() {
    let _guard = env_lock();
    clear_credential_env();
    let missing = temp_path("missing-base");
    std::env::set_var("SKYWARD_CONFIG", &missing);
    assert_eq!(sky::resolve_base(None), sky::DEFAULT_BASE);
    assert!(sky::DEFAULT_BASE.contains("example.org"));
    std::env::remove_var("SKYWARD_CONFIG");
}

#[test]
fn test_resolve_credentials_missing() {
    let _guard = env_lock();
    clear_credential_env();
    let missing = temp_path("missing-creds");
    std::env::set_var("SKYWARD_CONFIG", &missing);
    let err = sky::resolve_credentials(None, None, None, false).unwrap_err();
    assert!(matches!(err, sky::SkywardError::Login(_)));
    assert!(err.to_string().contains("no credentials"));
    std::env::remove_var("SKYWARD_CONFIG");
}

#[test]
fn test_base_url_normalisation() {
    let c = sky::SkywardClient::new("https://h.example/Sky/web");
    assert_eq!(c.base, "https://h.example/Sky/web/");
    assert_eq!(c.url("seplog01.w"), "https://h.example/Sky/web/seplog01.w");
    assert_eq!(c.url("/Sky/web/x.w"), "https://h.example/Sky/web/x.w");
}
