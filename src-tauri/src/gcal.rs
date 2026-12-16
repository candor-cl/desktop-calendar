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

// calendar.events: 모든 캘린더의 일정 보기·편집.
// calendar.app.created: 이 앱이 만든 보조 캘린더("메모")를 만들고 그 안의 일정을 다룸.
// calendar.calendarlist.readonly: 다른 PC에서 이미 만든 "메모" 캘린더를 찾기 위한 목록 읽기(읽기 전용).
// https://developers.google.com/identity/protocols/oauth2/scopes#calendar
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.app.created https://www.googleapis.com/auth/calendar.calendarlist.readonly";
const MEMO_SCOPE: &str = "calendar.app.created";
const API: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
const CAL_API: &str = "https://www.googleapis.com/calendar/v3";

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
    /// 받은 권한 목록(공백 구분). 예전 token.json 에는 없으므로 기본값은 빈 문자열.
    #[serde(default)]
    scope: String,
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
        scope: v["scope"].as_str().unwrap_or(SCOPE).into(),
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
    let mut out = search_in(API, q).await?;
    // 날짜별 메모도 함께 검색(메모 권한이 없으면 조용히 건너뜀).
    if let Ok(cal) = memo_calendar().await {
        if let Ok(m) = search_in(&events_url(&cal), q).await {
            out.extend(m.into_iter().filter(|e| e.date != PAD_DATE));
            out.sort_by(|a, b| a.date.cmp(&b.date));
        }
    }
    Ok(out)
}

