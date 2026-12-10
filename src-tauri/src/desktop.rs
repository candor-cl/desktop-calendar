//! 바탕화면 아이콘 피하기.
//!
//! 아이디어: 남의 프로세스 메모리를 뒤지는 LVM_GETITEMPOSITION 대신,
//! 셸이 공식으로 노출하는 COM 인터페이스로 바탕화면 "폴더 뷰"를 얻어 아이콘 좌표를 읽는다.
//! - IShellWindows::FindWindowSW(SWC_DESKTOP)
//!   https://learn.microsoft.com/windows/win32/api/exdisp/nf-exdisp-ishellwindows-findwindowsw
//! - IShellBrowser::QueryActiveShellView
//!   https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellbrowser-queryactiveshellview
//! - IFolderView::GetItemPosition / GetSpacing / Items
//!   https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifolderview-getitemposition
//!
//! 그렇게 얻은 아이콘 영역은 두 가지로 쓴다.
//! 1) 시작할 때 아이콘이 하나도 없는 가장 큰 직사각형을 찾아 창을 그 자리에 둔다.
//! 2) 그래도 겹치는 칸은 SetWindowRgn 으로 창에 "구멍"을 낸다. 구멍 부분은 그려지지도 않고
//!    클릭도 그대로 바탕화면 아이콘으로 간다(창 영역 밖이므로).
//!   https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowrgn
//!   https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-combinergn

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// 가장 큰 빈 직사각형(아이콘과 겹치지 않는) 찾기. 16px 격자 위에서 히스토그램 방식, O(칸 수).
pub fn largest_free_rect(area: Rect, icons: &[Rect], pad: i32) -> Rect {
    const CELL: i32 = 16;
    let cols = (area.w / CELL).max(1) as usize;
    let rows = (area.h / CELL).max(1) as usize;
    let mut blocked = vec![false; cols * rows];
    for r in icons {
        let x0 = ((r.x - pad - area.x) / CELL).max(0) as usize;
        let y0 = ((r.y - pad - area.y) / CELL).max(0) as usize;
        let x1 = (((r.x + r.w + pad - area.x) + CELL - 1) / CELL).clamp(0, cols as i32) as usize;
        let y1 = (((r.y + r.h + pad - area.y) + CELL - 1) / CELL).clamp(0, rows as i32) as usize;
        for y in y0.min(rows)..y1 {
            for x in x0.min(cols)..x1 {
                blocked[y * cols + x] = true;
            }
        }
    }
    let mut heights = vec![0usize; cols];
    let (mut best, mut best_area) = (Rect { x: area.x, y: area.y, w: 0, h: 0 }, 0usize);
    for y in 0..rows {
        for x in 0..cols {
            heights[x] = if blocked[y * cols + x] { 0 } else { heights[x] + 1 };
        }
        let mut stack: Vec<usize> = Vec::new();
        for x in 0..=cols {
            let h = if x == cols { 0 } else { heights[x] };
            while let Some(&top) = stack.last() {
                if heights[top] <= h {
                    break;
                }
                stack.pop();
                let left = stack.last().map(|&s| s + 1).unwrap_or(0);
                let a = heights[top] * (x - left);
                if a > best_area {
                    best_area = a;
                    best = Rect {
                        x: area.x + left as i32 * CELL,
                        y: area.y + (y + 1 - heights[top]) as i32 * CELL,
                        w: (x - left) as i32 * CELL,
                        h: heights[top] as i32 * CELL,
                    };
                }
            }
            stack.push(x);
        }
    }
    best
}

