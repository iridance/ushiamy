"""實驗：校正已完成文字裡的錯別字。

字庫（engine/data/typos.txt）與同音字提出候選，由本機的 Aion 模型比較整句機率，決定要不要改。
只列出建議，不會改動原檔。

    python3 -m venv ~/.cache/ushiamy-proofread/venv
    ~/.cache/ushiamy-proofread/venv/bin/pip install onnxruntime tokenizers numpy onnx
    …/venv/bin/python proofread/proofread.py setup      # 下載模型，約 1.3 GB
    …/venv/bin/python proofread/proofread.py 文章.txt   # 或從標準輸入讀
    …/venv/bin/python proofread/proofread.py --more 文章.txt   # 連把握較低的也列出
"""
import collections
import math
import os
import re
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).parent
HOME = Path(os.environ.get("USHIAMY_PROOFREAD", Path.home() / ".cache/ushiamy-proofread"))
REPO = "https://huggingface.co/microsoft/Aion-1.0-Instruct-2.3B-ONNX-WebGPU/resolve/main/"
PHONETICS = [  # 隨官方字根表匯入的讀音資料；沒有時只用字庫
    Path("/mnt/c/Program Files/Ushiamy/tables/phonetics.txt"),
    Path(r"C:\Program Files\Ushiamy\tables\phonetics.txt"),
]
LAYERS = 28
AFTER = 12  # 改字之後再看幾個 token
EXTRA = 12  # 字庫以外，依詞頻取幾個候選
EACH = 2  # 同一個位置最多幾個
KEEP = 0.0  # 初篩：分數低於這個的候選不必再跑模型（訓練句中沒有漏掉任何採用的修改）
RARE = 5  # 詞庫裡出現次數比這少的字不當候選
# 固定門檻，只留作 evaluate.py 對照：機率要高出多少（自然對數）才建議修改：字庫裡的錯詞本來就可疑，門檻較低
LIMIT = {"word": 2.0, "char": 8.0}
# 判斷器（decide.py）估計的改對機率：寧可少改，預設只列出達到 SURE 的；加 --more 才列出達到 MAYBE 的
MAYBE, SURE = 0.3, 0.95


def is_han(c):
    return "\u4e00" <= c <= "\u9fff"


def read_typos(path=HERE.parent / "engine/data/typos.txt"):
    words, groups, same = (collections.defaultdict(t) for t in (list, set, set))
    for line in Path(path).read_text("utf8").splitlines():
        line = line.strip()
        if line.startswith("="):
            for c in line[1:]:
                groups[c] |= set(line[1:]) - {c}
        elif line.startswith("~"):
            for c in line[1:]:
                same[c] |= set(line[1:])
        elif line and line[0] != "#":
            wrong, right = line.split()
            words[wrong].append(right)
    return words, groups, same


