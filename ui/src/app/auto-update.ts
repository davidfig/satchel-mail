// Updating by itself (desktop app, Settings → General → Update automatically, 0083). Once
// the app has been left alone for the chosen time and nothing is in flight (no composer or
// dialog open, no reply being typed, no message left unsaved, no send waiting out its undo
// window), an update that has finished downloading is installed and the app restarts. Off
// unless turned on.
// No app imports, so tests can load it.

/** The choices offered: minutes without activity before updating; 0 is off. */
export const AUTO_UPDATE_CHOICES = [0, 5, 15, 30, 60] as const;
export type AutoUpdateMinutes = (typeof AUTO_UPDATE_CHOICES)[number];

/** Per device: only the desktop app has it, and each install updates on its own. */
const KEY = 'satchel.autoUpdate';
/** When this computer last updated by itself. */
const LAST_KEY = 'satchel.autoUpdate.last';
/** The least time between two updates done by itself, so one that doesn't take can't loop. */
export const AUTO_UPDATE_GAP_MS = 30 * 60_000;
/** How often the app looks whether it can update now. */
export const AUTO_UPDATE_TICK_MS = 60_000;

/** The chosen minutes (0: off). Anything unknown or unreadable is off. */
export function autoUpdateMinutes(): AutoUpdateMinutes {
  try {
    const v = Number(localStorage.getItem(KEY));
    return (AUTO_UPDATE_CHOICES as readonly number[]).includes(v) ? (v as AutoUpdateMinutes) : 0;
  } catch {
    return 0;
  }
}

export function setAutoUpdateMinutes(minutes: AutoUpdateMinutes) {
  try {
    localStorage.setItem(KEY, String(minutes));
  } catch {
    // No storage: the choice can't be kept, so it stays off.
  }
}

export interface AutoUpdateHost {
  now(): number;
  /** The chosen minutes without activity (0: off). */
  minutes(): number;
  /** When the person last did anything in the app. */
  lastActivity(): number;
  /** Why it can't update now (composer open, a send waiting...), or null. */
  busy(): string | null;
  /** The version downloaded and waiting to install, if any. */
  pending(): Promise<string | null>;
  /** Installs it and restarts. */
  apply(): Promise<void>;
  /** When this computer last updated by itself (null: never). */
  lastUpdate(): number | null;
  noteUpdate(at: number): void;
}

export type AutoUpdateOutcome = 'off' | 'active' | 'recent' | 'busy' | 'none' | 'updating';

/** Hosts with a look under way: a second look meanwhile does nothing. */
const inFlight = new WeakSet<AutoUpdateHost>();

/** One look: whether to update now, and doing it if so. */
export async function autoUpdateTick(host: AutoUpdateHost): Promise<AutoUpdateOutcome> {
  const minutes = host.minutes();
  if (minutes <= 0) return 'off';
  if (inFlight.has(host)) return 'busy';
  inFlight.add(host);
  try {
    return await look(host, minutes * 60_000);
  } finally {
    inFlight.delete(host);
  }
}

async function look(host: AutoUpdateHost, idleMs: number): Promise<AutoUpdateOutcome> {
  if (host.now() - host.lastActivity() < idleMs) return 'active';
  const last = host.lastUpdate();
  if (last !== null && host.now() - last < AUTO_UPDATE_GAP_MS) return 'recent';
  if (host.busy()) return 'busy';
  if (!(await host.pending())) return 'none';
  // Asked again after waiting on the host: a key pressed meanwhile puts it off.
  if (host.now() - host.lastActivity() < idleMs || host.busy()) return 'busy';
  host.noteUpdate(host.now());
  await host.apply();
  return 'updating';
}

export function storedLastUpdate(): number | null {
  try {
    const v = Number(localStorage.getItem(LAST_KEY));
    return Number.isFinite(v) && v > 0 ? v : null;
  } catch {
    return null;
  }
}

export function storeLastUpdate(at: number) {
  try {
    localStorage.setItem(LAST_KEY, String(at));
  } catch {
    // No storage: the gap isn't kept across the restart.
  }
}

/** Follows activity in the window (keys, pointer, wheel) and returns when the last one was. */
export function watchActivity(target: Window, now: () => number = Date.now): () => number {
  let last = now();
  const seen = () => (last = now());
  for (const type of ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart']) target.addEventListener(type, seen, { capture: true, passive: true });
  return () => last;
}
