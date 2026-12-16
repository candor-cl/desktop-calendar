#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod gcal;

use desktop::Rect;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// 창 클라이언트 기준(물리 픽셀) 아이콘 영역.
#[tauri::command]
fn desktop_icons(window: WebviewWindow) -> Vec<Rect> {
    let pos = window.inner_position().unwrap_or_default();
    desktop::icon_rects()
        .unwrap_or_default()
        .into_iter()
        .map(|r| Rect { x: r.x - pos.x, y: r.y - pos.y, ..r })
        .collect()
}

/// 아이콘이 없는 가장 큰 빈 자리로 창을 옮긴다.
#[tauri::command]
fn auto_place(window: WebviewWindow) -> Rect {
    let icons = desktop::icon_rects().unwrap_or_default();
    let r = desktop::largest_free_rect(desktop::work_area(), &icons, 8);
    if r.w > 200 && r.h > 200 {
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
        let _ = window.set_size(PhysicalSize::new(r.w as u32, r.h as u32));
    }
    r
}

/// holes: 창 클라이언트 기준 물리 픽셀 직사각형들. 그 부분은 창에서 잘려 나가 클릭이 바탕화면으로 간다.
#[tauri::command]
fn set_holes(window: WebviewWindow, holes: Vec<Rect>) {
    #[cfg(windows)]
    if let (Ok(h), Ok(size)) = (window.hwnd(), window.inner_size()) {
        // 혹시 Tauri 가 크기조절 테두리 창을 다시 붙였으면 다시 숨긴다(5초마다 불리므로 안전망).
        desktop::hide_resize_border(windows::Win32::Foundation::HWND(h.0 as _));
        desktop::set_holes(windows::Win32::Foundation::HWND(h.0 as _), size.width as i32, size.height as i32, &holes);
    }
    #[cfg(not(windows))]
    let _ = (window, holes);
}

/// 컴퓨터 켤 때 자동 시작 (Tauri 공식 autostart 플러그인, Windows 에선 HKCU Run 레지스트리 사용).
/// https://v2.tauri.app/plugin/autostart/
#[tauri::command]
fn autostart(app: tauri::AppHandle, enable: Option<bool>) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let m = app.autolaunch();
    match enable {
        Some(true) => m.enable().map_err(|e| e.to_string())?,
        Some(false) => m.disable().map_err(|e| e.to_string())?,
        None => {}
    }
    m.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_done(id: String, done: bool) -> Result<(), String> {
    gcal::set_done(id, done).await
}

#[tauri::command]
fn gcal_status() -> bool {
    gcal::logged_in()
}
#[tauri::command]
async fn gcal_login() -> Result<(), String> {
    gcal::login().await
}
#[tauri::command]
async fn list_events(time_min: String, time_max: String) -> Result<Vec<gcal::Ev>, String> {
    gcal::list(&time_min, &time_max).await
}
#[tauri::command]
async fn search_events(q: String) -> Result<Vec<gcal::Ev>, String> {
    gcal::search(&q).await
}
#[tauri::command]
async fn save_event(id: Option<String>, date: String, end_date: String, summary: String) -> Result<Option<gcal::Ev>, String> {
    gcal::save(id, date, end_date, summary).await
}

#[tauri::command]
fn memo_ready() -> bool {
    gcal::memo_ready()
}
#[tauri::command]
async fn list_pads() -> Result<Vec<gcal::Pad>, String> {
    gcal::list_pads().await
}
#[tauri::command]
async fn save_pad(id: Option<String>, cat: String, name: String, body: String) -> Result<gcal::Pad, String> {
    gcal::save_pad(id, cat, name, body).await
}
#[tauri::command]
async fn delete_memo(id: String) -> Result<(), String> {
    gcal::delete_memo(id).await
}
#[tauri::command]
async fn list_day_memos(time_min: String, time_max: String) -> Result<Vec<gcal::Ev>, String> {
    gcal::list_day_memos(&time_min, &time_max).await
}
#[tauri::command]
async fn save_day_memo(id: Option<String>, date: String, end_date: String, text: String) -> Result<Option<gcal::Ev>, String> {
    gcal::save_day_memo(id, date, end_date, text).await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .setup(|app| {
            #[cfg(windows)]
            if let Some(Ok(h)) = app.get_webview_window("main").map(|w| w.hwnd()) {
                desktop::pin_bottom(windows::Win32::Foundation::HWND(h.0 as _));
                desktop::hide_resize_border(windows::Win32::Foundation::HWND(h.0 as _));
            }
            #[cfg(not(windows))]
            let _ = app.get_webview_window("main");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![desktop_icons, auto_place, set_holes, autostart, set_done, gcal_status, gcal_login, list_events, search_events, save_event,
            memo_ready, list_pads, save_pad, delete_memo, list_day_memos, save_day_memo])
        .run(tauri::generate_context!())
        .expect("error while running app");
}
