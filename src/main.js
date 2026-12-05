// 바탕화면 달력: 칸을 클릭해 바로 입력, Enter/포커스 해제 시 구글 캘린더에 자동 저장.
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
    cell.innerHTML = `<span class="num">${d.getDate()}</span>`;
    for (const ev of events.filter((e) => e.date === key)) cell.append(input(key, ev));
    cell.append(input(key, null));
    cell.addEventListener("click", (e) => { if (e.target === cell) cell.querySelector("input.new").focus(); });
    grid.append(cell);
  }
  avoidIcons();
}

function input(date, ev) {
  const el = document.createElement("input");
  el.value = ev ? ev.summary : "";
  if (!ev) { el.className = "new"; el.placeholder = "+ 일정"; }
  let saved = el.value;
  const save = async () => {
    if (el.value === saved) return;
    el.classList.add("saving");
    const end = new Date(date + "T00:00:00"); end.setDate(end.getDate() + 1);
    try {
      const r = await invoke("save_event", { id: ev?.id ?? null, date, endDate: ymd(end), summary: el.value });
      saved = el.value;
      if (r && !ev) { ev = r; events.push(r); el.classList.remove("new"); el.after(input(date, null)); }
      if (!r && ev) { events = events.filter((e) => e.id !== ev.id); el.remove(); }
      el.classList.remove("saving", "err");
    } catch (e) { el.classList.add("err"); status(String(e)); }
  };
  el.addEventListener("focus", () => (editing = true));
  el.addEventListener("blur", () => { editing = false; save(); });
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter") el.blur();
    if (e.key === "Escape") { el.value = saved; el.blur(); }
  });
  return el;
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
}

// 아이콘과 겹치는 칸은 숨기고, 그 자리만큼 창에 구멍을 뚫어 클릭이 아이콘으로 가게 한다.
async function avoidIcons() {
  const dpr = window.devicePixelRatio;
  const icons = await invoke("desktop_icons").catch(() => []);
  const holes = [];
  for (const cell of document.querySelectorAll(".day")) {
    const b = cell.getBoundingClientRect();
    const r = { x: Math.round(b.left * dpr), y: Math.round(b.top * dpr), w: Math.round(b.width * dpr), h: Math.round(b.height * dpr) };
    const hit = icons.some((i) => i.x < r.x + r.w && r.x < i.x + i.w && i.y < r.y + r.h && r.y < i.y + i.h);
    cell.classList.toggle("blocked", hit);
    if (hit) holes.push(r);
  }
  invoke("set_holes", { holes });
}

$("#prev").onclick = () => { cur.setMonth(cur.getMonth() - 1); load(); };
$("#next").onclick = () => { cur.setMonth(cur.getMonth() + 1); load(); };
$("#place").onclick = async () => { await invoke("auto_place"); setTimeout(avoidIcons, 300); };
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
