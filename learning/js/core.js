// 純計算，不碰畫面，所以可以直接用 node 測試。

const NO_LINE_START = "，。、；：？！」』）…";
const BREAK_AFTER = "，。；：？！";

/** 把文章切成適合逐行輸入的長度：盡量在標點後換行，行首不放標點。 */
export function splitLines(text, max = 24, min = 14) {
  const lines = [];
  for (const paragraph of text.split("\n")) {
    let rest = [...paragraph.trim()];
    while (rest.length > max) {
      let cut = 0;
      for (let i = min; i <= max; i++) {
        // 引號只有接在句尾標點後面（！」）才算一句結束
        const end = "」』".includes(rest[i - 1]) ? rest[i - 2] : rest[i - 1];
        if (BREAK_AFTER.includes(end) && !NO_LINE_START.includes(rest[i])) cut = i;
      }
      if (!cut) {
        // 剩下的不多時對半切，免得下一行只有一兩個字
        cut = rest.length < max + min ? Math.ceil(rest.length / 2) : max;
        while (cut > 1 && (NO_LINE_START.includes(rest[cut]) || "「『（".includes(rest[cut - 1]))) cut--;
      }
      lines.push(rest.slice(0, cut).join(""));
      rest = rest.slice(cut);
    }
    if (rest.length) lines.push(rest.join(""));
  }
  return lines;
}

/**
 * 用編輯距離對齊原文與輸入，所以漏打或多打一個字，後面不會全部算錯。
 * final 為 false 時只比對到目前打到的位置，還沒打的字不算漏。
 * 回傳 marks（原文每個字：ok／bad／miss／todo）、typed（輸入的每個字是否正確）與各種數量。
 */
export function align(reference, input, final = false) {
  const a = [...reference];
  const b = [...input];
  const cost = Array.from({ length: a.length + 1 }, (_, i) => {
    const row = new Array(b.length + 1).fill(0);
    row[0] = i;
    return row;
  });
  for (let j = 0; j <= b.length; j++) cost[0][j] = j;
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      cost[i][j] = Math.min(
        cost[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1),
        cost[i - 1][j] + 1,
        cost[i][j - 1] + 1,
      );
    }
  }
  let i = a.length;
  if (!final) {
    // 分數相同時，選最接近已輸入字數的位置
    const score = (k) => cost[k][b.length] * 1000 + Math.abs(k - b.length);
    for (let k = 0; k <= a.length; k++) if (score(k) < score(i)) i = k;
  }
  const marks = a.map(() => "todo");
  const typed = b.map(() => false);
  let j = b.length;
  let [correct, wrong, missing, extra] = [0, 0, 0, 0];
  while (i > 0 || j > 0) {
    const same = i > 0 && j > 0 && a[i - 1] === b[j - 1];
    if (i > 0 && j > 0 && cost[i][j] === cost[i - 1][j - 1] + (same ? 0 : 1)) {
      marks[--i] = same ? "ok" : "bad";
      typed[--j] = same;
      if (same) correct++;
      else wrong++;
    } else if (i > 0 && cost[i][j] === cost[i - 1][j] + 1) {
      marks[--i] = "miss";
      missing++;
    } else {
      j--;
      extra++;
    }
  }
  return { marks, typed, correct, wrong, missing, extra, errors: wrong + missing + extra };
}

/** gross：打出的所有字；net：只算正確的字。單位是每分鐘字數。 */
export function speeds({ count, correct, errors }, ms) {
  const minutes = ms / 60000;
  const rate = (n) => (minutes > 0 ? n / minutes : 0);
  const judged = correct + errors;
  return { gross: rate(count), net: rate(correct), accuracy: judged ? correct / judged : 1 };
}

export function clock(ms) {
  const s = Math.floor(ms / 1000);
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

/** 可暫停的碼錶；now 可替換以便測試。 */
export class Stopwatch {
  #total = 0;
  #since = null;
  constructor(now = () => performance.now()) {
    this.now = now;
  }
  get running() {
    return this.#since !== null;
  }
  get elapsed() {
    return this.#total + (this.running ? this.now() - this.#since : 0);
  }
  start() {
    if (!this.running) this.#since = this.now();
  }
  stop() {
    this.#total = this.elapsed;
    this.#since = null;
  }
}
