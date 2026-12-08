// One message in the chat log: the user's question, the model's answer with
// its tool calls, or a notice the app adds (a failure, a limit, a stop).
//
// Model output is text and only text: it goes through `textContent` (`h('p')`
// with a string child), never `innerHTML`. Links in it are not made clickable.

import { h, icon } from '../../lib/dom';
import { EN, t } from './copy';
import { renderToolCall, toolSummary, type ToolActions } from './tool-card';
import type { ChatAssistantMessage, ChatMessage } from '../../types/chat';

/** The bubble the user's own words go in. */
export function renderUserMessage(text: string, at: string): HTMLElement {
  return h('div.msg.user', { dataset: { role: 'user' } },
    h('div.bubble', text),
    h('time.msg-time', { datetime: at, title: new Date(at).toLocaleString() }, new Date(at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })),
  );
}

/** The model's answer. Its tool calls sit above the text, in the order they ran. */
export function renderAssistantMessage(m: ChatAssistantMessage, actions?: ToolActions): HTMLElement {
  const calls = m.tool_calls ?? [];
  const text = m.text?.trim();
  return h('div.msg.assistant', { dataset: { role: 'assistant', id: m.id } },
    calls.length > 0 && h('div.msg-tools', { 'aria-label': toolSummary(calls) }, calls.map((c) => renderToolCall(c, actions))),
    text
      ? h('div.bubble.model', ...paragraphs(text))
      : m.partial
        ? h('div.bubble.model.muted', t(EN.thinking))
        : h('div.bubble.model.muted', t(EN.noReply)),
    m.partial && h('span.small.muted', t(EN.writing)),
  );
}

/** A short line the app adds: an error with a way out, a limit, a notice. */
export function renderNotice(text: string, kind: 'error' | 'limit' | 'denied' | 'info', action?: HTMLElement): HTMLElement {
  const ic = kind === 'info' ? 'info' : kind === 'error' ? 'warning' : kind === 'limit' ? 'clock' : 'lock';
  return h(`div.msg.notice.${kind}`, { role: kind === 'error' ? 'alert' : undefined, dataset: { role: 'system_notice' } },
    icon(ic, 14),
    h('div.grow', text),
    action ?? null,
  );
}

/** Splits on blank lines into paragraphs, keeping single newlines inside one.
 *  Text is set with `textContent`, so nothing in it is markup. */
function paragraphs(text: string): HTMLElement[] {
  return text.split(/\n{2,}/).map((block) => h('p', block));
}

/** Any message, by its role. */
export function renderMessage(m: ChatMessage, actions?: ToolActions): HTMLElement {
  switch (m.role) {
    case 'user':
      return renderUserMessage(m.text, m.at);
    case 'assistant':
      return renderAssistantMessage(m, actions);
    default:
      return renderNotice(m.text, m.kind);
  }
}
