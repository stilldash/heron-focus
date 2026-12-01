import "./style.css";
import {
  clock,
  getStatus,
  onStatus,
  openSettings,
  startSession,
  stopSession,
  type StatusPayload,
} from "./api";

const app = document.getElementById("app") as HTMLElement;

let current: StatusPayload = { status: { state: "idle" }, today: "Today: 0 min" };
let receivedAt = performance.now();
let timeEl: HTMLElement | null = null;

function button(label: string, cls: string, onClick: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = label;
  b.className = cls;
  b.addEventListener("click", onClick);
  return b;
}

function run<T>(p: Promise<T>) {
  p.catch((e) => console.error(e));
}

function displayedSecs(): number {
  const s = current.status;
  if (s.state !== "running") return 0;
  const offset = Math.floor((performance.now() - receivedAt) / 1000);
  if (s.remainingSecs !== null) return s.remainingSecs - offset;
  return s.elapsedSecs + offset;
}

function tick() {
  if (timeEl) timeEl.textContent = clock(displayedSecs());
}

function render() {
  const main = document.createElement("main");
  const s = current.status;
  timeEl = null;
  if (s.state === "running") {
    const time = document.createElement("div");
    time.className = "time";
    timeEl = time;
    main.append(time, button("Stop", "primary", () => run(stopSession())));
    tick();
  } else {
    const presets = document.createElement("div");
    presets.className = "presets";
    if (import.meta.env.DEV) {
      presets.append(button("1 min", "", () => run(startSession({ kind: "countdown", minutes: 1 }))));
    }
    presets.append(
      button("25 min", "", () => run(startSession({ kind: "countdown", minutes: 25 }))),
      button("50 min", "", () => run(startSession({ kind: "countdown", minutes: 50 }))),
    );
    main.append(button("Start", "primary", () => run(startSession({ kind: "stopwatch" }))), presets);
  }

  const footer = document.createElement("footer");
  const today = document.createElement("span");
  today.textContent = current.today;
  const gear = button("⚙", "gear", () => run(openSettings()));
  gear.setAttribute("aria-label", "Settings");
  footer.append(today, gear);
  app.replaceChildren(main, footer);
}

function shapeKey(p: StatusPayload): string {
  const s = p.status;
  return s.state === "running" ? `running|${JSON.stringify(s.mode)}|${p.today}` : `idle|${p.today}`;
}

function apply(p: StatusPayload) {
  const changed = shapeKey(p) !== shapeKey(current);
  current = p;
  receivedAt = performance.now();
  if (changed) render();
  else tick();
}

async function refresh() {
  try {
    apply(await getStatus());
  } catch (e) {
    console.error(e);
  }
}

render();
void refresh();
void onStatus(apply);
window.addEventListener("focus", () => void refresh());
setInterval(tick, 1000);
