// 하루 목록의 순서 규칙. 화면(DOM)과 떼어 두어 node 로 바로 테스트한다(npm test).

// 완료한 일정은 아래로. 원본 배열(구글이 준 순서)은 건드리지 않으므로 완료를 풀면 원래 자리로 돌아간다.
function sinkDone(list) {
  return [...list.filter((e) => !e.done), ...list.filter((e) => e.done)];
}

// 방금 누른 완료 표시 지키기. 달력을 클릭하면 창에 포커스가 와서 목록도 다시 읽는데,
// 완료 저장이 끝나기 전에 읽힌 옛 목록이 늦게 도착하면 항목이 도로 올라가 버린다.
// edits: id → { done, savedAt(저장이 끝난 시각, 저장 중이면 null) }, startedAt: 목록을 읽기 시작한 시각.
function keepDoneEdits(list, edits, startedAt) {
  for (const [id, e] of edits) if (e.savedAt !== null && e.savedAt < startedAt) edits.delete(id);
  return list.map((ev) => (edits.has(ev.id) ? { ...ev, done: edits.get(ev.id).done } : ev));
}

if (typeof module !== "undefined") module.exports = { sinkDone, keepDoneEdits };
