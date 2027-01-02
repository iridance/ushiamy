"""實驗：估計每個修改「改對」的機率，和固定門檻比較。

    python decide.py <訓練.jsonl>… -- <驗收.jsonl>
    python decide.py save <訓練.jsonl>…      # 把權重存成 decider.json 給 proofread.py 用

輸入是 evaluate.py score 的結果；只用訓練檔學權重，驗收檔只拿來比較。
"""
import json
import sys

import numpy as np

from proofread import HERE, Lexicon, choose

NAMES = ["模型增益", "領先同位置次佳", "領先整句次佳", "詞頻增益", "字庫錯詞", "易混字", "原字常用度", "新字常用度", "句長"]


def features(lexicon, text, scored):
    rows = []
    for n, (gain, (i, old, new, kind)) in enumerate(scored):
        others = [g for m, (g, _) in enumerate(scored) if m != n]
        here = [g for m, (g, e) in enumerate(scored) if m != n and e[0] <= i < e[0] + len(e[1])]
        rows.append([
            gain,
            gain - max(here + [0.0]),
            gain - max(others + [0.0]),
            lexicon.change(text, (i, old, new, kind)),
            kind == "word",
            new in lexicon.groups.get(old, ()),
            np.log1p(lexicon.count.get(old, 0)),
            np.log1p(lexicon.count.get(new, 0)),
            len(text),
        ])
    return np.array(rows, float).reshape(-1, len(NAMES))


def load(paths, lexicon):
    """每句錯句、正句各算一筆；標籤是這個修改是否和標準答案一致"""
    out = []
    for path in paths:
        for line in open(path, encoding="utf8"):
            r = json.loads(line)
            for name in ("wrong", "right"):
                text, scored = r[name], r[name + "_scored"]
                good = [
                    old != new and r["right"][i : i + len(new)] == new
                    for _, (i, old, new, _) in scored
                ]
                out.append((name, text, r["right"], scored, features(lexicon, text, scored), np.array(good, float)))
    return out


class Decider:
    """L2 正則化的邏輯迴歸"""

    def __init__(self, mean, std, w):
        self.mean, self.std, self.w = map(np.array, (mean, std, w))

    @classmethod
    def load(cls):
        return cls(**json.loads((HERE / "decider.json").read_text("utf8")))

    def save(self):
        data = {k: [round(float(v), 5) for v in getattr(self, k)] for k in ("mean", "std", "w")}
        (HERE / "decider.json").write_text(json.dumps(data) + "\n", "utf8")

    @classmethod
    def fit(cls, x, y, strength=1.0):
        self = cls(x.mean(0), x.std(0) + 1e-9, [])
        a = self.expand(x)
        w = np.zeros(a.shape[1])
        ridge = np.full(len(w), strength)
        ridge[0] = 1e-6
        for _ in range(50):
            p = 1 / (1 + np.exp(-np.clip(a @ w, -30, 30)))
            step = np.linalg.solve((a.T * (p * (1 - p) + 1e-9)) @ a + np.diag(ridge), a.T @ (p - y) + ridge * w)
            w -= step
            if abs(step).max() < 1e-8:
                break
        self.w = w
        return self

    def expand(self, x):
        return np.hstack([np.ones((len(x), 1)), (x - self.mean) / self.std])

    def __call__(self, x):
        return 1 / (1 + np.exp(-np.clip(self.expand(x) @ self.w, -30, 30)))


def tally(items, pick):
    """回傳 改對、改錯、正確句被標出的句數"""
    fixed = bad = flagged = 0
    for name, text, right, scored, x, _ in items:
        edits = pick(scored, x)
        flagged += name == "right" and bool(edits)
        if name == "wrong":
            for _, (i, old, new, _) in edits:
                for k, (a, b) in enumerate(zip(old, new)):
                    if a != b:
                        good = right[i + k] == b
                        fixed, bad = fixed + good, bad + (not good)
    return fixed, bad, flagged


def by_threshold(t):
    return lambda scored, x: choose(scored, {"word": min(2.0, t), "char": t})


def by_decider(model, t):
    def pick(scored, x):
        if not scored:
            return []
        return choose([(p, e) for p, (_, e) in zip(model(x), scored)], {"word": t, "char": t})

    return pick


def main():
    lexicon = Lexicon()
    saving = sys.argv[1] == "save"
    cut = len(sys.argv) if saving else sys.argv.index("--")
    train = load(sys.argv[2 if saving else 1 : cut], lexicon)
    model = Decider.fit(np.vstack([d[4] for d in train]), np.concatenate([d[5] for d in train]))
    if saving:
        return model.save()
    final = load(sys.argv[cut + 1 :], lexicon)
    total = sum(a != b for n, t, r, *_ in final if n == "wrong" for a, b in zip(t, r))
    print(f"訓練 {len(train) // 2} 句，驗收 {len(final) // 2} 句、錯字 {total}")
    print("權重", {n: round(float(w), 2) for n, w in zip(NAMES, model.w[1:])})
    print("固定門檻：值 (改對, 改錯, 正確句被標)")
    for t in (2, 3, 4, 5, 6, 7, 8, 10, 12):
        print(f"  {t:4}", tally(final, by_threshold(t)))
    print("判斷器：改對機率至少")
    for t in (0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9):
        print(f"  {t:4}", tally(final, by_decider(model, t)))
    p = np.concatenate([model(d[4]) for d in final if len(d[4])])
    y = np.concatenate([d[5] for d in final])
    print("估計的準不準：估計區間、實際改對比例、件數")
    for lo, hi in ((0, 0.1), (0.1, 0.3), (0.3, 0.5), (0.5, 0.7), (0.7, 0.9), (0.9, 1.01)):
        m = (p >= lo) & (p < hi)
        if m.any():
            print(f"  {lo:.1f}–{min(hi, 1):.1f}  {y[m].mean():.2f}  {m.sum()}")


if __name__ == "__main__":
    main()
