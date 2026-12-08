// The chat's one door to the backend. Every command name, argument name and
// default the UI fills in lives here, so a change to T1/T4's shapes is a change
// to this file alone: the views only ever see `ui/src/types/chat.ts` types.
//
// T1 (configuration and the key) has landed; T4 (the run loop and
// conversations) is still in flight. The adapter accepts what they send and
// fills in the one optional field T1 doesn't carry yet (the write allow-list),
// so the panel and the settings dialog work against mock data now and against
// the real backend without a view change.

import { transport } from '../../transport';
import { SETTINGS_WRITE_ALLOWLIST, defaultChatConfig } from './limits';
import type {
  ChatConfig,
  ChatConfigView,
  ChatConversation,
  ChatLimits,
  ChatMessage,
  ChatRun,
  ChatToolCategory,
} from '../../types/chat';

/** What a test connection may pass without saving it. The key in
 *  `api_key_override` is sent and never stored. */
export interface ListModelsArgs {
  base_url_override?: string;
  api_key_override?: string;
}

/** What `chat_send` resolves to. The contract returns the run; some shapes
 *  bundle the final message with it as well. */
export interface ChatSendResult extends ChatRun {
  message?: ChatMessage;
}

const call = <T>(cmd: string, args?: unknown) => transport.invoke<T>(cmd, args);

/** A configuration with every field present: a partial or older shape reads
 *  with the safe defaults (send off) instead of showing blanks. */
export function normalizeConfig(config: Partial<ChatConfig> | null | undefined): ChatConfig {
  const base = defaultChatConfig();
  if (!config) return base;
  const tools = { ...base.tools };
  for (const [k, v] of Object.entries(config.tools ?? {}) as [ChatToolCategory, boolean][]) {
    if (k in tools) tools[k] = !!v;
  }
  return {
    ...base,
    ...config,
    models: (config.models ?? []).map((m) => ({ id: m.id, label: m.label ?? m.id, permission: m.permission ?? 'read_only' })),
    tools,
    limits: normalizeLimits({ ...base.limits, ...(config.limits ?? {}) }),
  };
}

/** Limits whole and positive, as the number inputs produce. */
export function normalizeLimits(limits: ChatLimits): ChatLimits {
  const out = { ...limits };
  for (const k of Object.keys(out) as (keyof ChatLimits)[]) out[k] = Math.max(1, Math.round(Number(out[k]) || 0));
  return out;
}

/** The one place T1's view is completed for the views: the write allow-list,
 *  which T1 doesn't send yet, falls back to 0090 §4's list. */
export function ready(view: ChatConfigView): ChatConfigView {
  return {
    ...view,
    config: normalizeConfig(view.config),
    settings_write_allowlist: view.settings_write_allowlist ?? SETTINGS_WRITE_ALLOWLIST.map((f) => f.key),
  };
}

export const chatApi = {
  async getConfig(): Promise<ChatConfigView> {
    return ready(await call<ChatConfigView>('get_chat_config'));
  },

  async setConfig(config: ChatConfig): Promise<ChatConfigView> {
    return ready(await call<ChatConfigView>('set_chat_config', { config: normalizeConfig(config) }));
  },

  async setApiKey(apiKey: string): Promise<ChatConfigView> {
    return ready(await call<ChatConfigView>('set_chat_api_key', { api_key: apiKey.trim() }));
  },

  async clearApiKey(): Promise<ChatConfigView> {
    return ready(await call<ChatConfigView>('clear_chat_api_key'));
  },

  /** The models the provider offers, for the model list and "Test connection". */
  async listModels(args: ListModelsArgs = {}): Promise<string[]> {
    const q: Record<string, string> = {};
    if (args.base_url_override) q.base_url_override = args.base_url_override;
    if (args.api_key_override) q.api_key_override = args.api_key_override;
    return (await call<{ models: string[] }>('list_chat_models', q)).models;
  },

  /** One turn. Not streaming in v1: this resolves when the run has finished. */
  send: (text: string, conversationId: string | null) =>
    call<ChatSendResult>('chat_send', conversationId ? { conversation_id: conversationId, text } : { text }),

  /** Idempotent: cancelling a run that already stopped is not an error. */
  cancel: (conversationId: string) => call<{ ok: boolean }>('chat_cancel', { conversation_id: conversationId }),

  async conversation(conversationId: string): Promise<ChatMessage[]> {
    return (await call<{ messages: ChatMessage[] }>('get_chat_conversation', { conversation_id: conversationId })).messages;
  },

  async listConversations(): Promise<ChatConversation[]> {
    return (await call<{ conversations: ChatConversation[] }>('list_chat_conversations')).conversations;
  },
};
