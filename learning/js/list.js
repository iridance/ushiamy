import { records } from "./store.js";

const articles = await (await fetch("articles/index.json")).json();
const best = records();
for (const { id, level, title, chars } of articles) {
  const item = document.createElement("li");
  const link = document.createElement("a");
  link.href = `practice.html?id=${id}`;
  const name = document.createElement("span");
  name.className = "name";
  name.textContent = title;
  const info = document.createElement("span");
  info.className = "info";
  const r = best[id];
  info.textContent = r
    ? `最佳 ${Math.round(r.net)} 字／分・正確率 ${Math.floor(r.accuracy * 100)}%`
    : `${chars} 字`;
  if (r) link.classList.add("done");
  link.append(name, info);
  item.append(link);
  document.querySelector(`#list-${level}`).append(item);
}
