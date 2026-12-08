// The chat panel (T6): a collapsible aside on the right of the main column,
// and the one place the conversation's state lives.
//
// v1 is not streaming: a send resolves when the run has finished, and the
// answer (with its tool calls) is what that resolves to. The panel therefore
// keeps no stream state; when T5 adds streaming it will listen for `chat_*`
// events here and reconcile by message id, which is why the history is reloaded
// from `get_chat_conversation` after each turn rather than grown in memory.
//
// The panel is re-rendered with `patch` while it's on screen, so a turn
// finishing never swaps a node out from under the pointer. The composer is the
// exception: it's built once and kept, because it holds the caret and what's
// half-typed.

import { h, icon, patch } from '../../lib/dom';
import { store } from '../../state';
import type { ChatConfigView, ChatMessage, ChatRun, ChatRunStatus } from '../../types/chat';
import { chatApi, type ChatSendResult } from './api';
import { renderComposer, type Composer } from './composer';
import { EN, errorCopy, runCopy, t } from './copy';
import { emptyConversation, loadFailed, notConfigured } from './empty';
import { renderMessage, renderNotice } from './message';
import { resetToolCards } from './tool-card';
import { openChatSettings } from './settings';
import { editDraft } from '../mail/composer';

/** localStorage keys: whether the panel is open, and how wide. */
export const CHAT_OPEN_KEY = 'satchel.chatOpen';
export const CHAT_WIDTH_KEY = 'satchel.chatWidth';

const MIN_WIDTH = 320;
const MAX_WIDTH = 440;
/** The width a first open gets, short of the contract's widest. */
export const DefaultChatWidth = 360;

/** The message just sent, before the server has it back: shown at once. */
interface Pending {
  text: string;
  at: string;
}

export class ChatPanel {
  root = h('aside.chat-panel', { 'aria-label': t(EN.panelTitle), hidden: true });
  /** Called when the panel opens or closes, for the shell's entry button. */
  onOpenChange: (() => void) | null = null;

  private conversationId: string | null = null;
  private messages: ChatMessage[] = [];
  /** The turn in progress, from Send until it finishes or is stopped. */
  private run: ChatRun | null = null;
  private pending: Pending | null = null;
  /** A send was cancelled while in flight: its late answer is dropped. */
  private dropped = false;
  private stopping = false;
  private config: ChatConfigView | null = null;
  private loading = false;
  private loadError: string | null = null;
  /** The last turn's failure, with the code that says what to offer. */
  private error: { code: string; message: string } | null = null;
  private composer: Composer;
  private logEl = h('div.chat-log', { role: 'log', 'aria-live': 'polite' });
  private open = false;
  private settingsOpen = false;

