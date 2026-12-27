// 成績只存在使用者自己的瀏覽器。無痕模式等情況存不了時，練習仍可進行。
const KEY = "ushiamy-learning";

export function records() {
  try {
    return JSON.parse(localStorage.getItem(KEY)) ?? {};
  } catch {
    return {};
  }
}

/** 淨速度比之前高才更新；回傳是否為新紀錄。 */
export function saveRecord(id, result) {
  const all = records();
  if (all[id] && all[id].net >= result.net) return false;
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...all, [id]: result }));
  } catch {
    return false;
  }
  return true;
}
