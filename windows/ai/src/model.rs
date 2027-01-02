//! 用本機的 Aion 模型比較「改」與「不改」時，整段文字的機率差多少。

use crate::lexicon::{Edit, Lexicon};
use ort::session::{OutputSelector, RunOptions, Session, SessionInputValue};
use ort::value::Tensor;
use std::borrow::Cow;
use std::path::Path;
use tokenizers::{EncodeOptions, Tokenizer};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

const LAYERS: usize = 28;
const HEADS: usize = 8;
const WIDTH: usize = 128;
/// 文件開頭的特殊 token
const BEGIN: i64 = 199_999;
const PROMPT: &str = "以下是一段通順的繁體中文文章。\n";
/// 改字之後再看幾個 token
const AFTER: usize = 12;

/// 算過的前文，接著算時不必重來
#[derive(Default)]
struct Past {
    ids: Vec<i64>,
    /// 每層的 key 與 value，形狀都是 [1, HEADS, ids.len(), WIDTH]
    layers: Vec<Vec<f32>>,
}

impl Past {
    /// 只留前 `n` 個 token
    fn cut(&self, n: usize) -> Vec<Vec<f32>> {
        let len = self.ids.len();
        if n == 0 {
            return vec![vec![]; LAYERS * 2];
        }
        self.layers
            .iter()
            .map(|l| l.chunks_exact(len * WIDTH).flat_map(|head| &head[..n * WIDTH]).copied().collect())
            .collect()
    }
}

pub struct Model {
    session: Session,
    tokenizer: Tokenizer,
    names: Vec<String>,
    prompt: Vec<i64>,
    past: Past,
}

impl Model {
    /// 資料夾裡要有 onnxruntime.dll、pick.onnx（與它的資料檔）、tokenizer.json。
    pub fn load(dir: &Path) -> Result<Model, Error> {
        let environment = ort::init_from(dir.join("onnxruntime.dll"))?.with_telemetry(false).build()?;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(1, 8);
        let session = Session::builder(&environment)?
            .with_intra_threads(threads)
            .map_err(|e| e.to_string())?
            // 等工作時不要空轉，否則沒在用也會吃 CPU
            .with_config_entry("session.intra_op.allow_spinning", "0")
            .map_err(|e| e.to_string())?
            .commit_from_file(dir.join("pick.onnx"))?;
        let mut model = Model {
            session,
            tokenizer: tokenizers::from_file(dir.join("tokenizer.json"))?,
            names: (0..LAYERS).flat_map(|k| ["key", "value"].map(|w| format!("{k}.{w}"))).collect(),
            prompt: vec![BEGIN],
            past: Past::default(),
        };
        let prompt = [PROMPT, "\n"].map(|t| model.encode(t));
        for ids in prompt {
            model.prompt.extend(ids?);
        }
        Ok(model)
    }

    fn encode(&self, text: &str) -> Result<Vec<i64>, Error> {
        let options = EncodeOptions::default().with_add_special_tokens(false);
        let out = self.tokenizer.encode(text, &options).wait()?;
        Ok(out[0].ids().iter().map(|&id| i64::from(id)).collect())
    }

