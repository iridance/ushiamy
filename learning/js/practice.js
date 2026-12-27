import { Stopwatch, align, clock, speeds, splitLines } from "./core.js";
import { saveRecord } from "./store.js";

const $ = (selector) => document.querySelector(selector);
const articles = await (await fetch("articles/index.json")).json();
const id = new URLSearchParams(location.search).get("id");
const at = Math.max(0, articles.findIndex((a) => a.id === id));
const article = articles[at];
const source = await (await fetch(`articles/${article.id}.txt`)).text();
const text = source.slice(source.indexOf("\n") + 1);

const watch = new Stopwatch();
const sheet = $("#sheet");
const count = (s) => [...s].length;
let current = 0;
let finished = false;

document.title = `${article.title}｜有蝦米打字練習`;
$("#title").textContent = article.title;

const rows = splitLines(text).map((line, index) => {
  const row = document.createElement("li");
  row.className = "row";
  const reference = document.createElement("p");
  reference.className = "reference";
  const chars = [...line].map((c) => {
    const span = document.createElement("span");
    span.textContent = c;
    return span;
  });
  reference.append(...chars);
  const input = document.createElement("input");
  Object.assign(input, { type: "text", autocomplete: "off", spellcheck: false, disabled: true });
  input.setAttribute("autocapitalize", "off");
  input.setAttribute("aria-label", `第 ${index + 1} 行：${line}`);
  const result = document.createElement("p");
  result.className = "result";
  result.hidden = true;
  row.append(reference, input, result);
  sheet.append(row);
  return { line, row, chars, input, result, score: align(line, ""), composing: false };
});

/** 已完成的行用最終比對，目前這行只比對到打到的地方。 */
function totals() {
  const sum = { count: 0, correct: 0, errors: 0 };
  for (const r of rows.slice(0, current + 1)) {
    sum.count += r.score.correct + r.score.wrong + r.score.extra;
    sum.correct += r.score.correct;
    sum.errors += r.score.errors;
  }
  return sum;
}

function refresh() {
  const sum = totals();
  const { gross, net, accuracy } = speeds(sum, watch.elapsed);
  const paused = !finished && !watch.running && watch.elapsed > 0;
  $("#time").textContent = clock(watch.elapsed);
  $("#gross").textContent = Math.round(gross);
  $("#net").textContent = Math.round(net);
  $("#accuracy").textContent = `${Math.floor(accuracy * 100)}%`;
  $("#errors").textContent = sum.errors;
  $("#progress").value = finished ? 1 : current / rows.length;
  $("#pause").textContent = watch.running || !paused ? "暫停" : "繼續";
  $("#pause").disabled = !watch.running && !paused;
}

function check(r, final = false) {
  r.score = align(r.line, r.input.value, final);
  r.chars.forEach((span, i) => (span.className = r.score.marks[i]));
}

function activate(index, carry = "") {
  current = index;
  const r = rows[index];
  r.row.classList.remove("done");
  r.row.classList.add("current");
  r.result.hidden = true;
  r.input.hidden = false;
  r.input.disabled = false;
  if (carry) r.input.value = carry;
  r.input.focus({ preventScroll: true });
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  r.row.scrollIntoView({ block: "center", behavior: calm ? "auto" : "smooth" });
  check(r);
}

function deactivate(r) {
  r.input.disabled = true;
  r.row.classList.remove("current");
}

function complete(carry = "") {
  const r = rows[current];
  if (carry) r.input.value = r.input.value.slice(0, r.input.value.length - carry.length);
  check(r, true);
  deactivate(r);
  r.row.classList.add("done");
  r.input.hidden = true;
  r.result.hidden = false;
  r.result.replaceChildren(
    ...[...r.input.value].map((c, i) => {
      const span = document.createElement("span");
      span.textContent = c;
      if (!r.score.typed[i]) span.className = "bad";
      return span;
    }),
  );
  if (current + 1 < rows.length) {
    activate(current + 1, carry);
    settle(rows[current]);
  } else {
    finish();
  }
}

/** 整行正確就自動換行；已經先打出的下一行文字會接過去。 */
function settle(r) {
  if (r.composing || r !== rows[current] || finished) return;
  check(r);
  if (r.input.value.startsWith(r.line)) complete(r.input.value.slice(r.line.length));
  refresh();
}

function resume() {
  if (finished || watch.running) return;
  watch.start();
  sheet.classList.remove("paused");
  refresh();
}

function pause() {
  if (!watch.running) return;
  watch.stop();
  sheet.classList.add("paused");
  refresh();
}

for (const r of rows) {
  const { input } = r;
  input.addEventListener("compositionstart", () => {
    r.composing = true;
    resume();
  });
  input.addEventListener("compositionend", () => {
    r.composing = false;
    // 輸入法可能在同一刻送出文字又開始組下一個字，等它開始後再判斷
    setTimeout(() => settle(r));
  });
  input.addEventListener("input", (e) => {
    resume();
    if (!e.isComposing) settle(r);
  });
  input.addEventListener("keydown", (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "Enter" && input.value) {
      e.preventDefault();
      complete();
      refresh();
    } else if (e.key === "Backspace" && !input.value && current > 0 && !e.repeat) {
      // 空行再按退格：回上一行修改
      e.preventDefault();
      deactivate(r);
      check(r);
      activate(current - 1);
      refresh();
    }
  });
  for (const type of ["paste", "drop"]) input.addEventListener(type, (e) => e.preventDefault());
}

function finish() {
  watch.stop();
  finished = true;
  const sum = totals();
  const { gross, net, accuracy } = speeds(sum, watch.elapsed);
  $("#r-net").textContent = Math.round(net);
  $("#r-gross").textContent = Math.round(gross);
  $("#r-accuracy").textContent = `${(Math.floor(accuracy * 1000) / 10).toFixed(1)}%`;
  $("#r-time").textContent = clock(watch.elapsed);
  $("#r-errors").textContent = sum.errors;
  const missed = new Set(rows.flatMap((r) =>
    [...r.line].filter((_, i) => ["bad", "miss"].includes(r.score.marks[i]))));
  $("#r-missed").textContent = [...missed].join(" ") || "全部正確！";
  // 亂打一通也能很快打完，正確率太低就不列入最佳成績
  const fresh = accuracy >= 0.8 && saveRecord(article.id, { net, gross, accuracy, time: watch.elapsed });
  $("#r-record").hidden = !fresh;
  const next = articles[at + 1];
  $("#next").hidden = !next;
  if (next) $("#next").href = `practice.html?id=${next.id}`;
  $("#report").showModal();
}

$("#pause").addEventListener("click", () => {
  if (watch.running) pause();
  else {
    resume();
    rows[current].input.focus({ preventScroll: true });
  }
});
for (const button of document.querySelectorAll(".restart")) {
  button.addEventListener("click", () => location.reload());
}
document.addEventListener("visibilitychange", () => document.hidden && pause());
sheet.addEventListener("click", () => {
  if (!finished && !String(getSelection())) rows[current].input.focus({ preventScroll: true });
});
setInterval(() => watch.running && refresh(), 250);

activate(0);
refresh();
