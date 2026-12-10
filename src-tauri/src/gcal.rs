//! Google Calendar 연동 (설치형 앱 OAuth: 루프백 + PKCE).
//! https://developers.google.com/identity/protocols/oauth2/native-app
//! Events API: https://developers.google.com/calendar/api/v3/reference/events
//!
//! 비밀값은 저장소에 없다. Google Cloud Console 에서 받은 "데스크톱 앱" client_secret.json 을
//! 실행 파일 옆(포터블) 또는 %APPDATA%\desktop-calendar\ 에 두면 된다.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events";
const API: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";

#[derive(Deserialize)]
struct Secret {
    installed: Client,
}
#[derive(Deserialize)]
struct Client {
    client_id: String,
    client_secret: String,
}
#[derive(Serialize, Deserialize, Default)]
struct Token {
    access_token: String,
    refresh_token: String,
    expires_at: u64,
}
#[derive(Serialize)]
pub struct Ev {
    pub id: String,
    pub summary: String,
    pub date: String,
    pub done: bool,
}

fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        v.push(d);
    }
    if let Ok(a) = std::env::var("APPDATA") {
        v.push(PathBuf::from(a).join("desktop-calendar"));
    }
    v
}
fn find(name: &str) -> Option<PathBuf> {
    dirs().into_iter().map(|d| d.join(name)).find(|p| p.exists())
}
fn client() -> Result<Client, String> {
    let p = find("client_secret.json").ok_or("client_secret.json 이 없습니다 (README 참고)")?;
    let s: Secret = serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(s.installed)
}
fn token_path() -> PathBuf {
    // client_secret.json 이 있는 곳에 토큰도 둔다(포터블이면 USB 안에 함께).
    find("client_secret.json")
        .and_then(|p| p.parent().map(|d| d.join("token.json")))
        .unwrap_or_else(|| dirs()[0].join("token.json"))
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}
fn rand_b64(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn logged_in() -> bool {
    token_path().exists()
}

pub async fn login() -> Result<(), String> {
    let c = client()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let verifier = rand_b64(48);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = rand_b64(16);
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        urlencoding::encode(&c.client_id), urlencoding::encode(&redirect), urlencoding::encode(SCOPE), challenge, state
    );
    open::that(&url).map_err(|e| e.to_string())?;

    let (mut sock, _) = tokio::time::timeout(std::time::Duration::from_secs(300), listener.accept())
        .await
        .map_err(|_| "로그인 시간 초과")?
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 8192];
    let n = sock.read(&mut buf).await.map_err(|e| e.to_string())?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let query = req.split_whitespace().nth(1).and_then(|p| p.split_once('?')).map(|(_, q)| q).unwrap_or("");
    let get = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).map(|v| urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_default());
    let body = "<meta charset=utf-8><h2>로그인 완료. 이 탭은 닫아도 됩니다.</h2>";
    let _ = sock
        .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).as_bytes())
        .await;
    if get("state").as_deref() != Some(state.as_str()) {
        return Err("state 불일치".into());
    }
    let code = get("code").ok_or("code 없음")?;
    let v: Value = reqwest::Client::new()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", code.as_str()),
            ("client_id", &c.client_id),
            ("client_secret", &c.client_secret),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
            ("code_verifier", &verifier),
        ])
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    let t = Token {
        access_token: v["access_token"].as_str().ok_or(format!("토큰 오류: {v}"))?.into(),
        refresh_token: v["refresh_token"].as_str().unwrap_or_default().into(),
        expires_at: now() + v["expires_in"].as_u64().unwrap_or(3600) - 60,
    };
    std::fs::create_dir_all(token_path().parent().unwrap()).ok();
    std::fs::write(token_path(), serde_json::to_string(&t).unwrap()).map_err(|e| e.to_string())
}

async fn access_token() -> Result<String, String> {
    let mut t: Token = serde_json::from_str(&std::fs::read_to_string(token_path()).map_err(|_| "로그인 필요")?).map_err(|e| e.to_string())?;
    if now() < t.expires_at {
        return Ok(t.access_token);
    }
    let c = client()?;
    let v: Value = reqwest::Client::new()
        .post("https://oauth2.googleapis.com/token")
        .form(&[("client_id", c.client_id.as_str()), ("client_secret", &c.client_secret), ("refresh_token", &t.refresh_token), ("grant_type", "refresh_token")])
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    t.access_token = v["access_token"].as_str().ok_or(format!("갱신 실패: {v}"))?.into();
    t.expires_at = now() + v["expires_in"].as_u64().unwrap_or(3600) - 60;
    std::fs::write(token_path(), serde_json::to_string(&t).unwrap()).ok();
    Ok(t.access_token)
}

