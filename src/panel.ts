import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  formatAmount,
  formatMoney,
  formatPct,
  formatPrice,
  pctColorClass,
} from "./pet-states";
import { SNAPSHOT_EVENT, SPEECH_EVENT, type Position, type Snapshot } from "./types";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const dotEl = $("dot");
const sessionEl = $("session");
const totalPnlEl = $("total-pnl");
const moodEl = $("mood");
const bannerEl = $("banner");
const listEl = $("list");
const sourceEl = $("source");
const updatedEl = $("updated");

function render(snap: Snapshot) {
  sessionEl.textContent = snap.session_label;
  moodEl.textContent = snap.mood_label;

  dotEl.className = "dot";
  if (snap.error) dotEl.classList.add("error");
  else if (snap.degraded) dotEl.classList.add("warn");
  else if (snap.session === "open" || snap.session === "pre_open") dotEl.classList.add("live");

  if (snap.total_pnl_pct === null) {
    totalPnlEl.textContent = "未配持仓";
    totalPnlEl.className = "v muted";
  } else {
    const amt = snap.total_pnl_amt !== null ? ` (${formatMoney(snap.total_pnl_amt)})` : "";
    totalPnlEl.textContent = `${formatPct(snap.total_pnl_pct)}${amt}`;
    totalPnlEl.className = `v ${pctColorClass(snap.total_pnl_pct)}`;
  }

  if (snap.error) {
    bannerEl.hidden = false;
    bannerEl.textContent = `行情获取失败：${snap.error}（显示的是上一次数据）`;
  } else if (snap.degraded) {
    bannerEl.hidden = false;
    bannerEl.textContent = "东方财富接口异常，当前使用新浪备用源";
  } else {
    bannerEl.hidden = true;
  }

  renderList(snap.positions);

  sourceEl.textContent = snap.source === "eastmoney" ? "数据源：东方财富" : "数据源：新浪财经";
  updatedEl.textContent = `更新于 ${snap.updated_at_label}`;
}

function renderList(positions: Position[]) {
  if (positions.length === 0) {
    listEl.innerHTML = '<div class="empty">watchlist 为空，点右上角「配置」添加标的</div>';
    return;
  }

  // 持仓排在前面，其余按涨跌幅从高到低
  const sorted = [...positions].sort((a, b) => {
    if (a.is_holding !== b.is_holding) return a.is_holding ? -1 : 1;
    return b.change_pct - a.change_pct;
  });

  listEl.replaceChildren(...sorted.map(renderRow));
}

function renderRow(p: Position): HTMLElement {
  const row = document.createElement("div");
  row.className = `row${p.suspended ? " suspended" : ""}`;

  const name = document.createElement("span");
  name.className = "c-name";
  const nm = document.createElement("span");
  nm.className = "nm";
  nm.textContent = p.name;
  if (p.is_holding) {
    const tag = document.createElement("span");
    tag.className = "holding";
    tag.textContent = "持";
    nm.appendChild(tag);
  }
  const cd = document.createElement("span");
  cd.className = "cd";
  cd.textContent = p.suspended ? `${p.code} · 停牌` : p.code;
  name.append(nm, cd);

  const price = document.createElement("span");
  price.className = `c-price ${pctColorClass(p.change_pct)}`;
  price.textContent = formatPrice(p.price);

  const pct = document.createElement("span");
  pct.className = `c-pct ${pctColorClass(p.change_pct)}`;
  pct.textContent = p.suspended ? "停牌" : formatPct(p.change_pct);

  const pnl = document.createElement("span");
  pnl.className = "c-pnl";
  if (p.pnl_pct === null) {
    pnl.classList.add("muted");
    pnl.textContent = "--";
  } else {
    const pctSpan = document.createElement("span");
    pctSpan.className = pctColorClass(p.pnl_pct);
    pctSpan.textContent = formatPct(p.pnl_pct);
    pnl.appendChild(pctSpan);
    if (p.pnl_amt !== null) {
      const amtSpan = document.createElement("span");
      amtSpan.className = "amt";
      amtSpan.textContent = formatMoney(p.pnl_amt);
      pnl.appendChild(amtSpan);
    }
  }

  // 成交额放 tooltip，列表里挤不下
  row.title = [
    `${p.name} ${p.code}`,
    `现价 ${formatPrice(p.price)}  涨跌 ${formatPct(p.change_pct)}`,
    `成交额 ${formatAmount(p.amount)}`,
    p.cost_price !== null ? `成本 ${formatPrice(p.cost_price)}` : null,
    p.shares !== null ? `持股 ${p.shares}` : null,
  ]
    .filter(Boolean)
    .join("\n");

  row.append(name, price, pct, pnl);
  return row;
}

// ---------- 按钮 ----------

const speechBtn = $("speech") as HTMLButtonElement;
let speechOn = false;

function renderSpeechButton() {
  speechBtn.classList.toggle("on", speechOn);
  speechBtn.title = speechOn ? "语音播报：开" : "语音播报：关";
}

speechBtn.addEventListener("click", () => {
  speechOn = !speechOn;
  renderSpeechButton();
  void invoke("set_speech_alerts", { enabled: speechOn });
});

$("refresh").addEventListener("click", () => {
  void invoke("refresh_now");
});

$("config").addEventListener("click", () => {
  void invoke("open_config_file");
});

$("close").addEventListener("click", () => {
  void invoke("hide_panel");
});

// Esc 收起面板
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") void invoke("hide_panel");
});

async function boot() {
  const [initial, config] = await Promise.all([
    invoke<Snapshot | null>("get_snapshot"),
    invoke<{ speech_alerts: boolean }>("get_config"),
  ]);
  speechOn = config.speech_alerts;
  renderSpeechButton();
  if (initial) render(initial);

  await listen<Snapshot>(SNAPSHOT_EVENT, (event) => render(event.payload));
  // 托盘里也能改，两边保持一致
  await listen<boolean>(SPEECH_EVENT, (event) => {
    speechOn = event.payload;
    renderSpeechButton();
  });
}

void boot();
