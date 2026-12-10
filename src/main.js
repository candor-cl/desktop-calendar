// 바탕화면 달력: 칸을 더블클릭해 바로 입력. Enter 는 줄바꿈, Ctrl+Enter 또는 바깥 클릭이면 구글 캘린더에 자동 저장.
const { invoke } = window.__TAURI__.core;
const $ = (s) => document.querySelector(s);
const pad = (n) => String(n).padStart(2, "0");
const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const rfc = (d) => { const o = -d.getTimezoneOffset(); return `${ymd(d)}T00:00:00${o >= 0 ? "+" : "-"}${pad(Math.floor(Math.abs(o) / 60))}:${pad(Math.abs(o) % 60)}`; };

let cur = new Date(); cur.setDate(1);
let events = [];
let editing = false;

function status(t) { $("#status").textContent = t; }

function render() {
  $("#title").textContent = `${cur.getFullYear()}년 ${cur.getMonth() + 1}월`;
  const start = new Date(cur); start.setDate(1 - cur.getDay());
  const grid = $("#grid"); grid.innerHTML = "";
  const today = ymd(new Date());
  for (let i = 0; i < 42; i++) {
    const d = new Date(start); d.setDate(start.getDate() + i);
    const key = ymd(d);
    const cell = document.createElement("div");
    cell.className = "day" + (d.getMonth() !== cur.getMonth() ? " other" : "") + (key === today ? " today" : "");
    cell.dataset.date = key;
    cell.innerHTML = `<span class="num${d.getDay() === 0 ? " sun" : d.getDay() === 6 ? " sat" : ""}">${d.getDate()} <small>${lunar(d)}</small></span>`;
    for (const ev of events.filter((e) => e.date === key)) cell.append(input(key, ev));
    cell.append(input(key, null));
    // 한 번 클릭은 아무 일 없음(실수 방지), 더블클릭하면 편집.
    cell.addEventListener("dblclick", (e) => {
      const el = e.target.tagName === "TEXTAREA" ? e.target : cell.querySelector(".ev.new textarea");
      el.readOnly = false; el.focus(); el.select();
    });
    grid.append(cell);
  }
  if (!autoField) for (const t of grid.querySelectorAll("textarea")) fit(t);
  avoidIcons();
}

// 음력 표시 (브라우저 내장 Intl 의 chinese 달력 사용)
const lunarFmt = new Intl.DateTimeFormat("ko-KR-u-ca-chinese", { month: "numeric", day: "numeric" });
function lunar(d) {
  const p = lunarFmt.formatToParts(d);
  const m = p.find((x) => x.type === "month")?.value, dd = p.find((x) => x.type === "day")?.value;
  return m && dd ? `(음)${parseInt(m)}.${parseInt(dd)}` : "";
}

// 일정 하나: [번호/✔] [내용]. 번호는 CSS counter 로 자동, 번호를 클릭하면 완료 토글.
// 내용은 여러 줄 글상자(textarea). 글이 길면 칸 너비에서 줄바꿈되고, 높이가 글에 맞게 늘어난다.
function input(date, ev) {
  const wrap = document.createElement("div");
  wrap.className = "ev" + (ev ? (ev.done ? " done" : "") : " new");
  const no = document.createElement("span");
  no.className = "no";
  const el = document.createElement("textarea");
  el.rows = 1; el.spellcheck = false;
  wrap.append(no, el);
  el.value = ev ? ev.summary : "";
  if (!ev) el.placeholder = "+ 일정";
  no.onclick = async () => {
    if (!ev) return;
    ev.done = !ev.done; wrap.classList.toggle("done", ev.done);
    try { await invoke("set_done", { id: ev.id, done: ev.done }); }
    catch (e) { ev.done = !ev.done; wrap.classList.toggle("done", ev.done); status(String(e)); }
  };
  el.readOnly = true;
  let saved = el.value;
  const save = async () => {
    if (el.value === saved) return;
    el.classList.add("saving");
    const end = new Date(date + "T00:00:00"); end.setDate(end.getDate() + 1);
    try {
      const r = await invoke("save_event", { id: ev?.id ?? null, date, endDate: ymd(end), summary: el.value });
      if (r) el.value = r.summary; // 앞뒤 빈 줄 정리 등, 저장된 그대로 보여 줌
      saved = el.value; fit(el);
      if (r && ev) ev.summary = r.summary;
      if (r && !ev) { ev = r; events.push(r); wrap.classList.remove("new"); wrap.after(input(date, null)); }
      if (!r && ev) { events = events.filter((e) => e.id !== ev.id); wrap.remove(); }
      el.classList.remove("saving", "err");
    } catch (e) { el.classList.add("err"); status(String(e)); }
  };
  el.addEventListener("focus", () => (editing = true));
  el.addEventListener("blur", () => { editing = false; el.readOnly = true; save(); });
  el.addEventListener("input", () => { fit(el); avoidIconsSoon(); });
  el.addEventListener("keydown", (e) => {
    // Enter 는 기본 동작(줄바꿈). Ctrl+Enter 로 확정, Esc 로 취소.
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.isComposing) { e.preventDefault(); el.blur(); }
    if (e.key === "Escape") { el.value = saved; fit(el); el.blur(); }
  });
  fit(el);
  return wrap;
}

