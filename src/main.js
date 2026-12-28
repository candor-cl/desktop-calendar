// 바탕화면 달력: 칸을 더블클릭해 바로 입력. Enter 는 줄바꿈, Ctrl+Enter 또는 바깥 클릭이면 구글 캘린더에 자동 저장.
const { invoke } = window.__TAURI__.core;
const $ = (s) => document.querySelector(s);
const pad = (n) => String(n).padStart(2, "0");
const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const rfc = (d) => { const o = -d.getTimezoneOffset(); return `${ymd(d)}T00:00:00${o >= 0 ? "+" : "-"}${pad(Math.floor(Math.abs(o) / 60))}:${pad(Math.abs(o) % 60)}`; };

let cur = new Date(); cur.setDate(1);
let events = [];
let dayMemos = []; // 날짜 메모 (구글 "메모" 캘린더)
let memoOK = false; // 메모 권한이 있는 로그인인지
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
    // 날짜 메모: 칸에는 📝 표시만(주말 칸을 메모로 채우지 않아도 됨). 누르면 메모 화면에서 바로 편집.
    const dm = dayMemos.find((m) => m.date === key);
    const mk = document.createElement("button");
    mk.className = "dm" + (dm ? "" : " empty");
    mk.textContent = "📝";
    mk.title = dm ? dm.summary : "이 날짜에 메모 쓰기";
    mk.onclick = (e) => { e.stopPropagation(); openDayMemo(key); };
    mk.ondblclick = (e) => e.stopPropagation();
    cell.querySelector(".num").append(mk);
    for (const ev of dayEvents(key)) cell.append(input(key, ev));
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

// 그날 일정을 화면 순서로: 남은 일이 위, 완료한 일이 아래.
const dayEvents = (date) => sinkDone(events.filter((e) => e.date === date));

// 일정 줄 하나를 제자리로 옮긴다. 칸 전체를 다시 그리지 않으므로 다른 줄의 입력은 끊기지 않는다.
function place(wrap, ev) {
  const cell = wrap.parentElement;
  const list = dayEvents(ev.date);
  const next = list[list.findIndex((e) => e.id === ev.id) + 1];
  const before = next ? evRow(next.id, cell) : cell.querySelector(".ev.new");
  if (before !== wrap.nextElementSibling) cell.insertBefore(wrap, before);
}
const evRow = (id, root = document) => root.querySelector(`.ev[data-id="${CSS.escape(id)}"]`);

const doneEdits = new Map(); // 방금 누른 완료 표시 (keepDoneEdits 참고)
function showDone(id, done) {
  const ev = events.find((e) => e.id === id), wrap = evRow(id);
  if (!ev || !wrap) return;
  ev.done = done; wrap.classList.toggle("done", done);
  place(wrap, ev);
}
async function toggleDone(ev) {
  const edit = { done: !ev.done, savedAt: null };
  doneEdits.set(ev.id, edit);
  showDone(ev.id, edit.done);
  try { await invoke("set_done", { id: ev.id, done: edit.done }); edit.savedAt = Date.now(); }
  catch (e) {
    if (doneEdits.get(ev.id) === edit) { doneEdits.delete(ev.id); showDone(ev.id, !edit.done); }
    status(String(e));
  }
}

// 일정 하나: [번호/✔] [내용]. 번호는 CSS counter 로 자동, 번호를 클릭하면 완료 토글(완료하면 아래로).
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
  if (ev) wrap.dataset.id = ev.id;
  no.onclick = () => { if (ev) toggleDone(ev); };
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
      if (r && !ev) { ev = r; events.push(r); wrap.dataset.id = r.id; wrap.classList.remove("new"); wrap.after(input(date, null)); place(wrap, r); }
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
  const startedAt = Date.now();
  try {
    events = keepDoneEdits(await invoke("list_events", { timeMin: rfc(start), timeMax: rfc(end) }), doneEdits, startedAt);
    if (memoOK) dayMemos = await invoke("list_day_memos", { timeMin: rfc(start), timeMax: rfc(end) }).catch((e) => (status(String(e)), dayMemos));
    status("동기화 " + new Date().toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" }));
  } catch (e) { status(String(e)); }
  render();
  if (view === "list" && !$("#q").value.trim()) monthList();
  if (view === "memo") loadPads();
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
    row.onclick = () => { cur = new Date(d.getFullYear(), d.getMonth(), 1); showView("grid"); load(); };
    box.append(row);
  }
}
// 화면 전환: 달력(grid) / 목록(list) / 메모(memo). 창 크기는 그대로 두고 안쪽만 바꾼다(아이콘 피하기 유지).
let view = "grid";
function showView(v) {
  view = v;
  $("#grid").hidden = $("#dow").hidden = v !== "grid";
  $("#list").hidden = v !== "list";
  $("#memo").hidden = v !== "memo";
  $("#listbtn").textContent = v === "list" ? "📅 달력" : "📋 목록";
  $("#memobtn").textContent = v === "memo" ? "📅 달력" : "📝 메모";
  if (v === "grid") avoidIcons();
}
function monthList() {
  const m = `${cur.getFullYear()}-${pad(cur.getMonth() + 1)}`;
  listView(events.filter((e) => e.date.startsWith(m)), `${cur.getFullYear()}년 ${cur.getMonth() + 1}월`);
}
$("#listbtn").onclick = () => { if (view === "list") showView("grid"); else { monthList(); showView("list"); } };
$("#q").addEventListener("keydown", async (e) => {
  if (e.key !== "Enter") return;
  const q = $("#q").value.trim();
  if (!q) { monthList(); showView("list"); return; }
  status("검색 중…");
  try { listView(await invoke("search_events", { q }), `"${q}" 검색`); showView("list"); status(""); }
  catch (err) { status(String(err)); }
});
$("#q").addEventListener("focus", () => (editing = true));
$("#q").addEventListener("blur", () => (editing = false));