    /// 接在 `past`（`n` 個 token）後面算 `ids`。`targets` 每個位置有 `width` 個 token，
    /// 回傳它們是下一個 token 的 log 機率；`keep` 時一併回傳算到這裡的前文。
    fn run(
        &mut self,
        past: Vec<Vec<f32>>,
        n: usize,
        ids: &[i64],
        targets: Vec<i64>,
        width: usize,
        keep: bool,
    ) -> Result<(Vec<f32>, Vec<Vec<f32>>), Error> {
        let len = ids.len();
        let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
            ("input_ids".into(), Tensor::from_array(([1, len], ids.to_vec()))?.into()),
            ("attention_mask".into(), Tensor::from_array(([1, n + len], vec![1i64; n + len]))?.into()),
            ("targets".into(), Tensor::from_array(([1, len, width], targets))?.into()),
        ];
        for (name, layer) in self.names.iter().zip(past) {
            let shape = [1, HEADS, n, WIDTH];
            let value = if n == 0 {
                Tensor::<f32>::new(self.session.allocator(), shape)?
            } else {
                Tensor::from_array((shape, layer))?
            };
            inputs.push((format!("past_key_values.{name}").into(), value.into()));
        }
        let mut wanted = OutputSelector::no_default().with("picked");
        if keep {
            for name in &self.names {
                wanted = wanted.with(format!("present.{name}"));
            }
        }
        let options = RunOptions::new()?.with_outputs(wanted);
        let outputs = self.session.run_with_options(inputs, &options)?;
        let read = |name: &str| -> Result<Vec<f32>, Error> { Ok(outputs[name].try_extract_tensor::<f32>()?.1.to_vec()) };
        let layers = if keep {
            self.names.iter().map(|name| read(&format!("present.{name}"))).collect::<Result<_, _>>()?
        } else {
            vec![]
        };
        Ok((read("picked")?, layers))
    }

    /// 替最後一段（`segments` 的最後一個）的每個候選評分；前面各段只當參考。明顯不可能的先篩掉。
    pub fn judge(&mut self, lexicon: &Lexicon, segments: &[Vec<char>]) -> Result<Vec<(f64, Edit)>, Error> {
        let Some((segment, before)) = segments.split_last() else { return Ok(vec![]) };
        let edits = lexicon.candidates(segment);
        if edits.is_empty() {
            return Ok(vec![]);
        }
        let mut context = self.prompt.clone();
        for s in before {
            context.extend(self.encode(&s.iter().collect::<String>())?);
        }
        // a[0] 是前文最後一個 token，用來預測這一段的第一個
        let from = context.len() - 1;
        let a = [vec![context[from]], self.encode(&segment.iter().collect::<String>())?].concat();
        let mut want: Vec<Vec<i64>> = a[1..].iter().map(|&id| vec![id]).chain([vec![0]]).collect();
        let mut trials = vec![];
        for edit in edits {
            let end = edit.at + edit.old.chars().count();
            let text: String = segment[..edit.at].iter().copied().chain(edit.new.chars()).chain(segment[end..].iter().copied()).collect();
            let b = [vec![a[0]], self.encode(&text)?].concat();
            let k = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
            if k < a.len().min(b.len()) {
                want[k - 1].push(b[k]);
                trials.push((edit, b, k, want[k - 1].len() - 1));
            }
        }
        // 能沿用多少上次算過的前文
        let same = self.past.ids.iter().zip(&context).take_while(|(x, y)| x == y).count().min(from);
        let width = want.iter().map(Vec::len).max().unwrap_or(1);
        let mut targets = vec![0; (from - same) * width];
        for mut w in want {
            w.resize(width, 0);
            targets.extend(w);
        }
        let ids = [&context[same..from], &a].concat();
        let (got, layers) = self.run(self.past.cut(same), same, &ids, targets, width, true)?;
        self.past = Past { ids: [&context[..from], &a].concat(), layers };
        let got = &got[(from - same) * width..];
        let mut out = vec![];
        for (edit, b, k, column) in trials {
            let row = &got[(k - 1) * width..k * width];
            let here = f64::from(row[column] - row[0]);
            if !edit.known && here + 2.0 * lexicon.change(segment, edit.at, edit.old.chars().count(), &edit.new) < 0.0 {
                continue;
            }
            // 結尾相同的 token 數，用來對齊兩邊要比較的範圍
            let most = a.len().min(b.len()) - k;
            let tail = a.iter().rev().zip(b.iter().rev()).take(most).take_while(|(x, y)| x == y).count();
            let cut = tail.saturating_sub(AFTER);
            let (end_a, end_b) = (a.len() - cut, b.len() - cut);
            let n = from + k - 1;
            let (after, _) = self.run(self.past.cut(n), n, &b[k - 1..end_b - 1], b[k..end_b].to_vec(), 1, false)?;
            let base: f64 = (k - 1..end_a - 1).map(|i| f64::from(got[i * width])).sum();
            out.push((after.iter().copied().map(f64::from).sum::<f64>() - base, edit));
        }
        Ok(out)
    }
}