// 글상자 높이를 글에 맞춘다. WebView2(Chromium 123+)는 CSS field-sizing:content 로 알아서 맞추고,
// 그보다 오래된 런타임에서만 scrollHeight 로 직접 맞춘다.
const autoField = CSS.supports("field-sizing", "content");
function fit(el) {
  if (autoField || !el.isConnected) return;
  el.style.height = "auto"; el.style.height = el.scrollHeight + "px";
}

async function load() {
  if (editing) return; // 입력 중에는 화면을 갈아엎지 않음
  const start = new Date(cur); start.setDate(1 - cur.getDay());
  const end = new Date(start); end.setDate(start.getDate() + 42);
  try {
    events = await invoke("list_events", { timeMin: rfc(start), timeMax: rfc(end) });
    status("동기화 " + new Date().toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" }));
  } catch (e) { status(String(e)); }
  render();
  if (!$("#list").hidden && !$("#q").value.trim()) monthList();
}

// 칸은 그대로 두고, 아이콘이 있는 자리만 작게 구멍을 뚫는다(아이콘이 보이고 클릭도 됨).
// 아이콘이 걸친 칸은 글자를 아이콘 반대쪽으로 밀어 겹치지 않게 한다.
async function avoidIcons() {
  const dpr = window.devicePixelRatio;
  const icons = await invoke("desktop_icons").catch(() => []);
  const P = 4;
  const holes = icons.map((i) => ({ x: i.x - P, y: i.y - P, w: i.w + 2 * P, h: i.h + 2 * P }));
  for (const cell of document.querySelectorAll(".day")) {
    const b = cell.getBoundingClientRect();
    const r = { x: b.left * dpr, y: b.top * dpr, w: b.width * dpr, h: b.height * dpr };
    let left = 0, right = 0;
    for (const i of holes) {
      const ox = Math.min(r.x + r.w, i.x + i.w) - Math.max(r.x, i.x);
      const oy = Math.min(r.y + r.h, i.y + i.h) - Math.max(r.y, i.y);
      if (ox <= 0 || oy <= 0) continue;
      if (i.x + i.w / 2 > r.x + r.w / 2) right = Math.max(right, ox / dpr);
      else left = Math.max(left, ox / dpr);
    }
    cell.style.paddingLeft = left ? left + 4 + "px" : "";
    cell.style.paddingRight = right ? right + 4 + "px" : "";
  }
  invoke("set_holes", { holes });
}
// 칸 높이가 바뀌거나 달력을 스크롤하면 칸 위치가 바뀌므로 잠깐 뒤에 다시 계산.
let avoidT;
function avoidIconsSoon() { clearTimeout(avoidT); avoidT = setTimeout(avoidIcons, 120); }
$("#grid").addEventListener("scroll", avoidIconsSoon, { passive: true });

// 위치·크기 기억: 다시 켜도 둔 자리 그대로.
const win = window.__TAURI__.window.getCurrentWindow();
const { PhysicalPosition, PhysicalSize } = window.__TAURI__.dpi;
async function restoreBounds() {
  const b = JSON.parse(localStorage.getItem("bounds") || "null");
  if (b) { await win.setPosition(new PhysicalPosition(b.x, b.y)); await win.setSize(new PhysicalSize(b.w, b.h)); }
}
let saveT;
function saveBounds() {
  clearTimeout(saveT);
  saveT = setTimeout(async () => {
    const p = await win.outerPosition(), z = await win.innerSize();
    localStorage.setItem("bounds", JSON.stringify({ x: p.x, y: p.y, w: z.width, h: z.height }));
    avoidIcons();
  }, 400);
}
// 가장자리 손잡이로 크기 조절 (Tauri 공식 Window.startResizeDragging)
for (const h of document.querySelectorAll(".rz"))
  h.addEventListener("mousedown", (e) => { if (e.button === 0) { e.preventDefault(); win.startResizeDragging(h.dataset.dir); } });
win.onMoved(saveBounds);
win.onResized(saveBounds);

// 색상·투명도 설정
function applyTheme() {
  const t = JSON.parse(localStorage.getItem("theme") || '{"color":"#000000","alpha":30,"text":"#ffffff"}');
  const [r, g, b] = [1, 3, 5].map((k) => parseInt(t.color.slice(k, k + 2), 16));
  const st = document.documentElement.style;
  st.setProperty("--cell", `rgba(${r},${g},${b},${t.alpha / 100})`);
  st.setProperty("--bar", `rgba(${r},${g},${b},${Math.min(1, t.alpha / 100 + 0.2)})`);
  st.setProperty("--text", t.text);
  $("#c-color").value = t.color; $("#c-alpha").value = t.alpha; $("#c-text").value = t.text;
}
function saveTheme() {
  localStorage.setItem("theme", JSON.stringify({ color: $("#c-color").value, alpha: +$("#c-alpha").value, text: $("#c-text").value }));
  applyTheme();
}
for (const id of ["#c-color", "#c-alpha", "#c-text"]) $(id).addEventListener("input", saveTheme);
$("#close").onclick = () => win.close();
$("#settings").onclick = () => ($("#panel").hidden = !$("#panel").hidden);
applyTheme();
restoreBounds();
invoke("autostart").then((on) => ($("#c-auto").checked = on)).catch(() => {});
$("#c-auto").addEventListener("change", async (e) => {
  try { e.target.checked = await invoke("autostart", { enable: e.target.checked }); }
  catch (err) { status(String(err)); }
});

// 목록 보기: 이번 달 메모를 날짜순으로 한눈에. 검색 결과도 같은 모양으로.
const DOW = "일월화수목금토";
function listView(items, heading) {
  const box = $("#list"); box.innerHTML = `<h2>${heading} · ${items.length}개</h2>`;
  for (const ev of items) {
    const d = new Date(ev.date + "T00:00:00");
    const row = document.createElement("div");
    row.className = "row" + (d.getDay() === 0 ? " sun" : d.getDay() === 6 ? " sat" : "");
    row.innerHTML = `<span class="d"></span><span class="t"></span>`;
    row.querySelector(".d").textContent = `${d.getMonth() + 1}/${d.getDate()} (${DOW[d.getDay()]})`;
    row.querySelector(".t").textContent = ev.summary;
    row.title = ev.date;
    row.onclick = () => { cur = new Date(d.getFullYear(), d.getMonth(), 1); showList(false); load(); };
    box.append(row);
  }
}
function showList(on) {
  $("#list").hidden = !on; $("#grid").hidden = on; $("#dow").hidden = on;
  $("#listbtn").textContent = on ? "📅 달력" : "📋 목록";
  if (!on) avoidIcons();
}
function monthList() {
  const m = `${cur.getFullYear()}-${pad(cur.getMonth() + 1)}`;
  listView(events.filter((e) => e.date.startsWith(m)), `${cur.getFullYear()}년 ${cur.getMonth() + 1}월`);
}
$("#listbtn").onclick = () => { const on = $("#list").hidden; showList(on); if (on) monthList(); };
$("#q").addEventListener("keydown", async (e) => {
  if (e.key !== "Enter") return;
  const q = $("#q").value.trim();
  if (!q) { monthList(); showList(true); return; }
  status("검색 중…");
  try { listView(await invoke("search_events", { q }), `"${q}" 검색`); showList(true); status(""); }
  catch (err) { status(String(err)); }
});
$("#q").addEventListener("focus", () => (editing = true));
$("#q").addEventListener("blur", () => (editing = false));

$("#prev").onclick = () => { cur.setMonth(cur.getMonth() - 1); load(); };
$("#next").onclick = () => { cur.setMonth(cur.getMonth() + 1); load(); };
$("#place").onclick = async () => { await invoke("auto_place"); saveBounds(); };
$("#login").onclick = async () => {
  status("브라우저에서 로그인하세요…");
  try { await invoke("gcal_login"); $("#login").hidden = true; load(); } catch (e) { status(String(e)); }
};
window.addEventListener("resize", () => avoidIcons());
window.addEventListener("focus", load);

(async () => {
  if (!(await invoke("gcal_status"))) { $("#login").hidden = false; status("로그인 필요"); }
  else load();
  render();
  setInterval(load, 60_000);      // 폰/클로드에서 바꾼 일정이 1분 안에 반영
  setInterval(avoidIcons, 5_000); // 아이콘을 옮겨도 따라감
})();
