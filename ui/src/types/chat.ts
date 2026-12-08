// Mirrors crates/api/src/chat.rs (T1) and T4's conversation shapes. Keep in
// sync when the schema changes.

import type { ApiError } from './events';
import type { Id, ISODate } from './common';

export type ChatToolCategory =
  | 'read'
  | 'mail_write'
  | 'compose'
  | 'send'
  | 'settings_read'
  | 'settings_write'
  | 'calendar'
  | 'contacts';

/** How much a configured model is trusted by the UI. Not a security boundary:
 *  the tool categories are. */
export type ChatModelPermission = 'read_only' | 'standard' | 'full';

export interface ChatModel {
  /** The model id sent upstream (`gpt-4.1`, `llama3`, …). */
  id: string;
  /** What to show in settings; the id when absent. */
  label?: string | null;
  permission: ChatModelPermission;
}

/** The chat's own network proxy (0090 §7); independent of any account. */
export type ChatProxy =
  | { kind: 'http'; host: string; port: number; username?: string | null }
  | { kind: 'socks5'; host: string; port: number; username?: string | null };

/** Which tool categories are on. */
export type ChatTools = Record<ChatToolCategory, boolean>;

/** Per-turn limits (0090 §9). The user may lower these; `hard_limits` is the ceiling. */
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

/** What `get_chat_config` and the other configuration commands return. The
 *  API key never appears here: only whether one is stored and its hint. */
export interface ChatConfigView {
  config: ChatConfig;
  has_api_key: boolean;
  /** The last four characters of the key, when it is long enough. */
  api_key_hint: string | null;
  /** The read-only safety note the chat always prepends (0090 §5). */
  safety_note: string;
  /** The fixed ceilings for `config.limits`, for the UI to validate. */
  hard_limits: ChatLimits;
  /** The fields `settings_write` may change (0090 §4). Not sent by T1 yet;
   *  the dialog falls back to 0090's list. */
  settings_write_allowlist?: string[];
}

export type ChatRunStatus = 'running' | 'done' | 'stopped' | 'error' | 'limit' | 'denied';

/** What a send or draft tool left behind, so its card can offer a way to it.
 *  Optional until T9 fills it in. */
export type ChatToolResult =
  | { kind: 'draft'; draft_id: Id; message_id?: Id }
  | { kind: 'sent'; op_id?: Id; thread_id?: Id; message_id?: Id };

export interface ChatToolCall {
  call_id: string;
  name: string;
  category: ChatToolCategory;
  /** `denied` means its category is off or it isn't in the tools. */
  status: 'running' | 'ok' | 'denied' | 'error';
  /** Already shortened and redacted by the core; safe to show. */
  args_summary: Record<string, string | number | boolean | null>;
  /** Already shortened by the core; plain text. */
  result_summary: string | null;
  duration_ms: number | null;
  /** What a send or draft left behind, when the core says. */
  result?: ChatToolResult | null;
}

export interface ChatUserMessage {
  role: 'user';
  id: string;
  text: string;
  at: ISODate;
}

export interface ChatAssistantMessage {
  role: 'assistant';
  id: string;
  text: string;
  at: ISODate;
  tool_calls: ChatToolCall[];
  /** Streaming is v1.1; a partial answer is marked until it's complete. */
  partial?: boolean;
}

export interface ChatSystemNotice {
  role: 'system_notice';
  id: string;
  text: string;
  at: ISODate;
  kind: 'error' | 'limit' | 'denied' | 'info';
}

export type ChatMessage = ChatUserMessage | ChatAssistantMessage | ChatSystemNotice;

/** `chat_send`'s answer: the turn as it ended. The final message comes from
 *  `get_chat_conversation`, which the panel reads after every turn. */
export interface ChatRun {
  run_id: string;
  conversation_id: string;
  status: ChatRunStatus;
  error?: { code: ApiError['code']; message: string };
  /** The assistant message this turn ended on; optional if T4 names it differently. */
  message_id?: string;
}

export interface ChatConversation {
  id: Id;
  title: string;
  updated_at: ISODate;
}