  constructor() {
    this.composer = renderComposer({
      send: (text) => void this.send(text),
      stop: () => void this.stop(),
    });
    // Escape closes the panel, unless a dialog took the key first (it marks
    // Escape handled). Focus must be in the panel for this to hear it.
    this.root.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented && !document.querySelector('.modal-backdrop')) {
        e.preventDefault();
        this.close();
      }
    });
    // Left open last time: open it again once the app has laid out, so it
    // doesn't take focus from the view the user left off in.
    if (readOpen()) requestAnimationFrame(() => void this.openPanel({ focus: false }));
  }

  // ---------------------------------------------------------------- open/close

  /** Shows the panel and loads its state, unless it's already loaded. */
  async openPanel(opts: { focus?: boolean } = {}) {
    this.open = true;
    this.root.hidden = false;
    writeOpen(true);
    this.render();
    if (!this.config && !this.loading) await this.load();
    if (opts.focus !== false) this.composer.textarea.focus();
    this.onOpenChange?.();
  }

  close() {
    this.open = false;
    this.root.hidden = true;
    writeOpen(false);
    this.onOpenChange?.();
  }

  toggle() {
    if (this.open) this.close();
    else void this.openPanel();
  }

  get isOpen() {
    return this.open;
  }

  // ---------------------------------------------------------------- loading

  private async load() {
    this.loading = true;
    this.loadError = null;
    this.render();
    try {
      this.config = await chatApi.getConfig();
    } catch (e) {
      this.loadError = e instanceof Error ? e.message : String(e);
      this.loading = false;
      this.render();
      return;
    }
    this.loading = false;
    this.render();
    if (this.configured()) await this.loadConversation();
  }

  /** The chat can run: there's a key and a model picked. */
  private configured(): boolean {
    return !!this.config?.has_api_key && !!this.config?.config.model;
  }

  private async loadConversation() {
    try {
      const list = await chatApi.listConversations();
      const next = list[0]?.id ?? null;
      // Cards keyed by call id stay open across redraws; a different
      // conversation's ids have nothing to do with these.
      if (next !== this.conversationId) resetToolCards();
      this.conversationId = next;
      this.messages = this.conversationId ? await chatApi.conversation(this.conversationId) : [];
      this.loadError = null;
    } catch (e) {
      this.loadError = e instanceof Error ? e.message : String(e);
    }
    this.render();
  }

  // ---------------------------------------------------------------- sending

  private async send(text: string) {
    if (!this.configured() || this.run) return;
    this.error = null;
    this.dropped = false;
    this.pending = { text, at: new Date().toISOString() };
    this.run = { run_id: '', conversation_id: this.conversationId ?? '', status: 'running' };
    this.render();

    let result: ChatSendResult;
    try {
      result = await chatApi.send(text, this.conversationId);
    } catch (e) {
      this.run = null;
      this.pending = null;
      this.error = { code: codeOf(e), message: e instanceof Error ? e.message : String(e) };
      this.render();
      return;
    }
    // Stopped while the answer was in flight: the answer is stale.
    if (this.dropped) {
      this.dropped = false;
      return;
    }
    this.pending = null;
    this.run = null;
    this.conversationId = result.conversation_id || this.conversationId;
    if (result.status !== 'done') this.error = { code: result.status, message: result.error?.message ?? '' };
    // The server's copy is the truth; the panel only ever shows what it read.
    if (this.conversationId) {
      try {
        this.messages = await chatApi.conversation(this.conversationId);
      } catch {
        // Reload failed: show what this turn returned, so the answer isn't lost.
        this.messages = [
          ...this.messages,
          { role: 'user', id: `local-${Date.now()}`, text, at: new Date().toISOString() },
          ...(result.message ? [result.message] : []),
        ];
      }
    }
    this.render();
  }

  private async stop() {
    if (!this.run || this.stopping) return;
    const conversationId = this.conversationId;
    this.stopping = true;
    // The UI stops now, not when the server gets round to it.
    this.run = null;
    this.pending = null;
    this.dropped = true;
    this.render();
    if (conversationId) {
      try {
        await chatApi.cancel(conversationId);
      } catch {
        // Cancelling is idempotent; a failed cancel is not worth a toast.
      }
    }
    this.stopping = false;
    this.render();
  }

  private async openSettings() {
    if (this.settingsOpen) return;
    this.settingsOpen = true;
    try {
      await openChatSettings({ onChange: (view) => { this.config = view; this.render(); } });
    } finally {
      this.settingsOpen = false;
    }
    // A model may have just been connected: load the conversation now.
    if (this.configured() && !this.messages.length && !this.loading) await this.loadConversation();
  }

  // ---------------------------------------------------------------- render

  render() {
    if (!this.open) return;
    const ready = this.configured();
    this.root.classList.toggle('configured', ready);
    patch(this.root,
      h('div.chat-head',
        h('div.chat-title', icon('sparkle', 16), h('span', t(EN.panelTitle))),
        h('span.spacer'),
        h('button.icon-btn', { title: t(EN.settingsFor), 'aria-label': t(EN.settings), on: { click: () => void this.openSettings() } }, icon('settings', 16)),
        h('button.icon-btn', { title: `${t(EN.closeChat)} (Esc)`, 'aria-label': t(EN.closeChat), on: { click: () => this.close() } }, icon('close', 16))),
      this.body(ready),
      this.composer.el,
    );
    this.composer.setState({ running: !!this.run, ready, stopping: this.stopping });
  }

  private body(ready: boolean): HTMLElement {
    if (this.loading && !this.config) return h('div.chat-body', h('div.chat-empty', h('p.muted', t(EN.loading))));
    if (!ready) {
      return this.config && !this.loadError
        ? h('div.chat-body', notConfigured(() => void this.openSettings()))
        : h('div.chat-body', loadFailed(this.loadError ?? t('Couldn’t load the chat.'), () => void this.load()));
    }
    if (this.loadError && !this.messages.length) return h('div.chat-body', loadFailed(this.loadError, () => void this.loadConversation()));
    return this.conversationBody();
  }

  private conversationBody(): HTMLElement {
    const items: HTMLElement[] = this.messages.map((m) => renderMessage(m, this.toolActions()));
    if (this.pending) items.push(renderMessage({ role: 'user', id: 'pending', text: this.pending.text, at: this.pending.at }));
    if (this.run) items.push(renderNotice(t(EN.thinking), 'info'));
    return h('div.chat-body', { 'aria-busy': String(!!this.run) },
      items.length ? this.fillLog(items) : emptyConversation(),
      this.error ? this.errorNotice() : null,
    );
  }

  /** The log is the same element every time, filled with `patch`, so a turn
   *  finishing keeps the scroll position and any expanded tool cards. */
  private fillLog(items: HTMLElement[]): HTMLElement {
    const el = this.logEl;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
    patch(el, items);
    if (atBottom || this.run) requestAnimationFrame(() => { el.scrollTop = el.scrollHeight; });
    return el;
  }

  private toolActions() {
    return {
      openDraft: (id: string) => void editDraft(id),
      viewSent: () => { this.close(); store.set({ view: 'mail', source: { kind: 'role', role: 'sent', label: 'Sent' }, selectedThread: null }); },
    };
  }

  /** The last turn's failure, with the one button that answers it. */
  private errorNotice(): HTMLElement {
    const { code, message } = this.error!;
    const copy = isRunStatus(code) ? runCopy(code, message) : errorCopy(code, message);
    const action = copy.action === 'settings'
      ? h('button.link', { title: t(EN.settingsFor), on: { click: () => void this.openSettings() } }, t(EN.settings))
      : copy.action === 'retry'
        ? h('button.link', { title: t(EN.retry), on: { click: () => void this.retry() } }, t(EN.retry))
        : copy.action === 'new-turn'
          ? h('button.link', { title: t(EN.newTurn), on: { click: () => this.dismissError() } }, t(EN.newTurn))
          : copy.action === 'stop'
            ? h('button.link', { title: t(EN.stop), on: { click: () => void this.stop() } }, t(EN.stop))
            : null;
    const dismiss = h('button.icon-btn', { title: t(EN.dismiss), 'aria-label': t(EN.dismiss), on: { click: () => this.dismissError() } }, icon('close', 14));
    const kind = code === 'limit' ? 'limit' : code === 'denied' ? 'denied' : 'error';
    const text = copy.detail ? `${t(copy.title)} ${copy.detail}` : t(copy.title);
    return renderNotice(text, kind, h('div.row.end', action, dismiss));
  }

  private dismissError() {
    this.error = null;
    this.render();
  }

  /** Says the last thing again, after a failure that lost it. */
  private async retry() {
    const last = [...this.messages].reverse().find((m) => m.role === 'user');
    const text = last?.role === 'user' ? last.text : '';
    this.error = null;
    this.render();
    if (text) await this.send(text);
  }
}

