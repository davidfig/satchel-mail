// Mirrors crates/api/src/chat.rs. Keep in sync when the schema changes.

/**
 * What a tool can do, as an on/off switch the user controls (0090 §2).
 * The key order here is the order settings shows them.
 */
export type ChatToolCategory =
  | 'read'
  | 'mail_write'
  | 'compose'
  | 'send'
  | 'settings_read'
  | 'settings_write'
  | 'calendar'
  | 'contacts';

/** How much a configured model is trusted by the UI. Not a security boundary. */
export type ChatModelPermission = 'read_only' | 'standard' | 'full';

/** A model offered by the configured endpoint. */
export interface ChatModel {
  /** The model id sent upstream (`gpt-4.1`, `llama3`, …). */
  id: string;
  /** What to show in settings; the id when null. */
  label?: string | null;
  permission: ChatModelPermission;
}

/** The chat's own network proxy (0090 §7); independent of any account. */
export type ChatProxy =
  | { kind: 'http'; host: string; port: number; username?: string | null }
  | { kind: 'socks5'; host: string; port: number; username?: string | null };

/**
 * Which tool categories are on. `send` and `settings_write` are off until the
 * user turns them on.
 */
export type ChatTools = Record<ChatToolCategory, boolean>;

/** Per-turn limits (0090 §9). The user may lower these; hard_limits is the ceiling. */
export interface ChatLimits {
  tool_calls_per_turn: number;
  round_trips_per_turn: number;
  tool_calls_per_minute: number;
  max_input_tokens: number;
  max_output_tokens: number;
  tokens_per_turn_in: number;
  tokens_per_turn_out: number;
  tool_result_chars: number;
  sends_per_hour: number;
}

/** The chat's configuration; never synced (0090 §6). */
export interface ChatConfig {
  /** OpenAI-shaped endpoint; empty until the user sets one. */
  base_url: string;
  models: ChatModel[];
  /** The selected model's id. */
  model: string | null;
  /** The user's own system prompt; the safety note is prepended by code. */
  system_prompt: string;
  tools: ChatTools;
  /** v1 does not stream; the field exists so the UI can show why it's off. */
  streaming: boolean;
  proxy: ChatProxy | null;
  /** Ask before the chat sends mail. Off by default. */
  confirm_send: boolean;
  limits: ChatLimits;
}

/**
 * What `get_chat_config` and the other configuration commands return.
 * The API key never appears here: only whether one is stored and its hint.
 */
export interface ChatConfigView {
  config: ChatConfig;
  has_api_key: boolean;
  /** The last four characters of the key, when it is long enough. */
  api_key_hint: string | null;
  /** The read-only safety note the chat always prepends (0090 §5). */
  safety_note: string;
  /** The fixed ceilings for `config.limits`, for the UI to validate. */
  hard_limits: ChatLimits;
}
