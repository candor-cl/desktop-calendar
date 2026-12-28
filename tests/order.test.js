// 실행: npm test  (node 내장 테스트 러너, 추가 설치 없음)
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { sinkDone, keepDoneEdits } = require("../src/order.js");

const ev = (id, done = false) => ({ id, done });
const ids = (list) => list.map((e) => e.id).join("");

test("완료한 일정은 원래 순서를 지키며 아래로 모인다", () => {
  assert.equal(ids(sinkDone([ev("a", true), ev("b", true), ev("c"), ev("d", true), ev("e", true), ev("f")])), "cfabde");
});

test("완료를 풀면 원래 자리로 돌아간다", () => {
  const list = [ev("a"), ev("b", true), ev("c")];
  assert.equal(ids(sinkDone(list)), "acb");
  list[1].done = false;
  assert.equal(ids(sinkDone(list)), "abc");
});

test("저장 중인 완료 표시는 늦게 온 옛 목록이 덮어쓰지 못한다", () => {
  const edits = new Map([["a", { done: true, savedAt: null }]]);
  assert.equal(keepDoneEdits([ev("a")], edits, 100)[0].done, true);
});

test("목록을 읽는 도중에 저장이 끝난 완료 표시도 지킨다", () => {
  const edits = new Map([["a", { done: true, savedAt: 150 }]]);
  assert.equal(keepDoneEdits([ev("a")], edits, 100)[0].done, true);
});

test("저장이 끝난 뒤에 읽은 목록은 구글 값을 따른다", () => {
  const edits = new Map([["a", { done: true, savedAt: 50 }]]);
  assert.equal(keepDoneEdits([ev("a")], edits, 100)[0].done, false);
  assert.equal(edits.size, 0);
});