$("#prev").onclick = () => { cur.setMonth(cur.getMonth() - 1); load(); };
$("#next").onclick = () => { cur.setMonth(cur.getMonth() + 1); load(); };
$("#place").onclick = async () => { await invoke("auto_place"); saveBounds(); };
$("#login").onclick = async () => {
  status("브라우저에서 로그인하세요…");
  try { await invoke("gcal_login"); $("#login").hidden = true; await checkMemo(); load(); } catch (e) { status(String(e)); }
};
$("#memologin").onclick = () => $("#login").onclick();
window.addEventListener("resize", () => avoidIcons());
window.addEventListener("focus", load);

// ───────────── 메모장 ─────────────
// 구글 "메모" 캘린더에 저장. 메모장 하나 = 일정 하나(제목 "[분류] 이름", 설명 = 본문).
// 분류는 몇 개든 늘어날 수 있으므로 고정 탭이 아니라 왼쪽 목록에서 분류별로 묶어 보여 준다.
let pads = [];
let sel = null;   // { kind: "pad", id } | { kind: "day", date, id }
let snap = null;  // 마지막으로 저장된 값 (Esc 로 되돌리기 / 바뀐 게 없으면 저장 안 함)
const closedCats = new Set(JSON.parse(localStorage.getItem("closedCats") || "[]"));
const NOCAT = "분류 없음";

async function checkMemo() {
  memoOK = await invoke("memo_ready").catch(() => false);
  $("#memologin").hidden = memoOK;
  $("#padnew").disabled = !memoOK;
}

async function loadPads() {
  if (!memoOK || editing) { renderPads(); return; }
  try { pads = await invoke("list_pads"); } catch (e) { status(String(e)); }
  // 폰이나 Claude 가 지금 열린 메모장을 고쳤으면 편집기에도 반영(입력 중이 아닐 때만).
  const p = sel?.kind === "pad" && pads.find((x) => x.id === sel.id);
  if (p && (p.body !== snap?.body || p.name !== snap?.name || p.cat !== snap?.cat)) { openPad(p); return; }
  renderPads();
}

function renderPads() {
  const box = $("#padlist"); box.innerHTML = "";
  const q = $("#mq").value.trim().toLowerCase();
  const hit = (p) => !q || `${p.cat}\n${p.name}\n${p.body}`.toLowerCase().includes(q);
  const groups = new Map();
  for (const p of pads.filter(hit)) {
    const c = p.cat || NOCAT;
    if (!groups.has(c)) groups.set(c, []);
    groups.get(c).push(p);
  }
  const cats = [...groups.keys()].sort((a, b) => (a === NOCAT) - (b === NOCAT) || a.localeCompare(b, "ko"));
  $("#cats").innerHTML = "";
  for (const c of new Set(pads.map((p) => p.cat).filter(Boolean))) $("#cats").append(Object.assign(document.createElement("option"), { value: c }));
  for (const c of cats) {
    const list = groups.get(c).sort((a, b) => a.name.localeCompare(b.name, "ko"));
    box.append(groupHead(c, list.length, q));
    const items = document.createElement("div"); items.className = "items";
    for (const p of list) items.append(padItem(p.name, "", sel?.kind === "pad" && sel.id === p.id, () => openPad(p)));
    box.append(items);
  }
  // 날짜 메모 (지금 보는 달 근처)
  const dms = dayMemos.filter((m) => !q || m.summary.toLowerCase().includes(q));
  if (dms.length) {
    box.append(groupHead("📅 날짜 메모", dms.length, q, true));
    const items = document.createElement("div"); items.className = "items";
    for (const m of dms) {
      const d = new Date(m.date + "T00:00:00");
      items.append(padItem(m.summary.split("\n")[0], `${d.getMonth() + 1}/${d.getDate()}`, sel?.kind === "day" && sel.date === m.date, () => openDayMemo(m.date)));
    }
    box.append(items);
  }
  if (!pads.length && !dms.length) box.innerHTML = `<div class="pitem" style="opacity:.6;cursor:default">${memoOK ? (q ? "찾는 메모가 없어요" : "＋ 를 눌러 첫 메모장을 만드세요") : ""}</div>`;
}

