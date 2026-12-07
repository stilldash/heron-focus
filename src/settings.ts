import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { mountSettings, settingsShown } from "./settings-view";

// macOS: Settings is its own window. Windows and Linux use main.ts.
followSystemAccent();

// The window is hidden and reused: Rust emits this each time it shows it.
void listen("settings-shown", settingsShown);

mountSettings(document.getElementById("app") as HTMLElement);