fn to_ev(e: &Value) -> Ev {
    let start = &e["start"];
    let date = start["date"].as_str().or(start["dateTime"].as_str()).unwrap_or("").chars().take(10).collect();
    // 완료 표시는 일정의 숨은 메모 칸(extendedProperties.private)에 저장한다.
    // https://developers.google.com/calendar/api/guides/extended-properties
    let done = e["extendedProperties"]["private"]["done"].as_str() == Some("1");
    // 여러 줄 메모: 구글의 제목(summary) = 첫 줄, 설명(description) = 나머지 줄.
    // 읽을 때 다시 이어 붙여 달력 칸에는 쓴 그대로 보인다.
    let title = e["summary"].as_str().unwrap_or("(제목 없음)");
    let summary = match e["description"].as_str().map(|d| d.replace("\r\n", "\n")) {
        Some(d) if !d.trim().is_empty() => format!("{title}\n{d}"),
        _ => title.to_string(),
    };
    Ev { id: e["id"].as_str().unwrap_or("").into(), summary, date, done }
}

/// 칸에 쓴 여러 줄 글을 (제목, 설명) 으로 나눈다. 앞뒤 빈 줄은 버린다.
fn split_text(text: &str) -> (String, String) {
    let t = text.trim_matches(|c: char| c.is_whitespace());
    match t.split_once('\n') {
        Some((first, rest)) if !rest.trim().is_empty() => (first.trim_end().to_string(), rest.trim_end().to_string()),
        Some((first, _)) => (first.trim_end().to_string(), String::new()),
        None => (t.to_string(), String::new()),
    }
}

/// time_min/time_max: RFC3339 (예 2026-12-01T00:00:00+09:00)
pub async fn list(time_min: &str, time_max: &str) -> Result<Vec<Ev>, String> {
    let tok = access_token().await?;
    let v: Value = reqwest::Client::new()
        .get(API)
        .bearer_auth(tok)
        .query(&[("timeMin", time_min), ("timeMax", time_max), ("singleEvents", "true"), ("orderBy", "startTime"), ("maxResults", "2500")])
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    Ok(v["items"].as_array().map(|a| a.iter().map(to_ev).collect()).unwrap_or_default())
}

/// 메모 검색: 제목·설명·장소 전체 텍스트 검색(events.list 의 q 파라미터).
/// https://developers.google.com/calendar/api/v3/reference/events/list
pub async fn search(q: &str) -> Result<Vec<Ev>, String> {
    let tok = access_token().await?;
    let v: Value = reqwest::Client::new()
        .get(API)
        .bearer_auth(tok)
        .query(&[("q", q), ("singleEvents", "true"), ("orderBy", "startTime"), ("maxResults", "250")])
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    Ok(v["items"].as_array().map(|a| a.iter().map(to_ev).collect()).unwrap_or_default())
}

/// 하루 종일 일정 저장. id 없으면 새로 만들고, 글이 비면 삭제.
/// 첫 줄은 summary, 나머지 줄은 description 으로 보낸다(빈 문자열이면 설명을 지움).
pub async fn save(id: Option<String>, date: String, end_date: String, summary: String) -> Result<Option<Ev>, String> {
    let tok = access_token().await?;
    let http = reqwest::Client::new();
    let (summary, description) = split_text(&summary);
    let res = match (id, summary.is_empty()) {
        (Some(id), true) => {
            http.delete(format!("{API}/{id}")).bearer_auth(tok).send().await.map_err(|e| e.to_string())?;
            return Ok(None);
        }
        (None, true) => return Ok(None),
        (Some(id), false) => http.patch(format!("{API}/{id}")).bearer_auth(tok).json(&json!({ "summary": summary, "description": description })),
        (None, false) => http.post(API).bearer_auth(tok).json(&json!({
            "summary": summary, "description": description, "start": { "date": date }, "end": { "date": end_date }
        })),
    };
    let v: Value = res.send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    if v.get("error").is_some() {
        return Err(v["error"]["message"].as_str().unwrap_or("API 오류").into());
    }
    Ok(Some(to_ev(&v)))
}

pub async fn set_done(id: String, done: bool) -> Result<(), String> {
    let tok = access_token().await?;
    let v: Value = reqwest::Client::new()
        .patch(format!("{API}/{id}"))
        .bearer_auth(tok)
        .json(&json!({ "extendedProperties": { "private": { "done": if done { "1" } else { "0" } } } }))
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    if v.get("error").is_some() {
        return Err(v["error"]["message"].as_str().unwrap_or("API 오류").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::split_text;
    #[test]
    fn splits_first_line_as_title() {
        assert_eq!(split_text("회의\n3층 회의실\n노트북"), ("회의".into(), "3층 회의실\n노트북".into()));
        assert_eq!(split_text("한 줄"), ("한 줄".into(), String::new()));
        assert_eq!(split_text("\n\n  제목\n\n"), ("제목".into(), String::new()));
        assert_eq!(split_text("a\n\nb"), ("a".into(), "\nb".into()));
        assert_eq!(split_text("  \n "), (String::new(), String::new()));
    }
}