async fn search_in(url: &str, q: &str) -> Result<Vec<Ev>, String> {
    let tok = access_token().await?;
    let v: Value = reqwest::Client::new()
        .get(url)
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

// ───────────────────────── 메모 ─────────────────────────
// 메모는 구글의 보조 캘린더 "메모"에 둔다. 폰·다른 PC·Claude(구글 캘린더 커넥터)에서도 그대로 보인다.
//  - 메모장: 2000-01-01 하루 종일 일정 하나 = 메모장 하나. 제목 "[분류] 이름", 설명 = 본문.
//    (오래된 날짜라 폰 달력을 어지럽히지 않는다.)
//  - 날짜 메모: 그 날짜의 하루 종일 일정. 달력 칸에는 📝 표시만 나온다.
// 이 규칙은 캘린더 설명에도 적어 두어, Claude 가 캘린더 목록만 보고도 같은 방식으로 읽고 쓸 수 있다.

pub const PAD_DATE: &str = "2000-01-01";
const MEMO_NAME: &str = "메모";
const MEMO_DESC: &str = "desktop-calendar 메모장. 규칙: 2000-01-01 하루 종일 일정 = 메모장 하나(제목 \"[분류] 이름\", 설명 = 본문). 그 밖의 날짜의 하루 종일 일정 = 그날의 메모(첫 줄 = 제목, 나머지 = 설명).";

static MEMO_CAL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn events_url(cal: &str) -> String {
    format!("{CAL_API}/calendars/{}/events", urlencoding::encode(cal))
}

fn api_err(v: &Value) -> Result<(), String> {
    match v.get("error") {
        Some(e) => Err(e["message"].as_str().unwrap_or("API 오류").into()),
        None => Ok(()),
    }
}

/// 메모 권한이 있는 토큰인지. 예전 로그인(일정 권한만)이면 다시 로그인해야 한다.
pub fn memo_ready() -> bool {
    std::fs::read_to_string(token_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Token>(&s).ok())
        .map(|t| t.scope.contains(MEMO_SCOPE))
        .unwrap_or(false)
}

/// "메모" 캘린더 id. 처음 한 번은 캘린더 목록에서 찾고, 없으면 만든다.
/// https://developers.google.com/calendar/api/v3/reference/calendarList/list
/// https://developers.google.com/calendar/api/v3/reference/calendars/insert
async fn memo_calendar() -> Result<String, String> {
    if let Some(id) = MEMO_CAL.lock().unwrap().clone() {
        return Ok(id);
    }
    if !memo_ready() {
        return Err("메모를 쓰려면 구글에 다시 로그인하세요(메모 캘린더 권한 추가)".into());
    }
    let tok = access_token().await?;
    let http = reqwest::Client::new();
    let mut page: Option<String> = None;
    let mut found: Option<String> = None;
    loop {
        let mut q = vec![("minAccessRole", "owner".to_string()), ("maxResults", "250".to_string())];
        if let Some(p) = &page {
            q.push(("pageToken", p.clone()));
        }
        let v: Value = http.get(format!("{CAL_API}/users/me/calendarList")).bearer_auth(&tok).query(&q)
            .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
        api_err(&v)?;
        for c in v["items"].as_array().into_iter().flatten() {
            if c["summary"].as_str() == Some(MEMO_NAME) {
                // 이 앱이 만든 것(설명에 표식)을 우선, 아니면 사용자가 직접 만든 "메모" 캘린더도 쓴다.
                let mine = c["description"].as_str().is_some_and(|d| d.starts_with("desktop-calendar"));
                if mine || found.is_none() {
                    found = c["id"].as_str().map(String::from);
                }
                if mine {
                    break;
                }
            }
        }
        page = v["nextPageToken"].as_str().map(String::from);
        if page.is_none() {
            break;
        }
    }
    let id = match found {
        Some(id) => id,
        None => {
            let v: Value = http.post(format!("{CAL_API}/calendars")).bearer_auth(&tok)
                .json(&json!({ "summary": MEMO_NAME, "description": MEMO_DESC }))
                .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
            api_err(&v)?;
            v["id"].as_str().ok_or("메모 캘린더를 만들지 못했습니다")?.to_string()
        }
    };
    *MEMO_CAL.lock().unwrap() = Some(id.clone());
    Ok(id)
}

#[derive(Serialize)]
pub struct Pad {
    pub id: String,
    pub cat: String,
    pub name: String,
    pub body: String,
    pub updated: String,
}

/// "[분류] 이름" → (분류, 이름). 대괄호가 없으면 분류 없음.
fn split_pad_title(t: &str) -> (String, String) {
    let t = t.trim();
    if let Some(rest) = t.strip_prefix('[') {
        if let Some((cat, name)) = rest.split_once(']') {
            return (cat.trim().to_string(), name.trim().to_string());
        }
    }
    (String::new(), t.to_string())
}
fn pad_title(cat: &str, name: &str) -> String {
    let name = if name.trim().is_empty() { "제목 없음" } else { name.trim() };
    if cat.trim().is_empty() { name.to_string() } else { format!("[{}] {}", cat.trim(), name) }
}
fn to_pad(e: &Value) -> Pad {
    let (cat, name) = split_pad_title(e["summary"].as_str().unwrap_or(""));
    Pad {
        id: e["id"].as_str().unwrap_or("").into(),
        cat,
        name,
        body: e["description"].as_str().unwrap_or("").replace("\r\n", "\n"),
        updated: e["updated"].as_str().unwrap_or("").into(),
    }
}

async fn memo_events(time_min: &str, time_max: &str) -> Result<Vec<Value>, String> {
    let cal = memo_calendar().await?;
    let tok = access_token().await?;
    let v: Value = reqwest::Client::new().get(events_url(&cal)).bearer_auth(tok)
        .query(&[("timeMin", time_min), ("timeMax", time_max), ("singleEvents", "true"), ("maxResults", "2500")])
        .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    api_err(&v)?;
    Ok(v["items"].as_array().cloned().unwrap_or_default())
}

pub async fn list_pads() -> Result<Vec<Pad>, String> {
    let items = memo_events("1999-12-30T00:00:00Z", "2000-01-03T00:00:00Z").await?;
    Ok(items.iter().filter(|e| e["start"]["date"].as_str() == Some(PAD_DATE)).map(to_pad).collect())
}

/// 메모장 저장. id 없으면 새로 만든다. 이름·분류·본문을 한꺼번에 덮어쓴다.
pub async fn save_pad(id: Option<String>, cat: String, name: String, body: String) -> Result<Pad, String> {
    let cal = memo_calendar().await?;
    let tok = access_token().await?;
    let http = reqwest::Client::new();
    let summary = pad_title(&cal_safe(&cat), &name);
    let req = match id {
        Some(id) => http.patch(format!("{}/{}", events_url(&cal), id)).json(&json!({ "summary": summary, "description": body })),
        None => http.post(events_url(&cal)).json(&json!({
            "summary": summary, "description": body,
            "start": { "date": PAD_DATE }, "end": { "date": "2000-01-02" },
            "transparency": "transparent",
        })),
    };
    let v: Value = req.bearer_auth(tok).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    api_err(&v)?;
    Ok(to_pad(&v))
}
/// 분류 이름에 대괄호가 들어가면 제목 규칙이 깨지므로 뺀다.
fn cal_safe(cat: &str) -> String {
    cat.replace(['[', ']'], "")
}

pub async fn delete_memo(id: String) -> Result<(), String> {
    let cal = memo_calendar().await?;
    let tok = access_token().await?;
    let r = reqwest::Client::new().delete(format!("{}/{}", events_url(&cal), id)).bearer_auth(tok)
        .send().await.map_err(|e| e.to_string())?;
    if r.status().is_success() || r.status().as_u16() == 410 { Ok(()) } else { Err(format!("삭제 실패 ({})", r.status())) }
}

/// 날짜 메모 (이 기간의 메모 캘린더 하루 종일 일정). 메모장(2000-01-01)은 뺀다.
pub async fn list_day_memos(time_min: &str, time_max: &str) -> Result<Vec<Ev>, String> {
    let items = memo_events(time_min, time_max).await?;
    Ok(items.iter().map(to_ev).filter(|e| e.date != PAD_DATE).collect())
}

/// 날짜 메모 저장. 글이 비면 삭제. 저장 모양은 일반 일정과 같다(첫 줄 제목, 나머지 설명).
pub async fn save_day_memo(id: Option<String>, date: String, end_date: String, text: String) -> Result<Option<Ev>, String> {
    let cal = memo_calendar().await?;
    let (summary, description) = split_text(&text);
    if summary.is_empty() {
        if let Some(id) = id {
            delete_memo(id).await?;
        }
        return Ok(None);
    }
    let tok = access_token().await?;
    let http = reqwest::Client::new();
    let req = match id {
        Some(id) => http.patch(format!("{}/{}", events_url(&cal), id)).json(&json!({ "summary": summary, "description": description })),
        None => http.post(events_url(&cal)).json(&json!({
            "summary": summary, "description": description,
            "start": { "date": date }, "end": { "date": end_date }, "transparency": "transparent",
        })),
    };
    let v: Value = req.bearer_auth(tok).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    api_err(&v)?;
    Ok(Some(to_ev(&v)))
}

#[cfg(test)]
mod tests {
    use super::{pad_title, split_pad_title, split_text};
    #[test]
    fn pad_titles_round_trip() {
        assert_eq!(split_pad_title("[수업] 2학년 진도"), ("수업".into(), "2학년 진도".into()));
        assert_eq!(split_pad_title("장보기"), (String::new(), "장보기".into()));
        assert_eq!(split_pad_title(" [ 집 ]  "), ("집".into(), String::new()));
        assert_eq!(pad_title("수업", "진도"), "[수업] 진도");
        assert_eq!(pad_title("", ""), "제목 없음");
        let (c, n) = split_pad_title(&pad_title("업무", "회의록"));
        assert_eq!((c.as_str(), n.as_str()), ("업무", "회의록"));
    }
    #[test]
    fn splits_first_line_as_title() {
        assert_eq!(split_text("회의\n3층 회의실\n노트북"), ("회의".into(), "3층 회의실\n노트북".into()));
        assert_eq!(split_text("한 줄"), ("한 줄".into(), String::new()));
        assert_eq!(split_text("\n\n  제목\n\n"), ("제목".into(), String::new()));
        assert_eq!(split_text("a\n\nb"), ("a".into(), "\nb".into()));
        assert_eq!(split_text("  \n "), (String::new(), String::new()));
    }
}
