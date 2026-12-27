//! Your own server's dashboard (#139, #140): Desktop's pass signs the owner in once, on this PC only, and only on a
//! server Desktop owns; the server serves the dashboard's pages itself.
use std::net::SocketAddr;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use yo3_server::{Config, Running, admin::Live, api::{self, Op}, logins};

struct Own { live: Running, admin: Live, data: std::path::PathBuf }
struct Answer { status: u16, headers: String, text: String }
impl Answer {
    fn json(&self) -> Value { serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("{}", self.text)) }
    fn code(&self) -> String { self.json()["code"].as_str().unwrap_or_default().to_owned() }
    fn cookie(&self) -> String {
        self.headers.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie")).map(|(_, v)| v.trim().split(';').next().unwrap().to_owned())).unwrap()
    }
}

async fn start(name: &str, change: impl FnOnce(&mut Config)) -> Own {
    logins::use_fast_hashing();
    let dir = std::env::temp_dir().join(format!("yo3-owner-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pages/assets")).unwrap();
    std::fs::write(dir.join("pages/index.html"), "<app>").unwrap();
    std::fs::write(dir.join("pages/assets/app-1.js"), "js").unwrap();
    let mut cfg = Config::ephemeral(dir.clone());
    cfg.dashboard_port = Some(0);
    cfg.dashboard_files = Some(dir.join("pages"));
    cfg.owned = true;
    cfg.game_dir = dir.join("no-game-files-needed");
    change(&mut cfg);
    let data = cfg.data_dir.clone().unwrap();
    let live = yo3_server::start(cfg).await.unwrap();
    Own { live, admin: yo3_server::admin::running(&data).unwrap(), data }
}

impl Own {
    async fn op(&self, op: Op) -> Result<Value, String> {
        let admin = self.admin.clone();
        tokio::task::spawn_blocking(move || api::call(&admin, &op)).await.unwrap()
    }
    async fn pass(&self) -> String { self.op(Op::OwnerPass).await.unwrap()["pass"].as_str().unwrap().to_owned() }
    fn at(&self) -> SocketAddr { self.live.dashboard.unwrap() }
    async fn call(&self, method: &str, path: &str, body: Value, extra: &str) -> Answer { ask(self.at(), &format!("127.0.0.1:{}", self.at().port()), method, path, body, extra).await }
    async fn sign_in(&self, pass: &str) -> Answer { self.call("POST", "/panel/api/v1/sign-in/owner", json!({ "pass": pass }), "").await }
}

async fn ask(at: SocketAddr, host: &str, method: &str, path: &str, body: Value, extra: &str) -> Answer {
    let mut stream = tokio::net::TcpStream::connect(at).await.unwrap();
    let body = if method == "GET" { String::new() } else { body.to_string() };
    stream.write_all(format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nIdempotency-Key: {}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        logins::new_token(), body.len()).as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let (head, text) = answer.split_once("\r\n\r\n").unwrap();
    Answer { status: head.split_whitespace().nth(1).unwrap().parse().unwrap(), headers: head.into(), text: text.into() }
}

