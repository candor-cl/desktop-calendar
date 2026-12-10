# desktop-calendar

바탕화면에 붙어 있는 월간 달력. 칸을 클릭해 바로 쓰면 구글 캘린더에 저장되고, 폰·집 PC·학교 PC·Claude(구글 캘린더 커넥터)와 같은 일정을 봅니다. 바탕화면 아이콘은 가리지 않습니다.

## 무엇이 다른가

| 기능 | 방법 | 근거 문서 |
|---|---|---|
| 바탕화면에 붙기 | Tauri 창을 항상 맨 아래(`alwaysOnBottom`), 테두리·작업표시줄 없음, 투명 배경 | [Tauri WindowConfig](https://v2.tauri.app/reference/config/#windowconfig) |
| 아이콘 위치 읽기 | 다른 프로세스 메모리를 읽는 `LVM_GETITEMPOSITION` 대신, 셸 공식 COM(`IShellWindows::FindWindowSW` → `IShellBrowser::QueryActiveShellView` → `IFolderView::GetItemPosition`) | [FindWindowSW](https://learn.microsoft.com/windows/win32/api/exdisp/nf-exdisp-ishellwindows-findwindowsw), [IFolderView::GetItemPosition](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifolderview-getitemposition) |
| 빈 자리 자동 배치 | 작업 영역에서 아이콘이 없는 **가장 큰 직사각형**을 찾아 창을 그 자리에 맞춤 ("빈 자리로" 버튼) | [SPI_GETWORKAREA](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow) |
| 그래도 겹치면 구멍 | 아이콘과 겹친 칸만큼 창 영역을 잘라냄. 그 부분은 그려지지 않고 클릭도 아이콘으로 감 | [SetWindowRgn](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowrgn), [CombineRgn](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-combinergn) |
| 즉시 편집 | 칸 더블클릭 → 입력 → Ctrl+Enter/다른 곳 클릭 시 자동 저장, 지우면 삭제, Esc 취소 | |
| 여러 줄 메모 | Enter 는 줄바꿈. 긴 글은 칸 안에서 줄바꿈되고 그 주의 줄만 높아짐. 창 크기는 그대로, 넘치면 달력 안에서 스크롤 | [field-sizing](https://developer.mozilla.org/docs/Web/CSS/field-sizing), [fr 크기 계산](https://www.w3.org/TR/css-grid-1/#algo-find-fr-size) |
| 구글에 저장되는 모양 | 첫 줄 = 일정 제목(summary), 나머지 줄 = 설명(description). 읽을 때 다시 이어 붙임 | [Events 리소스](https://developers.google.com/calendar/api/v3/reference/events) |
| 실시간 동기화 | 구글 캘린더가 원본. 1분마다, 그리고 창에 포커스가 올 때 다시 읽음 | [Events API](https://developers.google.com/calendar/api/v3/reference/events) |
| 로그인 | 설치형 앱 OAuth(루프백 + PKCE). 비밀값은 저장소에 없음 | [OAuth for desktop apps](https://developers.google.com/identity/protocols/oauth2/native-app) |

## 처음 한 번: 구글 API 준비

1. [Google Cloud Console](https://console.cloud.google.com/)에서 프로젝트를 만들고 **Google Calendar API**를 사용 설정합니다.
2. OAuth 동의 화면을 "외부 / 테스트"로 만들고 테스트 사용자에 내 구글 계정을 추가합니다.
3. 사용자 인증 정보 → OAuth 클라이언트 ID → **데스크톱 앱** → JSON 다운로드.
4. 파일 이름을 `client_secret.json`으로 바꿔 **exe와 같은 폴더**(포터블) 또는 `%APPDATA%\desktop-calendar\`에 둡니다. 로그인 토큰 `token.json`도 같은 곳에 생깁니다. 두 파일 모두 `.gitignore` 처리돼 있습니다.

## 빌드 (Windows)

필요: [Rust](https://rustup.rs), Node.js, WebView2(Windows 10/11 기본 포함).

```powershell
npm install
npm run dev        # 개발 실행
npm run portable   # 설치 없이 쓰는 exe: src-tauri\target\release\desktop-calendar.exe
npm run build      # 설치 파일(NSIS)
```

학교 PC처럼 설치가 막힌 곳은 `portable` exe와 `client_secret.json`, `token.json`을 USB 폴더 하나에 넣어 실행하면 됩니다.

## 알려진 한계 (MVP)

- 하루 종일 일정만 만들고 편집합니다(시간 일정은 표시만).
- `Win + D`(바탕화면 보기)를 누르면 창이 잠시 숨겨질 수 있습니다.
- 아이콘 좌표는 주 모니터 기준으로 테스트를 가정했습니다. 다중 모니터는 화면 좌표로 변환만 해 둔 상태입니다.
- 동기화는 1분 주기 폴링입니다. 다음 단계로 `syncToken` 증분 동기화나 푸시 알림(`events.watch`)을 붙일 수 있습니다.
