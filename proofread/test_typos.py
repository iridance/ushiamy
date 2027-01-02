"""字庫格式檢查：python3 -m unittest discover proofread"""
import unittest

from proofread import HERE, Lexicon, choose, read_typos, sentences


class Typos(unittest.TestCase):
    def test_words_are_real_mistakes(self):
        seen = set()
        for line in (HERE.parent / "engine/data/typos.txt").read_text("utf8").splitlines():
            if not line or line[0] in "#=~":
                continue
            self.assertNotIn(line, seen)
            seen.add(line)
            wrong, right = line.split()
            self.assertEqual(len(wrong), len(right), line)
            self.assertNotEqual(wrong, right)
            self.assertGreater(len(wrong), 1, line)

    def test_interchangeable_characters_are_never_suggested(self):
        words, groups, same = read_typos()
        for c, others in same.items():
            self.assertFalse(groups.get(c, set()) & (others - {c}), c)

    def test_candidates(self):
        found = Lexicon().candidates("我以經說了")
        self.assertIn((1, "以", "已", "word"), found)

    def test_choose_skips_neighbours_and_weak_edits(self):
        edits = [(9.0, (3, "因", "應", "char")), (8.5, (4, "該", "改", "char")), (1.0, (9, "以", "已", "word"))]
        self.assertEqual(choose(edits), [edits[0]])

    def test_sentences(self):
        self.assertEqual(sentences("一。二？\n三"), ["一。", "二？", "三"])


if __name__ == "__main__":
    unittest.main()
