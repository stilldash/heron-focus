import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { closeStats } from "./api";
import { mountSettings, settingsHidden, settingsShown } from "./settings-view";
import { mountStats, refreshStats, showStatsDay } from "./stats-view";

// Windows and Linux: one "Heron" window with Statistics and Settings as tabs.
// macOS keeps two windows (stats.ts, settings.ts).
followSystemAccent();

type Tab = "stats" | "settings";
const TABS: { id: Tab; label: string }[] = [
  { id: "stats", label: "Statistics" },
  { id: "settings", label: "Settings" },
];

const app = document.getElementById("app") as HTMLElement;
const bar = document.createElement("header");
bar.className = "tabs-bar";
const list = document.createElement("div");
list.className = "tabs";
list.setAttribute("role", "tablist");
list.setAttribute("aria-label", "Heron");
bar.append(list);

const tabs = new Map<Tab, HTMLButtonElement>();
const panels = new Map<Tab, HTMLElement>();
for (const t of TABS) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "tab";
  b.id = `tab-${t.id}`;
  b.textContent = t.label;
  b.setAttribute("role", "tab");
  b.setAttribute("aria-controls", `panel-${t.id}`);
  b.addEventListener("click", () => select(t.id));
  list.append(b);
  tabs.set(t.id, b);

  const p = document.createElement("div");
  p.className = "tabpanel";
  p.id = `panel-${t.id}`;
  p.setAttribute("role", "tabpanel");
  p.setAttribute("aria-labelledby", b.id);
  panels.set(t.id, p);
}
app.replaceChildren(bar, ...panels.values());

/** First run opens on Settings; Rust says which tab on every open. */
let current: Tab = "settings";

function select(tab: Tab, focus = false) {
  const was = current;
  current = tab;
  for (const [id, b] of tabs) {
    const on = id === tab;
    b.setAttribute("aria-selected", String(on));
    b.tabIndex = on ? 0 : -1;
    panels.get(id)!.hidden = !on;
  }
  if (focus) tabs.get(tab)!.focus();
  if (was === tab) return;
  if (was === "settings") settingsHidden();
  // Statistics refreshes whenever it comes on screen.
  if (tab === "stats") refreshStats();
}

select(current);
mountStats(panels.get("stats")!, () => current === "stats");
mountSettings(panels.get("settings")!, () => current === "settings");

// Arrow keys, Home and End move between tabs (automatic activation).
list.addEventListener("keydown", (e) => {
  const i = TABS.findIndex((t) => t.id === current);
  let next = -1;
  if (e.key === "ArrowRight") next = (i + 1) % TABS.length;
  else if (e.key === "ArrowLeft") next = (i - 1 + TABS.length) % TABS.length;
  else if (e.key === "Home") next = 0;
  else if (e.key === "End") next = TABS.length - 1;
  if (next < 0) return;
  e.preventDefault();
  select(TABS[next].id, true);
});

window.addEventListener("keydown", (e) => {
  const mod = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey;
  if (!mod || e.defaultPrevented) return;
  const key = e.key.toLowerCase();
  if (key === "w") {
    // Hides the window, as its close button does.
    e.preventDefault();
    void closeStats();
  } else if (key === "1" || key === "2") {
    e.preventDefault();
    select(TABS[Number(key) - 1].id);
  }
});

interface MainOpen {
  tab: Tab;
  /** Statistics: the day to select, "YYYY-MM-DD"; null for today. */
  date: string | null;
  /** The window was hidden: start Settings over, as a new window would. */
  fresh: boolean;
}

// Rust emits this each time it shows the window.
void listen<MainOpen>("main-open", (e) => {
  const { tab, date, fresh } = e.payload;
  if (fresh || tab === "settings") settingsShown();
  select(tab);
  if (tab === "stats") showStatsDay(date);
});
