// 字根與字母的對照，由本專案自行整理，只收常見字根，不是官方字根表。
export const ROOTS = {
  A: "金釒寸也",
  B: "八人不入比",
  C: "七夕虫車中央西尸史",
  D: "日大刀力斗豆歹",
  E: "一山與爪丑屯尹",
  F: "四火戶方上下",
  G: "女臼瓜甘千干",
  H: "心忄手禾乎",
  I: "工言訁欠我",
  J: "十扌井",
  K: "九王斤",
  L: "六立辛厂广",
  M: "目門米毛且矛",
  N: "角巾冂宀",
  O: "口囗",
  P: "亻片皮平至卜",
  Q: "田弓里丈犭",
  R: "二耳臣艹刂儿",
  S: "三小糸糹生牛少身川",
  T: "木丁云",
  U: "雨月又才予",
  V: "隹衤弗",
  W: "五水氵文瓦午了辶",
  X: "食飠牙氏升",
  Y: "土士",
  Z: "止竹子舟乙",
};

export const KEYBOARD = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];

export const CARDS = Object.entries(ROOTS).flatMap(([letter, roots]) =>
  [...roots].map((root) => ({ root, letter })),
);
