import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { closeStats } from "./api";
import { mountStats, showStatsDay } from "./stats-view";

// macOS: Statistics is its own window. Windows and Linux use main.ts.
followSystemAccent();

window.addEventListener("keydown", (e) => {
  if (e.metaKey && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === "w") {
    e.preventDefault();
    void closeStats();
  }
});

// Rust emits this each time it shows the window; a date selects that day.
void listen<string | null>("stats-open", (e) => showStatsDay(e.payload));

mountStats(document.getElementById("app") as HTMLElement);
