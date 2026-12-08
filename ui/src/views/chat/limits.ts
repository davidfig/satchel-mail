// The chat's limits, defaults and validation (0090 §9).
//
// The defaults are what a new configuration starts with. The hard caps are
// what the backend enforces; the UI checks the same numbers so a value over
// one is caught before it's sent, and the backend stays the final word (the
// caps it returns in `hard_limits` replace these).

import type { ChatConfig, ChatLimits } from '../../types/chat';

/** 0090 §9's defaults. */
export const DEFAULT_LIMITS: ChatLimits = {
  tool_calls_per_turn: 12,
  round_trips_per_turn: 8,
  tool_calls_per_minute: 30,
  max_input_tokens: 32_000,
  max_output_tokens: 4_096,
  tokens_per_turn_in: 100_000,
  tokens_per_turn_out: 8_000,
  tool_result_chars: 8_000,
  sends_per_hour: 10,
};

/** 0090 §9's hard caps, for when the backend doesn't send them yet. */
export const HARD_LIMITS: ChatLimits = {
  tool_calls_per_turn: 50,
  round_trips_per_turn: 20,
  tool_calls_per_minute: 120,
  max_input_tokens: 131_072,
  max_output_tokens: 16_384,
  tokens_per_turn_in: 400_000,
  tokens_per_turn_out: 400_000,
  tool_result_chars: 32_000,
  sends_per_hour: 60,
};

export interface LimitField {
  key: keyof ChatLimits;
  label: string;
  /** The smallest useful value, so a 0 (which would turn a limit off) can't be saved. */
  min: number;
}

/** The order the limits are shown in, and how each reads. */
export const LIMIT_FIELDS: LimitField[] = [
  { key: 'tool_calls_per_turn', label: 'Tool calls per turn', min: 1 },
  { key: 'round_trips_per_turn', label: 'Model round-trips per turn', min: 1 },
  { key: 'tool_calls_per_minute', label: 'Tool calls per minute', min: 1 },
  { key: 'max_input_tokens', label: 'Input tokens per request', min: 1_024 },
  { key: 'max_output_tokens', label: 'Output tokens per request', min: 256 },
  { key: 'tokens_per_turn_in', label: 'Input tokens per turn', min: 1_024 },
  { key: 'tokens_per_turn_out', label: 'Output tokens per turn', min: 1_024 },
  { key: 'tool_result_chars', label: 'Characters per tool result', min: 500 },
  { key: 'sends_per_hour', label: 'Sends per hour', min: 1 },
];

/** Why a limit can't be saved, keyed by the field; empty when they all can.
 *  The messages are codes, not sentences, so the view translates them. */
export function limitErrors(limits: ChatLimits, hard: ChatLimits): Partial<Record<keyof ChatLimits, string>> {
  const out: Partial<Record<keyof ChatLimits, string>> = {};
  for (const { key, min } of LIMIT_FIELDS) {
    const v = limits[key];
    if (!Number.isInteger(v) || v < min) out[key] = `at-least:${min.toLocaleString()}`;
    else if (v > hard[key]) out[key] = `at-most:${hard[key].toLocaleString()}`;
  }
  return out;
}

/** A `limitErrors` code as the sentence shown under its input. */
export function limitErrorText(code: string): string {
  const [kind, value] = code.split(':');
  return kind === 'at-most' ? `Must be at most ${value}.` : `Must be at least ${value}.`;
}

/** What `settings_write` may change (0090 §4). The backend sends the real
 *  list; this one is only for showing it before it does. */
export const SETTINGS_WRITE_ALLOWLIST: { key: string; label: string }[] = [
  { key: 'theme', label: 'Appearance' },
  { key: 'notify_new_mail', label: 'New-mail notifications' },
  { key: 'poll_interval_secs', label: 'Check interval' },
  { key: 'load_remote_images', label: 'Remote images' },
  { key: 'remote_image_senders', label: 'Senders allowed remote images' },
  { key: 'look_up_places', label: 'Place lookups' },
  { key: 'calendar_alerts', label: 'Calendar alerts' },
  { key: 'default_alert_minutes', label: 'Default event alert' },
];

/** Shown above the prompt editor until the backend sends the real note.
 *  Deliberately not the note itself: that text is a code constant. */
export const SAFETY_NOTE_FALLBACK =
  'Satchel puts its own safety note in front of this prompt, and it can’t be edited here. Its exact wording comes from the app, not from this setting.';

/** A configuration as a new install starts it: nothing connected, the
 *  dangerous categories off (0090 §2), and the limits at their defaults. */
export function defaultChatConfig(): ChatConfig {
  return {
    base_url: '',
    models: [],
    model: null,
    system_prompt: '',
    tools: {
      read: true,
      mail_write: true,
      compose: true,
      settings_read: true,
      send: false,
      settings_write: false,
      calendar: false,
      contacts: false,
    },
    streaming: false,
    proxy: null,
    confirm_send: false,
    limits: { ...DEFAULT_LIMITS },
  };
}

/** A base URL the chat can reach the model at: http(s), no trailing slash. */
export function cleanBaseUrl(value: string): string {
  return value.trim().replace(/\/+$/, '');
}

export function validBaseUrl(value: string): boolean {
  return /^https?:\/\/[^\s/]+/i.test(cleanBaseUrl(value));
}