#[tokio::test]
async fn the_owners_pass_signs_in_once_and_runs_the_server_without_a_password_or_authenticator() {
    let own = start("pass", |_| {}).await;
    let out = own.call("GET", "/panel/api/v1/session", json!(null), "").await;
    assert_eq!((out.status, out.code().as_str()), (401, "owner_pass_required"), "says where to open it from");
    let given = own.op(Op::OwnerPass).await.unwrap();
    assert_eq!(given["port"], own.at().port());
    let pass = given["pass"].as_str().unwrap();
    let signed = own.sign_in(pass).await;
    assert_eq!(signed.status, 200, "{}", signed.text);
    let session = signed.json();
    assert_eq!((&session["owner"], &session["role"], &session["mfa_required"], &session["limited"]), (&json!(true), &json!("admin"), &json!(false), &json!(false)));
    for flag in ["HttpOnly", "SameSite=Strict", "Path=/panel"] { assert!(signed.headers.contains(flag), "{}", signed.headers) }
    let again = own.sign_in(pass).await;
    assert_eq!((again.status, again.code().as_str()), (401, "owner_pass_required"), "a pass is good once");
    assert!(!again.headers.to_ascii_lowercase().contains("set-cookie"));
    assert_eq!(own.sign_in(&"0".repeat(64)).await.status, 401);

    let cookie = format!("Cookie: {}\r\n", signed.cookie());
    for path in ["session", "accounts", "settings", "server", "audit", "backups", "invites", "provider"] {
        let read = own.call("GET", &format!("/panel/api/v1/{path}"), json!(null), &cookie).await;
        assert_eq!(read.status, 200, "{path}: {}", read.text);
    }
    // A change still needs the page's own token, and the audit log names the owner.
    let csrf = format!("{cookie}X-CSRF-Token: {}\r\n", session["csrf_token"].as_str().unwrap());
    let invite = json!({ "uses": 1, "days": 7 });
    assert_eq!(own.call("POST", "/panel/api/v1/invites", invite.clone(), &cookie).await.code(), "csrf_invalid");
    let made = own.call("POST", "/panel/api/v1/invites", invite, &csrf).await;
    assert_eq!(made.status, 200, "{}", made.text);
    // What asks staff for a recent code (a backup's download) doesn't ask the owner, who has none.
    let kept = own.call("POST", "/panel/api/v1/backups", json!({}), &csrf).await;
    assert_eq!(kept.status, 200, "{}", kept.text);
    let audit = own.call("GET", "/panel/api/v1/audit?limit=50", json!(null), &cookie).await.text;
    assert!(audit.contains("\"Owner\"") && audit.contains("owner-pass") && !audit.contains(pass), "{audit}");
    // The owner's session is no staff session elsewhere: the local management port doesn't know it.
    assert_eq!(ask(own.live.http, "localhost", "GET", "/panel/api/v1/accounts", json!(null), &cookie).await.status, 404);
    // There is no staff account to protect with an authenticator, or to sign out elsewhere.
    for path in ["mfa/enrollment", "mfa/step-up", "mfa/recovery-codes", "sign-out-everywhere"] {
        assert_eq!(own.call("POST", &format!("/panel/api/v1/{path}"), json!({}), &csrf).await.code(), "forbidden", "{path}");
    }
    // Signing out ends it.
    assert_eq!(own.call("POST", "/panel/api/v1/sign-out", json!(null), &csrf).await.status, 200);
    assert_eq!(own.call("GET", "/panel/api/v1/session", json!(null), &cookie).await.status, 401);
    // Nothing of it is kept for the next start.
    let another = own.sign_in(&own.pass().await).await.cookie();
    let data = own.data.clone();
    let digest = logins::digest(another.split_once('=').unwrap().1);
    assert!(!yo3_server::store::read(&data.join("staff_sessions.json")).ok().flatten().is_some_and(|kept| kept.to_string().contains(&digest)));
}

#[tokio::test]
async fn only_a_server_desktop_owns_gives_or_takes_a_pass() {
    let hosted = start("hosted", |cfg| cfg.owned = false).await;
    assert!(hosted.op(Op::OwnerPass).await.is_err());
    let tried = hosted.sign_in(&"a".repeat(64)).await;
    assert_eq!((tried.status, tried.code().as_str()), (404, "not_found"));
    assert_eq!(hosted.call("GET", "/panel/api/v1/session", json!(null), "").await.code(), "unauthenticated", "staff sign in as before");
    // Without the pages there is nothing to open.
    let bare = start("bare", |cfg| cfg.dashboard_files = None).await;
    assert!(bare.op(Op::OwnerPass).await.is_err());
    // A folder that is no build costs the pages, not the server.
    let broken = start("broken", |cfg| cfg.dashboard_files = Some("/nonexistent/pages".into())).await;
    assert!(broken.op(Op::OwnerPass).await.is_err());
    assert!(broken.op(Op::Status).await.is_ok());
}

#[tokio::test]
async fn friends_and_other_sites_cant_reach_it() {
    // Open to friends: the game listens on the network, the dashboard never does.
    let open = start("open", |cfg| cfg.bind = "0.0.0.0".parse().unwrap()).await;
    assert!(open.live.auth.ip().is_unspecified() && open.at().ip().is_loopback());
    let pass = open.pass().await;
    // A name pointed at this PC (DNS rebinding) and another site's page are refused, and don't use the pass up.
    let body = json!({ "pass": pass });
    assert_eq!(ask(open.at(), "evil.example", "POST", "/panel/api/v1/sign-in/owner", body.clone(), "").await.status, 403);
    assert_eq!(ask(open.at(), "evil.example", "GET", "/", json!(null), "").await.status, 404);
    assert_eq!(open.call("POST", "/panel/api/v1/sign-in/owner", body, "Sec-Fetch-Site: cross-site\r\n").await.code(), "invalid_origin");
    assert_eq!(open.sign_in(&pass).await.status, 200);
}

#[tokio::test]
async fn the_server_serves_the_dashboards_pages_beside_the_api() {
    let own = start("pages", |_| {}).await;
    for page in ["/", "/accounts/7", "/settings"] {
        let got = own.call("GET", page, json!(null), "").await;
        assert_eq!((got.status, got.text.as_str()), (200, "<app>"), "{page}");
        assert!(got.headers.to_ascii_lowercase().contains("content-security-policy: default-src 'none'; script-src 'self'"));
    }
    assert_eq!(own.call("GET", "/assets/app-1.js", json!(null), "").await.text, "js");
    for path in ["/assets/gone.js", "/panel/", "/panel/backups", "/api/admin/v1/status", "/panel/api/v1/restore"] {
        assert_eq!(own.call("GET", path, json!(null), "").await.code(), "not_found", "{path}");
    }
}
