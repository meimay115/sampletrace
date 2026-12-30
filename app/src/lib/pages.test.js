// node --test src/lib
import test from 'node:test';
import assert from 'node:assert/strict';
import { base, first, nearBar, only, remove } from './pages.js';

const P = (pages, marks = []) => ({ pages, marks });
const eq = (r, pages, marks) => assert.deepEqual({ pages: r.pages, marks: r.marks }, { pages, marks });

test('찍으면 뒤가 따라옴', () => {
  eq(first(P([0, 32, 64, 96]), -1, 12, 120), [0, 12, 44, 76, 108], [12]);
  eq(first(P([0, 32, 64, 96]), -1, 28, 120), [0, 28, 60, 92], [28]);
});
test('끌면 뒤가 따라오고 끼워 넣은 2마디는 남음', () => {
  eq(first(P([0, 32, 64, 72, 104]), 1, 36, 130), [0, 36, 68, 76, 108], [36]);
});
test('다음 첫 박부터는 그대로', () => {
  eq(first(P([0, 32, 64, 96, 128], [96]), 1, 30, 150), [0, 30, 62, 94 - 0, 96, 128].filter((x) => x !== 94), [30, 96]);
  eq(first(P([0, 32, 64, 96, 128], [96]), -1, 12, 150), [0, 12, 44, 76, 96, 128], [12, 96]);
});
test('앞으로 당기면 빈 곳을 채움', () => {
  eq(first(P([0, 40, 72, 104], [104]), 1, 20, 130), [0, 20, 52, 84, 104], [20, 104]);
  eq(first(P([0, 12, 44, 76]), 2, 13, 100), [0, 12, 13, 45, 77], [13]);
});
test('다음 첫 박은 넘지 못함, 앞의 것을 지나치면 지움', () => {
  eq(first(P([0, 32, 64], [64]), 1, 90, 100), [0, 63, 64], [63, 64]);
  eq(first(P([0, 32, 64], [32]), 2, 20, 100), [0, 20, 52, 84], [20]);
});
test('16마디 화면', () => {
  eq(first(P([0, 64, 128, 192]), -1, 12, 220, 64), [0, 12, 76, 140, 204], [12]);
  eq(first(P([0, 12, 76, 140], [140]), 1, 8, 220, 64), [0, 8, 72, 136, 140].filter((x) => x !== 136), [8, 140]);
});
test('구간의 첫 박도 함께 밀림', () => {
  const s = { pages: [0, 32, 64, 72, 104], marks: [], cuts: [0, 72] };
  assert.deepEqual(first(s, 1, 36, 130).cuts, [0, 36, 76]);
  assert.deepEqual(first(s, 3, 76, 130).cuts, [0, 76]);
  assert.deepEqual(first(s, -1, 12, 130).cuts, [0, 12, 84]);
  assert.deepEqual(only(s, 3, 70).cuts, [0, 70]);
  assert.deepEqual(remove(s, 3).cuts, [0]);
});
test('하나만, 지우기', () => {
  eq(only(P([0, 32, 64], [32]), 1, 30), [0, 30, 64], []);
  eq(only(P([0, 32, 64]), -1, 40), [0, 32, 40, 64], []);
  eq(remove(P([0, 32, 64], [32]), 1), [0, 64], []);
});
test('마디', () => {
  assert.equal(base([0, 13, 45], 44), 13);
  assert.equal(nearBar([0, 13, 45], 18.5, 4), 17);
  assert.equal(nearBar([0, 13, 45], 12.6, 4), 13);
});