#[cfg(windows)]
mod win {
    use super::Rect;
    use windows::core::{w, Interface, Result};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_DIFF};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        IFolderView, IShellBrowser, IShellWindows, SID_STopLevelBrowser, ShellWindows, CSIDL_DESKTOP, SVGIO_ALLVIEW,
        SWC_DESKTOP, SWFO_NEEDDISPATCH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    /// 바탕화면 아이콘들의 화면 좌표(물리 픽셀).
    pub fn icon_rects() -> Result<Vec<Rect>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let loc = VARIANT::from(CSIDL_DESKTOP as i32);
            let root = VARIANT::default();
            let mut hwnd = 0i32;
            let disp = sw.FindWindowSW(&loc, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
            let sp: IServiceProvider = disp.cast()?;
            let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            let fv: IFolderView = view.cast()?;

            // 아이콘 좌표는 SysListView32 클라이언트 기준이므로 화면 좌표로 옮긴다(다중 모니터 대비).
            let mut origin = POINT::default();
            if let Ok(defview) = view.GetWindow() {
                if let Ok(lv) = FindWindowExW(Some(defview), None, w!("SysListView32"), None) {
                    let _ = ClientToScreen(lv, &mut origin);
                }
            }

            let mut spacing = POINT::default();
            fv.GetSpacing(&mut spacing)?;
            let items: windows::Win32::UI::Shell::IEnumIDList = fv.Items(SVGIO_ALLVIEW)?;
            let mut out = Vec::new();
            loop {
                let mut pidl: [*mut ITEMIDLIST; 1] = [std::ptr::null_mut()];
                let mut fetched = 0u32;
                if items.Next(&mut pidl, Some(&mut fetched)).is_err() || fetched == 0 {
                    break;
                }
                if let Ok(pt) = fv.GetItemPosition(pidl[0]) {
                    out.push(Rect { x: pt.x + origin.x, y: pt.y + origin.y, w: spacing.x, h: spacing.y });
                }
                CoTaskMemFree(Some(pidl[0] as _));
            }
            Ok(out)
        }
    }

    /// 항상 맨 아래에 고정. 클릭해서 활성화돼도 다른 창 위로 올라오지 않게
    /// 창이 Z 순서를 바꾸려 할 때(WM_WINDOWPOSCHANGING) 끼어들어 HWND_BOTTOM 으로 돌려놓는다.
    /// https://learn.microsoft.com/windows/win32/winmsg/wm-windowposchanging
    /// https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-windowpos
    /// https://learn.microsoft.com/windows/win32/api/commctrl/nf-commctrl-setwindowsubclass
    pub fn pin_bottom(hwnd: HWND) {
        use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WINDOWPOS, WM_WINDOWPOSCHANGING,
        };
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _d: usize) -> LRESULT {
            if msg == WM_WINDOWPOSCHANGING {
                let pos = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
                pos.hwndInsertAfter = HWND_BOTTOM;
                pos.flags &= !SWP_NOZORDER;
            }
            unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
        }
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(proc), 1, 0);
            let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// 주 모니터의 작업 영역(작업 표시줄 제외).
    /// https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow
    pub fn work_area() -> Rect {
        let mut r = RECT::default();
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }

    /// 창 가장자리에 생기던 회색/파란 "테두리" 없애기.
    ///
    /// 원인: decorations=false + resizable=true 창이면 Tauri(tauri-runtime-wry 의 undecorated_resizing)가
    /// 가장자리 크기조절용 자식 창 "TAURI_DRAG_RESIZE_BORDERS" 를 맨 위에 만들고, SetWindowRgn 으로
    /// 가운데를 도려내 SM_CXFRAME/SM_CYFRAME 두께(보통 5~8px)의 액자 모양만 남긴다.
    /// 이 자식 창은 배경 브러시도 WM_PAINT 처리도 없는 평범한 GDI 창이라, 투명(WebView2 합성) 창 위에서는
    /// 투명하게 비치지 않고 회색/번진 픽셀이 그대로 보인다. 그게 바깥 테두리처럼 보이던 띠다.
    ///   https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmetrics (SM_CXFRAME)
    ///   https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowrgn
    /// 그래서 그 자식 창을 숨긴다(부모의 WM_SIZE 처리는 SWP_SHOWWINDOW 를 쓰지 않으므로 계속 숨은 채로 있다).
    /// 크기 조절은 웹 쪽 투명 손잡이에서 startResizeDragging 으로 대신한다.
    ///   https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-showwindow
    pub fn hide_resize_border(hwnd: HWND) {
        use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE};
        unsafe {
            if let Ok(child) = FindWindowExW(Some(hwnd), None, w!("TAURI_DRAG_RESIZE_BORDERS"), None) {
                if IsWindowVisible(child).as_bool() {
                    let _ = ShowWindow(child, SW_HIDE);
                }
            }
        }
    }

    /// 창(클라이언트 크기 w×h)에서 holes 영역을 잘라낸다. holes 가 비면 원래대로.
    pub fn set_holes(hwnd: HWND, w: i32, h: i32, holes: &[Rect]) {
        unsafe {
            if holes.is_empty() {
                SetWindowRgn(hwnd, None, true);
                return;
            }
            let full = CreateRectRgn(0, 0, w, h);
            for r in holes {
                let hole = CreateRectRgn(r.x, r.y, r.x + r.w, r.y + r.h);
                CombineRgn(Some(full), Some(full), Some(hole), RGN_DIFF);
                let _ = DeleteObject(hole.into());
            }
            // 성공하면 시스템이 region 을 소유하므로 지우지 않는다.
            SetWindowRgn(hwnd, Some(full), true);
        }
    }
}

#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
pub fn icon_rects() -> Result<Vec<Rect>, String> {
    Ok(vec![])
}
#[cfg(not(windows))]
pub fn work_area() -> Rect {
    Rect { x: 0, y: 0, w: 1280, h: 720 }
}
