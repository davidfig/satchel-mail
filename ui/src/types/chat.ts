// Mirrors crates/api/src/chat.rs (T1/T4). Keep in sync when the schema changes.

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

/** How much a model is allowed to do. Not a security boundary: the tool
 *  category switches are. Only affects the UX and which tools are offered. */
export type ChatModelPermission = 'read_only' | 'standard' | 'full';

export interface ChatModel {
  /** The model's id at the provider. */
  id: string;
  /** What to show; the id when absent. */
  label?: string;
  permission: ChatModelPermission;
}

/** The proxy the chat reaches the model through (0089's shape; chat uses its own). */
export type ChatProxyConfig =
  | { kind: 'http'; host: string; port: number; username?: string | null }
  | { kind: 'socks5'; host: string; port: number; username?: string | null };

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
  base_url: string;
  models: ChatModel[];
  /** The selected model's id; null before one is picked. */
  model: string | null;
  /** The user's own prompt. The safety note is not here: the backend always
   *  puts it in front. */
  system_prompt: string;
  tools: Record<ChatToolCategory, boolean>;
  /** v1 is not streaming; the field is here for v1.1. */
  streaming: boolean;
  proxy: ChatProxyConfig | null;
  /** Ask before each send; optional and off by default. */
  confirm_send: boolean;
  limits: ChatLimits;
}

/** What GetChatConfig returns: the configuration plus a redacted key status. */
export interface ChatConfigView {
  config: ChatConfig;
  has_api_key: boolean;
  /** The key's last four characters; null when the key is too short. */
  api_key_hint: string | null;
  /** The hard caps the UI validates against. Optional until T1 ships. */
  hard_limits?: ChatLimits;
  /** The read-only safety note the backend always puts in front of the
   *  prompt. Optional until T1 ships; the UI then shows its fallback. */
  safety_note?: string;
  /** The fields `settings_write` may change. Optional until T1 ships. */
  settings_write_allowlist?: string[];
}

/** A ChatConfigView with the fields the UI needs, after the adapter fills in
 *  defaults for the ones the backend may not send yet. */
export interface ChatConfigReady extends ChatConfigView {
  hard_limits: ChatLimits;
  safety_note: string;
  settings_write_allowlist: string[];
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

export interface ChatRun {
  run_id: string;
  conversation_id: string;
  status: ChatRunStatus;
  error?: { code: ApiError['code']; message: string };
}

export interface ChatConversation {
  id: Id;
  title: string;
  updated_at: ISODate;
}