class Lexicon:
    """提出候選：字庫、易混字、同音字（不分聲調），再用詞頻排序。"""

    def __init__(self):
        self.words, self.groups, self.same = read_typos()
        self.count = {}
        for line in (HERE.parent / "engine/data/phrase.occ").read_text("utf8").splitlines():
            word, n = line.split()[:2]
            self.count[word] = int(n)
        self.total = sum(self.count.values())
        self.sounds = collections.defaultdict(set)
        path = next((p for p in PHONETICS if p.exists()), None)
        if path:
            sets = collections.defaultdict(set)
            for line in path.read_text("utf8").splitlines():
                keys, _, chars = line.partition(" ")
                sets[keys.rstrip("6347")] |= set(chars.strip())
            for chars in sets.values():
                self.link(self.sounds, chars)
        # 聲旁相同、部首不同的形近字，例如「侮悔」「緞鍛」
        for line in (HERE.parent / "windows/ai/data/shapes.txt").read_text("utf8").splitlines():
            if line[:1] != "#":
                self.link(self.groups, line)

    def link(self, table, chars):
        chars = {c for c in chars if is_han(c) and self.count.get(c, 0) >= RARE}
        for c in chars:
            table[c] |= chars - {c}

    def score(self, text):
        """最佳斷詞的 log 機率"""
        best = [0.0] + [-math.inf] * len(text)
        for j in range(1, len(text) + 1):
            for i in range(max(0, j - 6), j):
                n = self.count.get(text[i:j])
                if n is None and j - i > 1:
                    continue
                p = -16.0 if n is None else math.log((n + 0.5) / self.total)
                best[j] = max(best[j], best[i] + p)
        return best[-1]

    def change(self, text, edit):
        """只看詞頻，改了之後好多少"""
        i, old, new, _ = edit
        lo, hi = max(0, i - 6), i + len(old) + 6
        return self.score(text[lo:i] + new + text[i + len(old) : hi]) - self.score(text[lo:hi])

    def candidates(self, text):
        """回傳 [(位置, 原文, 改成, 種類)]"""
        out = []
        for i in range(len(text)):
            for n in range(2, 7):
                wrong = text[i : i + n]
                for right in self.words.get(wrong, []) if len(wrong) == n else []:
                    same = 0
                    while wrong[same] == right[same]:
                        same += 1
                    end = n
                    while wrong[end - 1] == right[end - 1]:
                        end -= 1
                    out.append((i + same, wrong[same:end], right[same:end], "word"))
        known = {(i, new) for i, _, new, _ in out}
        ranked = []
        for i, c in enumerate(text):
            if not is_han(c):
                continue
            lo, hi = max(0, i - 6), i + 7
            base = self.score(text[lo:hi])
            others = (self.groups.get(c, set()) | self.sounds.get(c, set())) - self.same.get(c, set())
            here = [
                (self.score(text[lo:i] + x + text[i + 1 : hi]) - base, i, c, x)
                for x in others
                if (i, x) not in known
            ]
            ranked += sorted(here, reverse=True)[:EACH]
        ranked.sort(reverse=True)
        return list(dict.fromkeys(out)) + [(i, c, x, "char") for _, i, c, x in ranked[:EXTRA]]


class Model:
    def __init__(self):
        import numpy
        import onnxruntime
        from tokenizers import Tokenizer

        self.np = numpy
        tokenizer = Tokenizer.from_file(str(HOME / "model/tokenizer.json"))
        self.tokenizer = tokenizer.compile() if hasattr(tokenizer, "compile") else tokenizer
        self.session = onnxruntime.InferenceSession(
            str(HOME / "model/scoring.onnx"), providers=["CPUExecutionProvider"]
        )
        self.prefix = self.run([199999] + self.encode("以下是一段通順的繁體中文文章。\n"), None)[1]

    def encode(self, text):
        return self.tokenizer.encode(text, add_special_tokens=False).ids

    def run(self, ids, past, more=True):
        """more：之後還要接著算，才輸出 KV"""
        np = self.np
        n = past[0].shape[2] if past else 0
        keys = [f"{k}.{w}" for k in range(LAYERS) for w in ("key", "value")]
        feed = {
            "input_ids": np.array([ids], np.int64),
            "attention_mask": np.ones((1, n + len(ids)), np.int64),
        }
        for i, k in enumerate(keys):
            feed["past_key_values." + k] = past[i] if past else np.zeros((1, 8, 0, 128), np.float16)
        names = ["logits"] + ["present." + k for k in keys if more]
        logits, *past = self.session.run(names, feed)
        return logits[0], past

    def logp(self, logits, ids):
        np = self.np
        x = logits.astype(np.float32)
        top = x.max(1)
        return x[np.arange(len(ids)), ids] - top - np.log(np.exp(x - top[:, None]).sum(1))

    def judge(self, lexicon, text):
        """回傳 [(整句 log 機率增加多少, 修改)]；明顯不可能的候選先篩掉"""
        edits = lexicon.candidates(text)
        if not edits:
            return []
        a = self.encode("\n" + text + "\n")
        logits, past = self.run(a, self.prefix)
        base = self.logp(logits[:-1], a[1:])
        start = self.prefix[0].shape[2]
        out = []
        for edit in edits:
            i, old, new, kind = edit
            b = self.encode("\n" + text[:i] + new + text[i + len(old) :] + "\n")
            k = 0
            while a[k] == b[k]:
                k += 1
            # 整句那次已經算過「這個位置換成新字」的機率，加上詞頻就能初篩
            here = float(logits[k - 1][b[k]]) - float(logits[k - 1][a[k]])
            if kind != "word" and here + 2 * lexicon.change(text, edit) < KEEP:
                continue
            # 結尾相同的 token 數，用來對齊兩邊要比較的範圍
            tail = 0
            while tail < min(len(a), len(b)) - k and a[-1 - tail] == b[-1 - tail]:
                tail += 1
            cut = max(0, tail - AFTER)
            end_a, end_b = len(a) - cut, len(b) - cut
            after, _ = self.run(b[k - 1 : end_b - 1], [p[:, :, : start + k - 1] for p in past], more=False)
            out.append((float(self.logp(after, b[k:end_b]).sum() - base[k - 1 : end_a - 1].sum()), edit))
        return out


