import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

followSystemAccent();

const HIDE_AFTER_MS = 2000;
const el = document.getElementById("toast") as HTMLElement;
let timer: number | undefined;

function chime() {
  try {
    const audio = new Audio("/done.wav");
    audio.play().catch(() => {});
  } catch {
    // no audio available; the toast text is enough
  }
}

void listen<{ text: string; sound: boolean }>("toast", (e) => {
  el.textContent = e.payload.text;
  if (e.payload.sound) chime();
  window.clearTimeout(timer);
  timer = window.setTimeout(() => {
    void getCurrentWindow().hide();
  }, HIDE_AFTER_MS);
});
