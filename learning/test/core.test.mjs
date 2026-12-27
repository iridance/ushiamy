// 執行：node --test learning/test/*.mjs
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { Stopwatch, align, clock, speeds, splitLines } from "../js/core.js";
import { CARDS, KEYBOARD, ROOTS } from "../js/roots.js";

const dir = new URL("../articles/", import.meta.url);
const articles = JSON.parse(readFileSync(new URL("index.json", dir), "utf8"));

test("短篇與長篇各十篇，字數與索引一致", () => {
  assert.equal(readdirSync(dir).filter((f) => f.endsWith(".txt")).length, articles.length);
  for (const level of [500, 1000]) assert.equal(articles.filter((a) => a.level === level).length, 10);
  for (const { id, level, title, chars } of articles) {
    const [first, ...body] = readFileSync(new URL(`${id}.txt`, dir), "utf8").trimEnd().split("\n");
    const text = body.join("");
    assert.equal(first, title);
    assert.equal([...text].length, chars, id);
    assert.ok(Math.abs(chars - level) <= level * 0.1, `${id} 有 ${chars} 字`);
    const lines = splitLines(body.join("\n"));
    assert.equal(lines.join(""), text, "切行不可增減文字");
    for (const line of lines) {
      assert.ok([...line].length <= 24);
      assert.ok(!"，。、；：？！」".includes(line[0]), line);
    }
  }
});

test("漏字、多字、錯字只影響自己", () => {
  const of = (a, b, final) => {
    const { correct, wrong, missing, extra } = align(a, b, final);
    return [correct, wrong, missing, extra];
  };
  assert.deepEqual(of("今天天氣很好", "今天天氣很好", true), [6, 0, 0, 0]);
  assert.deepEqual(of("今天天氣很好", "今天氣很好", true), [5, 0, 1, 0]);
  assert.deepEqual(of("今天天氣很好", "今天天氣真很好", true), [6, 0, 0, 1]);
  assert.deepEqual(of("今天天氣很好", "今天大氣很好", true), [5, 1, 0, 0]);
  assert.deepEqual(of("今天天氣很好", "今天"), [2, 0, 0, 0], "還沒打的不算漏");
  assert.deepEqual(of("今天天氣很好", "今天", true), [2, 0, 4, 0]);
  assert.deepEqual(align("甲乙丙", "甲丁").marks, ["ok", "bad", "todo"]);
  assert.deepEqual(align("甲乙", "").marks, ["todo", "todo"]);
});

test("兩種速度與正確率", () => {
  const s = speeds({ count: 60, correct: 54, errors: 6 }, 30000);
  assert.deepEqual([s.gross, s.net, s.accuracy], [120, 108, 0.9]);
  assert.deepEqual(speeds({ count: 0, correct: 0, errors: 0 }, 0), { gross: 0, net: 0, accuracy: 1 });
  assert.equal(clock(125999), "02:05");
});

test("暫停時不計時", () => {
  let now = 0;
  const w = new Stopwatch(() => now);
  w.start(); now = 1000; w.stop(); now = 5000; w.start(); now = 5500;
  assert.equal(w.elapsed, 1500);
});

test("每個字母都有字根，且字根不重複", () => {
  assert.deepEqual([...KEYBOARD.join("")].sort(), Object.keys(ROOTS).sort());
  assert.equal(new Set(CARDS.map((c) => c.root)).size, CARDS.length);
});
