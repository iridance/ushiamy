"""量測校正的改對率與誤報率。

    python evaluate.py score <錯句 TAB 正句的檔案> <結果.jsonl> [秒數] [起始行]
    python evaluate.py report <結果.jsonl>…
"""
import json
import sys
import time

from proofread import LIMIT, Lexicon, Model, choose


def score(path, out, seconds=55, start=0):
    lexicon, model = Lexicon(), Model()
    begin = time.time()
    with open(out, "a", encoding="utf8") as f:
        for line in open(path, encoding="utf8").read().splitlines()[int(start) :]:
            if time.time() - begin > float(seconds):
                break
            wrong, right = line.split("\t")
            row = {"wrong": wrong, "right": right}
            for name in ("wrong", "right"):
                row[name + "_scored"] = model.judge(lexicon, row[name])
            f.write(json.dumps(row, ensure_ascii=False) + "\n")


def measure(rows, limit):
    total = fixed = bad = clean = 0
    for r in rows:
        gold = {i: c for i, (w, c) in enumerate(zip(r["wrong"], r["right"])) if w != c}
        total += len(gold)
        for _, (i, old, new, _) in choose(r["wrong_scored"], limit):
            for k, (a, b) in enumerate(zip(old, new)):
                if a != b:
                    good = gold.get(i + k) == b
                    fixed, bad = fixed + good, bad + (not good)
        clean += bool(choose(r["right_scored"], limit))
    return total, fixed, bad, clean


def report(paths):
    rows = [json.loads(x) for p in paths for x in open(p, encoding="utf8")]
    reach = total = 0
    for r in rows:
        have = {(i + k, b) for _, (i, old, new, _) in r["wrong_scored"] for k, b in enumerate(new)}
        for i, (w, c) in enumerate(zip(r["wrong"], r["right"])):
            if w != c:
                total, reach = total + 1, reach + ((i, c) in have)
    print(f"{len(rows)} 句，錯字 {total}，候選含正解 {reach}，目前門檻 {LIMIT}")
    print("word char | 改對 改錯 | 正確句誤報")
    for w in (0, 2, 4, 6):
        for c in (2, 4, 6, 8, 10):
            _, fixed, bad, clean = measure(rows, {"word": w, "char": c})
            print(f"{w:4} {c:4} | {fixed:4} {bad:4} | {clean:4}")


if __name__ == "__main__":
    if sys.argv[1] == "score":
        score(*sys.argv[2:])
    else:
        report(sys.argv[2:])
