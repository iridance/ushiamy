import { CARDS, KEYBOARD, ROOTS } from "./roots.js";
import { clock } from "./core.js";

const $ = (selector) => document.querySelector(selector);
const ROUND = 30;
const keys = new Map();

for (const letters of KEYBOARD) {
  const line = document.createElement("div");
  line.className = "keys";
  for (const letter of letters) {
    const key = document.createElement("button");
    key.type = "button";
    key.className = "key";
    const name = document.createElement("b");
    name.textContent = letter;
    const roots = document.createElement("span");
    roots.textContent = ROOTS[letter];
    key.append(name, roots);
    key.setAttribute("aria-label", `${letter}：${[...ROOTS[letter]].join("、")}`);
    key.addEventListener("click", () => answer(letter));
    keys.set(letter, key);
    line.append(key);
  }
  $("#board").append(line);
}

const weight = new Map(CARDS.map((card) => [card, 1]));
let round = null;

function pick(previous) {
  const pool = CARDS.filter((card) => card !== previous);
  let r = Math.random() * pool.reduce((sum, card) => sum + weight.get(card), 0);
  return pool.find((card) => (r -= weight.get(card)) < 0) ?? pool[0];
}

function show() {
  $("#root").textContent = round.card.root;
  $("#count").textContent = `${round.done + 1} / ${ROUND}`;
}

function begin() {
  round = { done: 0, first: 0, missed: new Set(), failed: false, card: pick(), start: performance.now() };
  $("#quiz").dataset.state = "running";
  $("#message").textContent = "按下這個字根對應的字母";
  $("#start").textContent = "重新開始";
  $("#start").blur(); // 焦點留在按鈕上時，空白鍵會誤觸
  show();
}

function flash(letter, kind) {
  const key = keys.get(letter);
  key.classList.remove("right", "wrong");
  void key.offsetWidth; // 重新觸發動畫
  key.classList.add(kind);
}

function answer(letter) {
  if (!round) return;
  const { card } = round;
  if (letter !== card.letter) {
    round.failed = true;
    round.missed.add(card);
    weight.set(card, Math.min(8, weight.get(card) + 3)); // 錯過的字根更常出現
    flash(letter, "wrong");
    flash(card.letter, "right");
    $("#message").textContent = `「${card.root}」是 ${card.letter}，再按一次`;
    return;
  }
  flash(letter, "right");
  if (!round.failed) {
    round.first++;
    weight.set(card, Math.max(0.5, weight.get(card) / 2));
  }
  $("#message").textContent = "正確";
  round.done++;
  if (round.done === ROUND) return end();
  round.failed = false;
  round.card = pick(card);
  show();
}

function end() {
  const time = performance.now() - round.start;
  const missed = [...round.missed].map((c) => `${c.root}（${c.letter}）`).join("、");
  $("#root").textContent = `${Math.round((round.first / ROUND) * 100)}%`;
  $("#count").textContent = `用時 ${clock(time)}・每分鐘 ${Math.round(ROUND / (time / 60000))} 個`;
  $("#message").textContent = missed ? `需要加強：${missed}` : "一次全對！";
  $("#quiz").dataset.state = "done";
  $("#start").textContent = "再練一輪";
  round = null;
}

addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
  // 用實體按鍵位置判斷，輸入法開在中文模式也能作答
  const letter = /^Key([A-Z])$/.exec(e.code)?.[1];
  if (!letter || !round) return;
  e.preventDefault();
  answer(letter);
});
$("#start").addEventListener("click", begin);
$("#hide").addEventListener("change", (e) => $("#board").classList.toggle("covered", e.target.checked));