function padItem(text, small, on, open) {
  const el = document.createElement("div");
  el.className = "pitem" + (on ? " on" : "");
  el.textContent = text || "제목 없음";
  if (small) el.prepend(Object.assign(document.createElement("small"), { textContent: small + " " }));
  el.onclick = open;
  return el;
}

// 분류 머리줄: 클릭 = 접기/펴기, 더블클릭 = 분류 이름 바꾸기(그 분류의 메모장 모두), ＋ = 이 분류에 새 메모장
function groupHead(cat, n, q, fixed) {
  const h = document.createElement("div");
  h.className = "grp" + (closedCats.has(cat) && !q ? " closed" : "");
  h.innerHTML = `<span class="arrow"></span><span class="name"></span><span class="cnt">${n}</span>`;
  h.querySelector(".arrow").textContent = h.classList.contains("closed") ? "▸" : "▾";
  h.querySelector(".name").textContent = cat;
  h.onclick = () => {
    closedCats.has(cat) ? closedCats.delete(cat) : closedCats.add(cat);
    localStorage.setItem("closedCats", JSON.stringify([...closedCats]));
    renderPads();
  };
  if (fixed) return h;
  const add = document.createElement("button");
  add.className = "add"; add.textContent = "＋"; add.title = `"${cat}"에 새 메모장`;
  add.onclick = (e) => { e.stopPropagation(); newPad(cat === NOCAT ? "" : cat); };
  h.append(add);
  if (cat !== NOCAT) h.ondblclick = (e) => { e.stopPropagation(); renameCat(h, cat); };
  return h;
}

function renameCat(h, cat) {
  const inp = document.createElement("input"); inp.value = cat;
  h.querySelector(".name").replaceWith(inp);
  inp.onclick = (e) => e.stopPropagation();
  editing = true; inp.focus(); inp.select();
  let done = false;
  const finish = async (ok) => {
    if (done) return; done = true; editing = false;
    const to = inp.value.trim().replace(/[\[\]]/g, "");
    if (ok && to && to !== cat) {
      status("분류 이름 바꾸는 중…");
      try {
        for (const p of pads.filter((p) => p.cat === cat)) Object.assign(p, await invoke("save_pad", { id: p.id, cat: to, name: p.name, body: p.body }));
        if (closedCats.delete(cat)) closedCats.add(to);
        status("");
      } catch (e) { status(String(e)); }
    }
    renderPads();
  };
  inp.onkeydown = (e) => { if (e.key === "Enter" && !e.isComposing) finish(true); if (e.key === "Escape") finish(false); };
  inp.onblur = () => finish(true);
}

function fill(kind, cat, name, body) {
  $("#pad").className = kind === "day" ? "day" : "";
  $("#padcat").value = cat; $("#padname").value = name; $("#padbody").value = body;
  snap = { cat, name, body };
  $("#paddel").classList.remove("confirm");
}

