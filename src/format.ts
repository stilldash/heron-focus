// Pure formatting and calendar helpers shared by the panel and the Statistics
// window. No Tauri imports, so this file stays trivially testable.

/** Bar value label: "" under 1 min, "40m" under 1 h, else hours with one
 * decimal and a trailing ".0" dropped: "1.5h", "2h". */
export function shortHours(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  if (s < 60) return "";
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  const h = (Math.round((s / 3600) * 10) / 10).toFixed(1);
  return `${h.endsWith(".0") ? h.slice(0, -2) : h}h`;
}

/** Whole minutes as "45 min", "3 h", "14 h 20 min". */
export function duration(secs: number): string {
  const m = Math.max(0, Math.floor(secs / 60));
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 === 0 ? `${h} h` : `${h} h ${m % 60} min`;
}

/** Spoken form for VoiceOver: "1 hour 10 minutes", "45 minutes", "no focus". */
export function spokenDuration(secs: number): string {
  const m = Math.max(0, Math.floor(secs / 60));
  if (m === 0) return "no focus";
  const h = Math.floor(m / 60);
  const rest = m % 60;
  const parts: string[] = [];
  if (h > 0) parts.push(`${h} ${h === 1 ? "hour" : "hours"}`);
  if (rest > 0) parts.push(`${rest} ${rest === 1 ? "minute" : "minutes"}`);
  return parts.join(" ");
}

/** Seconds since local midnight as "10:05"; 86400 is "24:00". */
export function clockOfDay(secs: number): string {
  const m = Math.floor(Math.max(0, secs) / 60);
  return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}

/* ---------- calendar dates as "YYYY-MM-DD" ---------- */

export const WEEKDAYS = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
];
const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

/** Calendar arithmetic in UTC, so DST never shifts a date. */
function toUtc(iso: string): Date {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d));
}

function fromUtc(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

/** Today's local date. */
export function localToday(): string {
  const d = new Date();
  return fromUtc(new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())));
}

export function addDays(iso: string, n: number): string {
  const d = toUtc(iso);
  d.setUTCDate(d.getUTCDate() + n);
  return fromUtc(d);
}

/** 0 = Monday … 6 = Sunday. */
export function weekdayIndex(iso: string): number {
  return (toUtc(iso).getUTCDay() + 6) % 7;
}

export function mondayOf(iso: string): string {
  return addDays(iso, -weekdayIndex(iso));
}

const day = (iso: string) => toUtc(iso).getUTCDate();
const month = (iso: string) => MONTHS[toUtc(iso).getUTCMonth()];
const shortMonth = (iso: string) => month(iso).slice(0, 3);

/** "23 – 29 Nov", or "28 Nov – 4 Dec" across months. */
export function weekTitle(monday: string): string {
  const sunday = addDays(monday, 6);
  return shortMonth(monday) === shortMonth(sunday)
    ? `${day(monday)} – ${day(sunday)} ${shortMonth(sunday)}`
    : `${day(monday)} ${shortMonth(monday)} – ${day(sunday)} ${shortMonth(sunday)}`;
}

/** "Wed 25 Nov". */
export function dayTitle(iso: string): string {
  return `${WEEKDAYS[weekdayIndex(iso)].slice(0, 3)} ${day(iso)} ${shortMonth(iso)}`;
}

/** "Wednesday 25 November". */
export function longDay(iso: string): string {
  return `${WEEKDAYS[weekdayIndex(iso)]} ${day(iso)} ${month(iso)}`;
}

export interface WallRange {
  /** Local wall-clock times, e.g. "10:05"; the next midnight is "24:00". */
  from: string;
  to: string;
  /** Wall-clock minute of the day, 0…1440, for placing on a 24 h axis. */
  fromMinute: number;
  toMinute: number;
  /** Real minutes between the two shown (floored) times, so the label agrees with the range. */
  minutes: number;
}

/**
 * An interval given as real seconds since local midnight of `dateIso`
 * (as Rust sends it) turned into local wall-clock times. On a DST day the
 * offsets are not wall-clock times, so go through a real instant.
 */
export function wallClockRange(dateIso: string, fromSecs: number, toSecs: number): WallRange {
  const [y, m, d] = dateIso.split("-").map(Number);
  const midnight = new Date(y, m - 1, d).getTime();
  const at = (secs: number) => {
    const absMinute = Math.floor((midnight + secs * 1000) / 60000);
    const t = new Date(absMinute * 60000);
    const sameDay = t.getFullYear() === y && t.getMonth() === m - 1 && t.getDate() === d;
    const minute = sameDay ? t.getHours() * 60 + t.getMinutes() : 1440;
    return { absMinute, minute, label: clockOfDay(minute * 60) };
  };
  const a = at(fromSecs);
  const b = at(toSecs);
  return {
    from: a.label,
    to: b.label,
    fromMinute: a.minute,
    toMinute: b.minute,
    minutes: b.absMinute - a.absMinute,
  };
}