def choose(scored, limit=LIMIT):
    """由高到低採用超過門檻、彼此不相鄰的修改"""
    out = []
    for gain, edit in sorted(scored, key=lambda x: -x[0]):
        i, old, _, kind = edit
        if gain > limit[kind] and all(i + len(old) < j or j + len(o) < i for _, (j, o, _, _) in out):
            out.append((gain, edit))
    return sorted(out, key=lambda x: x[1][0])


def sentences(text):
    return [m.group() for m in re.finditer(r"[^。！？!?\n]+[。！？!?]*", text)]


def setup():
    import onnx

    folder = HOME / "model"
    folder.mkdir(parents=True, exist_ok=True)
    for name in ("tokenizer.json", "model.onnx", "model.onnx.data"):
        if not (folder / name).exists():
            print("下載", name, flush=True)
            part = folder / (name + ".part")
            urllib.request.urlretrieve(REPO + name, part)
            part.rename(folder / name)
    # 官方檔只輸出最後一個 token 的機率；拿掉取最後一個的 Slice，才能替整句評分
    model = onnx.load(str(folder / "model.onnx"), load_external_data=False)
    made = {o: n for n in model.graph.node for o in n.output}
    head = made["logits"]
    cut = made[head.input[0]]
    assert cut.op_type == "Slice", cut.op_type
    head.input[0] = cut.input[0]
    size = model.graph.output[0].type.tensor_type.shape.dim[1]
    size.Clear()
    size.dim_param = "sequence_length"
    del model.graph.value_info[:]
    onnx.save(model, str(folder / "scoring.onnx"))


def main():
    if sys.argv[1:] == ["setup"]:
        return setup()
    from decide import Decider, by_decider, features

    more = "--more" in sys.argv
    paths = [a for a in sys.argv[1:] if a != "--more"]
    text = Path(paths[0]).read_text("utf8") if paths else sys.stdin.read()
    lexicon, model = Lexicon(), Model()
    pick = by_decider(Decider.load(), MAYBE if more else SURE)
    count = collections.Counter()
    for s in sentences(text):
        scored = model.judge(lexicon, s)
        for p, (i, old, new, _) in pick(scored, features(lexicon, s, scored)):
            level = "建議修改" if p >= SURE else "請確認　"
            count[level] += 1
            print(f"{level} {p:.0%}  {s[:i]}【{old}→{new}】{s[i + len(old):]}", flush=True)
    print("，".join(f"{k.strip()} {n} 處" for k, n in count.items()) or "沒有發現錯別字")


if __name__ == "__main__":
    main()