function openPad(p) {
  sel = { kind: "pad", id: p.id };
  fill("pad", p.cat, p.name, p.body);
  $("#padinfo").textContent = p.updated ? "저장됨 · " + new Date(p.updated).toLocaleString("ko-KR", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" }) : "";
  renderPads();
}

function openDayMemo(date) {
  showView("memo");
  if (!memoOK) return;
  const m = dayMemos.find((x) => x.date === date);
  const d = new Date(date + "T00:00:00");
  sel = { kind: "day", date, id: m?.id ?? null };
  fill("day", "", `${d.getMonth() + 1}월 ${d.getDate()}일 (${DOW[d.getDay()]}) 메모`, m?.summary ?? "");
  $("#padinfo").textContent = "이 날짜 칸에 📝 로 표시됩니다";
  renderPads();
  $("#padbody").focus();
}

async function newPad(cat) {
  if (!memoOK) return;
  try {
    const p = await invoke("save_pad", { id: null, cat, name: "새 메모", body: "" });
    pads.push(p); openPad(p);
    $("#padname").focus(); $("#padname").select();
  } catch (e) { status(String(e)); }
}

// 저장: 값은 await 전에 모두 읽어 둔다(다른 메모장을 누르는 사이 바뀌지 않게).
async function savePad() {
  if (!sel || !snap) return;
  const s = sel, cat = $("#padcat").value.trim().replace(/[\[\]]/g, ""), name = $("#padname").value.trim(), body = $("#padbody").value;
  if (s.kind === "pad" && cat === snap.cat && name === snap.name && body === snap.body) return;
  if (s.kind === "day" && body === snap.body) return;
  const prev = snap;
  snap = { cat, name, body };
  const els = [$("#padbody"), $("#padcat"), $("#padname")];
  els.forEach((e) => e.classList.add("saving"));
  try {
    if (s.kind === "pad") {
      const p = await invoke("save_pad", { id: s.id, cat, name, body });
      const i = pads.findIndex((x) => x.id === s.id); if (i >= 0) pads[i] = p;
      if (sel === s) $("#padinfo").textContent = "저장됨 · 방금";
    } else {
      const end = new Date(s.date + "T00:00:00"); end.setDate(end.getDate() + 1);
      const r = await invoke("save_day_memo", { id: s.id, date: s.date, endDate: ymd(end), text: body });
      dayMemos = dayMemos.filter((m) => m.date !== s.date);
      if (r) { dayMemos.push(r); s.id = r.id; } else s.id = null;
      if (sel === s) $("#padinfo").textContent = r ? "저장됨 · 방금" : "비워서 지웠습니다";
      render();
    }
    els.forEach((e) => e.classList.remove("saving", "err"));
    renderPads();
  } catch (e) {
    els.forEach((x) => x.classList.replace("saving", "err"));
    if (sel === s) snap = prev; // 다음에 바깥을 누르면 다시 저장 시도
    status(String(e));
  }
}

// 지우기: 실수 방지로 두 번 눌러야 지워진다(3초 안에).
$("#paddel").onclick = async () => {
  const b = $("#paddel");
  if (!sel?.id && sel?.kind !== "day") return;
  if (!b.classList.contains("confirm")) {
    b.classList.add("confirm"); b.textContent = "지울까요?";
    setTimeout(() => { b.classList.remove("confirm"); b.textContent = "🗑"; }, 3000);
    return;
  }
  b.classList.remove("confirm"); b.textContent = "🗑";
  const s = sel;
  try {
    if (s.id) await invoke("delete_memo", { id: s.id });
    if (s.kind === "pad") pads = pads.filter((p) => p.id !== s.id);
    else { dayMemos = dayMemos.filter((m) => m.date !== s.date); render(); }
    sel = null; snap = null; $("#pad").className = "none"; renderPads();
  } catch (e) { status(String(e)); }
};

// 편집 키: 이름·분류 칸은 Enter = 저장, 본문은 Enter = 줄바꿈 / Ctrl+Enter = 저장. Esc = 취소. 바깥 클릭 = 저장.
for (const id of ["#padcat", "#padname", "#padbody"]) {
  const el = $(id);
  el.addEventListener("focus", () => (editing = true));
  el.addEventListener("blur", () => { editing = false; savePad(); });
  el.addEventListener("keydown", (e) => {
    const commit = e.key === "Enter" && !e.isComposing && (id !== "#padbody" || e.ctrlKey || e.metaKey);
    if (commit) { e.preventDefault(); el.blur(); }
    if (e.key === "Escape" && snap) {
      $("#padcat").value = snap.cat; $("#padname").value = snap.name; $("#padbody").value = snap.body;
      el.blur();
    }
  });
}
$("#mq").addEventListener("input", renderPads);
$("#mq").addEventListener("focus", () => (editing = true));
$("#mq").addEventListener("blur", () => (editing = false));
$("#padnew").onclick = () => newPad("");
$("#memobtn").onclick = async () => {
  if (view === "memo") { showView("grid"); return; }
  showView("memo");
  if (!sel) $("#pad").className = "none";
  if (!memoOK) { $("#padlist").innerHTML = `<div class="pitem" style="white-space:normal;cursor:default">메모는 구글 캘린더의 "메모" 캘린더에 저장됩니다. 아래 버튼으로 한 번만 다시 로그인하면 됩니다.</div>`; return; }
  await loadPads();
};

(async () => {
  if (!(await invoke("gcal_status"))) { $("#login").hidden = false; status("로그인 필요"); }
  else { await checkMemo(); load(); }
  render();
  setInterval(load, 60_000);      // 폰/클로드에서 바꾼 일정이 1분 안에 반영
  setInterval(avoidIcons, 5_000); // 아이콘을 옮겨도 따라감
})();
