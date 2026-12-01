import "./style.css";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  appFromPath,
  getSettings,
  listCandidateApps,
  setBlocked,
  setLaunchAtLogin,
  type BlockedApp,
  type CandidateApp,
  type Settings,
} from "./api";

const root = document.getElementById("app") as HTMLElement;

let settings: Settings = { blocked: [], launchAtLogin: false, onboardingDone: true };
let picking = false;
let candidates: CandidateApp[] = [];
let query = "";
let message = "";
/** Bumped on every local change; stale loads are discarded. */
let rev = 0;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function button(label: string, cls: string, onClick: () => void): HTMLButtonElement {
  const b = el("button", cls, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

async function persist(apps: BlockedApp[]) {
  rev++;
  const previous = settings.blocked;
  settings.blocked = apps;
  render();
  try {
    await setBlocked(apps);
  } catch (e) {
    settings.blocked = previous;
    message = errText(e);
    render();
  }
}

function isBlocked(id: string): boolean {
  return settings.blocked.some((b) => b.id.toLowerCase() === id.toLowerCase());
}

function addApp(app: { id: string; name: string }) {
  if (isBlocked(app.id)) return;
  message = "";
  void persist([...settings.blocked, { id: app.id, name: app.name }]);
}

function defaultPathForOs(): { defaultPath?: string } {
  const ua = navigator.userAgent;
  if (ua.includes("Mac")) return { defaultPath: "/Applications" };
  if (ua.includes("Windows")) return {};
  return { defaultPath: "/usr/share/applications" };
}

async function browse() {
  message = "";
  try {
    const picked = await open({
      multiple: false,
      directory: false,
      ...defaultPathForOs(),
      filters: [{ name: "Applications", extensions: ["app", "exe", "desktop"] }],
    });
    if (typeof picked !== "string") return;
    const found = await appFromPath(picked);
    if (!found) {
      message = "Not an app Heron can block.";
      render();
      return;
    }
    addApp(found);
  } catch (e) {
    message = errText(e);
    render();
  }
}

async function openPicker() {
  message = "";
  query = "";
  picking = true;
  candidates = [];
  render();
  try {
    candidates = await listCandidateApps();
  } catch (e) {
    message = errText(e);
  }
  render();
}

function blockedSection(): HTMLElement {
  const section = el("section", "blocked");
  if (settings.blocked.length === 0) {
    section.append(el("p", "empty", "No apps yet."));
    return section;
  }
  const ul = el("ul", "apps");
  for (const a of settings.blocked) {
    const li = el("li");
    li.append(el("span", "name", a.name));
    const x = button("×", "remove", () =>
      void persist(settings.blocked.filter((b) => b.id !== a.id)),
    );
    x.setAttribute("aria-label", `Remove ${a.name}`);
    li.append(x);
    ul.append(li);
  }
  section.append(ul);
  return section;
}

function closePicker() {
  picking = false;
  query = "";
  render();
}

function pickerSection(): HTMLElement {
  const section = el("section", "picker");
  const input = el("input", "search");
  input.type = "search";
  input.placeholder = "Search apps";
  input.value = query;
  const list = el("ul", "apps pick");
  const fill = () => {
    list.replaceChildren();
    const q = query.trim().toLowerCase();
    const shown = candidates.filter((c) => c.name.toLowerCase().includes(q));
    for (const c of shown) {
      const li = el("li");
      const added = isBlocked(c.id);
      const b = el("button", "row");
      b.type = "button";
      b.disabled = added;
      b.append(el("span", "name", c.name));
      if (c.running) b.append(el("span", "tag", "running"));
      if (added) b.append(el("span", "tag", "added"));
      b.addEventListener("click", () => {
        addApp(c);
        fill();
      });
      li.append(b);
      list.append(li);
    }
  };
  input.addEventListener("input", () => {
    query = input.value;
    fill();
  });
  fill();
  const done = button("Done", "", closePicker);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closePicker();
  });
  section.append(input, list, done);
  queueMicrotask(() => input.focus());
  return section;
}

function render() {
  root.replaceChildren();
  const main = el("main", "settings");
  if (!settings.onboardingDone) {
    main.append(el("p", "intro", "Pick the apps that pull you away."));
  }
  main.append(blockedSection());

  const actions = el("div", "actions");
  actions.append(
    button("Add app…", "", () => void openPicker()),
    button("Browse…", "", () => void browse()),
  );
  main.append(actions);
  if (picking) main.append(pickerSection());
  if (message) main.append(el("p", "error", message));

  const label = el("label", "login");
  const box = el("input");
  box.type = "checkbox";
  box.checked = settings.launchAtLogin;
  box.addEventListener("change", async () => {
    const want = box.checked;
    rev++;
    try {
      await setLaunchAtLogin(want);
      settings.launchAtLogin = want;
      message = "";
    } catch (e) {
      box.checked = !want;
      message = errText(e);
      render();
    }
  });
  label.append(box, el("span", undefined, "Open Heron at login"));
  main.append(label);
  root.append(main);
}

async function init() {
  const seen = rev;
  try {
    const loaded = await getSettings();
    if (seen !== rev) return;
    settings = loaded;
  } catch (e) {
    if (seen !== rev) return;
    message = errText(e);
  }
  render();
}

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && picking) closePicker();
});

// The window is hidden and reused: Rust emits this each time it shows it.
void listen("settings-shown", () => {
  picking = false;
  query = "";
  message = "";
  void init();
});

void init();