function isRunStatus(code: string): code is ChatRunStatus {
  return ['running', 'done', 'stopped', 'error', 'limit', 'denied'].includes(code);
}

function codeOf(e: unknown): string {
  const code = (e as { code?: unknown } | null)?.code;
  return typeof code === 'string' ? code : 'internal';
}

function readOpen(): boolean {
  try {
    return localStorage.getItem(CHAT_OPEN_KEY) === '1';
  } catch {
    return false;
  }
}

function writeOpen(open: boolean) {
  try {
    localStorage.setItem(CHAT_OPEN_KEY, open ? '1' : '0');
  } catch {
    /* remembering is a convenience */
  }
}

/** The saved width, clamped to what the panel may be. */
export function readChatWidth(): number {
  try {
    const v = Number(localStorage.getItem(CHAT_WIDTH_KEY));
    if (Number.isFinite(v) && v >= MIN_WIDTH) return Math.min(v, MAX_WIDTH);
  } catch {
    /* fall through */
  }
  return DefaultChatWidth;
}

export function writeChatWidth(px: number) {
  const width = Math.min(Math.max(Math.round(px), MIN_WIDTH), MAX_WIDTH);
  try {
    localStorage.setItem(CHAT_WIDTH_KEY, String(width));
  } catch {
    /* remembering is a convenience */
  }
  return width;
}
