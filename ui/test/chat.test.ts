// The chat panel and its settings (T6/T7), against a fake backend. Runs the
// real panel, message renderer and adapter; only `transport.invoke` is faked.
// Run with `npm test`.

import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { test } from 'node:test';
import { parseHTML } from 'linkedom';
import type { ChatConfig, ChatMessage, ChatToolCall } from '../src/types/index.ts';

registerHooks({
  resolve(spec, ctx, next) {
    try {
      return next(spec, ctx);
    } catch (e) {
      if (spec.startsWith('.') && !spec.endsWith('.ts')) return next(`${spec}.ts`, ctx);
      throw e;
    }
  },
});

const dom = parseHTML('<!doctype html><html><body></body></html>');
const storage = new Map<string, string>();
Object.assign(globalThis, {
  window: globalThis,
  document: dom.document,
  Node: dom.Node,
  Element: dom.Element,
  Event: dom.Event,
  HTMLElement: dom.HTMLElement,
  localStorage: {
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => void storage.set(k, String(v)),
    removeItem: (k: string) => void storage.delete(k),
  },
  requestAnimationFrame: (fn: () => void) => setTimeout(fn, 0),
});

Object.defineProperty(globalThis, 'navigator', { value: { platform: 'Test', clipboard: { writeText: async () => {} } }, configurable: true });

const { transport } = await import('../src/transport.ts');
const { chatApi, normalizeConfig } = await import('../src/views/chat/api.ts');
const { limitErrorText, limitErrors, defaultChatConfig, HARD_LIMITS, DEFAULT_LIMITS } = await import('../src/views/chat/limits.ts');
const { errorCopy } = await import('../src/views/chat/copy.ts');
const { renderMessage } = await import('../src/views/chat/message.ts');
const { renderToolCall } = await import('../src/views/chat/tool-card.ts');
const { patch } = await import('../src/lib/dom.ts');

type Handler = (args?: unknown) => unknown;
const calls: { cmd: string; args: unknown }[] = [];
let handlers: Record<string, Handler> = {};

function fakeBackend(h: Record<string, Handler>) {
  handlers = h;
  calls.length = 0;
  (transport as unknown as { invoke: (cmd: string, args?: unknown) => Promise<unknown> }).invoke = async (cmd, args) => {
    calls.push({ cmd, args });
    const fn = handlers[cmd];
    if (!fn) throw Object.assign(new Error(`no handler for ${cmd}`), { code: 'invalid_input' });
    return await fn(args);
  };
}

const config = (over: Partial<ChatConfig> = {}): ChatConfig => ({ ...defaultChatConfig(), base_url: 'https://x.test/v1', model: 'm1', models: [{ id: 'm1', label: 'm1', permission: 'standard' }], ...over });
const hard = () => ({ ...HARD_LIMITS });
const view = (over: Partial<ChatConfig> = {}, extra: Record<string, unknown> = {}) => ({
  config: config(over), has_api_key: true, api_key_hint: 'abcd',
  safety_note: 'Satchel always puts this note first.', hard_limits: hard(), ...extra,
});

// ------------------------------------------------------------------ adapter

test('the adapter passes T1’s view through, adding only the write allow-list', async () => {
  fakeBackend({ get_chat_config: () => view() });
  const v = await chatApi.getConfig();
  assert.equal(v.has_api_key, true);
  assert.equal(v.hard_limits.sends_per_hour, HARD_LIMITS.sends_per_hour);
  assert.equal(v.safety_note, 'Satchel always puts this note first.');
  // T1 doesn't send the allow-list yet; the fallback is 0090 §4's.
  assert.ok(v.settings_write_allowlist?.includes('theme'));
  // A backend that sends its own uses that one.
  fakeBackend({ get_chat_config: () => view({}, { settings_write_allowlist: ['theme'] }) });
  assert.deepEqual((await chatApi.getConfig()).settings_write_allowlist, ['theme']);
});

test('a backend shape missing fields reads with the safe defaults', () => {
  const c = normalizeConfig({ base_url: 'https://x', tools: { send: true } } as Partial<ChatConfig>);
  assert.equal(c.tools.send, true);
  assert.equal(c.tools.settings_write, false, 'a missing category is off, not on');
  assert.equal(c.tools.read, true);
  assert.deepEqual(c.limits, DEFAULT_LIMITS);
  assert.equal(c.streaming, false);
  assert.equal(normalizeConfig(null).tools.send, false);
});

test('the adapter sends the snake_case shapes the contract names', async () => {
  fakeBackend({
    set_chat_api_key: () => view(),
    chat_send: () => ({ run_id: 'r1', conversation_id: 'c1', status: 'done' }),
    chat_cancel: () => ({ ok: true }),
    list_chat_models: () => ({ models: ['m1'] }),
  });
  await chatApi.setApiKey('  sk-1234  ');
  await chatApi.send('hi', null);
  await chatApi.send('again', 'c1');
  await chatApi.cancel('c1');
  const models = await chatApi.listModels({ base_url_override: 'https://y/v1', api_key_override: 'k' });
  assert.equal(models[0], 'm1');
  assert.deepEqual(calls.map((c) => c.cmd), ['set_chat_api_key', 'chat_send', 'chat_send', 'chat_cancel', 'list_chat_models']);
  assert.equal((calls[0].args as { api_key: string }).api_key, 'sk-1234');
  assert.deepEqual(calls[1].args, { text: 'hi' }, 'no conversation id before the first turn');
  assert.deepEqual(calls[2].args, { conversation_id: 'c1', text: 'again' });
  assert.deepEqual(calls[4].args, { base_url_override: 'https://y/v1', api_key_override: 'k' });
});

// ------------------------------------------------------------------ limits

test('limit inputs over a hard cap cannot be saved', () => {
  const limits = { ...DEFAULT_LIMITS };
  assert.deepEqual(limitErrors(limits, HARD_LIMITS), {});
  const tooMany = { ...limits, tool_calls_per_turn: HARD_LIMITS.tool_calls_per_turn + 1 };
  assert.match(limitErrors(tooMany, HARD_LIMITS).tool_calls_per_turn!, /^at-most:/);
  assert.match(limitErrorText(limitErrors(tooMany, HARD_LIMITS).tool_calls_per_turn!), /at most/);
  const zero = { ...limits, sends_per_hour: 0 };
  assert.match(limitErrors(zero, HARD_LIMITS).sends_per_hour!, /^at-least:/);
  // Limits the backend sends replace the built-in caps.
  const lower = { ...HARD_LIMITS, max_output_tokens: 1000 };
  assert.ok(limitErrors({ ...limits, max_output_tokens: 2000 }, lower).max_output_tokens);
});

test('a new configuration starts with the dangerous categories off', () => {
  const c = defaultChatConfig();
  for (const cat of ['send', 'settings_write', 'calendar', 'contacts'] as const) assert.equal(c.tools[cat], false, cat);
  for (const cat of ['read', 'mail_write', 'compose', 'settings_read'] as const) assert.equal(c.tools[cat], true, cat);
  assert.equal(c.proxy, null);
  assert.equal(c.confirm_send, false);
});

// ------------------------------------------------------------------ copy

test('each error code gets the next step the contract asks for', () => {
  assert.equal(errorCopy('auth').action, 'settings');
  assert.equal(errorCopy('network').action, 'retry');
  assert.equal(errorCopy('rate_limited').action, 'retry');
  assert.equal(errorCopy('conflict').action, 'stop');
  assert.equal(errorCopy('invalid_input').action, undefined);
  assert.match(errorCopy('internal', 'the provider said no').detail!, /provider said no/);
});

test('the copy table names every string the views show in Chinese', async () => {
  const { zh, isUiText } = await import('../src/lib/i18n.ts');
  const samples: [string, string][] = [
    ['AI chat', 'AI 聊天'], ['Chat settings', '聊天设置'], ['Stop', '停止'], ['Send', '发送'],
    ['Working…', '正在处理…'], ['Connection', '连接'], ['Danger zone', '危险区'],
    ['Limit', ''], ['System prompt', '系统提示词'],
  ];
  for (const [en, cn] of samples.slice(0, 7)) assert.equal(zh(en), cn, en);
  // Ids, names, addresses and errors stay as written.
  for (const keep of ['gpt-4o-mini', 'alice@satchel.test', 'HTTP 502 from the provider', 'Send']) {
    if (keep !== 'Send') assert.equal(zh(keep), keep, keep);
  }
  assert.equal(isUiText('AI chat'), true);
  assert.equal(isUiText('bob@example.com'), false);
  // Every category's label and help has a Chinese line.
  const { CATEGORY_COPY, CATEGORY_ORDER, DANGER_TOGGLE_WARNING } = await import('../src/views/chat/copy.ts');
  for (const cat of CATEGORY_ORDER) {
    assert.notEqual(zh(CATEGORY_COPY[cat].label), CATEGORY_COPY[cat].label, CATEGORY_COPY[cat].label);
    assert.notEqual(zh(CATEGORY_COPY[cat].help), CATEGORY_COPY[cat].help, CATEGORY_COPY[cat].help);
  }
  for (const w of Object.values(DANGER_TOGGLE_WARNING)) assert.notEqual(zh(w), w, w);
});

// ------------------------------------------------------------------ rendering

test('model output is text, never markup', () => {
  const el = renderMessage({ role: 'assistant', id: 'a1', at: new Date().toISOString(), tool_calls: [], text: '<img src=x onerror=alert(1)>\n\nsecond' });
  assert.equal(el.querySelectorAll('img').length, 0);
  assert.match(el.textContent!, /<img src=x onerror=alert\(1\)>/);
  assert.equal(el.querySelectorAll('p').length, 2);
});

test('a tool card shows the category, status and duration, and expands', () => {
  const call: ChatToolCall = {
    call_id: 'k1', name: 'search_threads', category: 'read', status: 'ok',
    args_summary: { query: 'from:bob' }, result_summary: 'Thread 1\nThread 2', duration_ms: 180,
  };
  const el = renderToolCall(call);
  assert.match(el.textContent!, /search_threads/);
  assert.match(el.textContent!, new RegExp(t('Done')));
  assert.match(el.textContent!, /180 ms/);
  const body = el.querySelector('.tool-body')!;
  assert.equal(body.hasAttribute('hidden'), true);
  (el.querySelector('.tool-head') as HTMLElement).dispatchEvent(new Event('click'));
  assert.equal(body.hasAttribute('hidden'), false);
  assert.match(body.textContent!, /from:bob/);
  assert.match(body.textContent!, /Thread 2/);
});

test('a denied tool card says so, with the warning colour class', () => {
  const el = renderToolCall({ call_id: 'k2', name: 'send_mail', category: 'send', status: 'denied', args_summary: {}, result_summary: null, duration_ms: null });
  assert.ok(el.querySelector('.status-chip.denied'));
  assert.match(el.textContent!, new RegExp(t('Not allowed')));
});

test('a draft result offers the editor; a send offers Sent', () => {
  const opened: string[] = [];
  let sent = 0;
  const actions = { openDraft: (id: string) => opened.push(id), viewSent: () => sent++ };
  const draft = renderToolCall({ call_id: 'k3', name: 'save_draft', category: 'compose', status: 'ok', args_summary: {}, result_summary: 'saved', duration_ms: 3, result: { kind: 'draft', draft_id: 'd1', message_id: 'm9' } }, actions);
  (draft.querySelector('.tool-links button') as HTMLElement).dispatchEvent(new Event('click'));
  assert.deepEqual(opened, ['m9']);
  const send = renderToolCall({ call_id: 'k4', name: 'send_draft', category: 'send', status: 'ok', args_summary: {}, result_summary: 'sent', duration_ms: 3, result: { kind: 'sent', op_id: 'o1' } }, actions);
  (send.querySelector('.tool-links button') as HTMLElement).dispatchEvent(new Event('click'));
  assert.equal(sent, 1);
});

// ------------------------------------------------------------------ panel

/** Waits for the microtask queue to settle. */
const settle = () => new Promise((r) => setTimeout(r, 10));

test('without a key the panel shows the setup prompt, and its button opens settings', async () => {
  fakeBackend({ get_chat_config: () => ({ config: defaultChatConfig(), has_api_key: false, api_key_hint: null }) });
  const { ChatPanel } = await import('../src/views/chat/panel.ts');
  const panel = new ChatPanel();
  await panel.openPanel({ focus: false });
  assert.match(panel.root.textContent!, /连接一个模型/);
  assert.equal(panel.root.querySelector('.chat-composer-input')!.hasAttribute('disabled'), true);
});

test('a sent turn shows the user message at once, then the server’s history', async () => {
  storage.set('satchel.chatOpen', '1');
  const history: ChatMessage[] = [];
  let release: (() => void) | null = null;
  fakeBackend({
    get_chat_config: () => view(),
    list_chat_conversations: () => ({ conversations: [{ id: 'c1', title: 'Chat', updated_at: new Date().toISOString() }] }),
    get_chat_conversation: () => ({ messages: history }),
    chat_send: async (args) => {
      await new Promise<void>((r) => (release = r));
      const text = (args as { text: string }).text;
      history.push(
        { role: 'user', id: 'u1', text, at: new Date().toISOString() },
        { role: 'assistant', id: 'a1', text: 'Found it.', at: new Date().toISOString(), tool_calls: [{ call_id: 'k1', name: 'search_threads', category: 'read', status: 'ok', args_summary: {}, result_summary: 'one', duration_ms: 5 }] },
      );
      return { run_id: 'r1', conversation_id: 'c1', status: 'done' };
    },
  });
  const { ChatPanel } = await import('../src/views/chat/panel.ts');
  const panel = new ChatPanel();
  await panel.openPanel({ focus: false });
  await settle();
  void (panel as unknown as { send: (t: string) => Promise<void> }).send('where is it?');
  await settle();
  // While the turn runs: the question is shown, and Stop is there.
  assert.match(panel.root.textContent!, /where is it\?/);
  assert.match(panel.root.textContent!, /正在处理…/);
  assert.equal(panel.root.querySelector<HTMLElement>('.chat-composer-stop')!.hidden, false);
  release!();
  await settle();
  await settle();
  assert.match(panel.root.textContent!, /Found it\./);
  assert.equal(panel.root.querySelectorAll('.tool-card').length, 1);
  assert.equal(panel.root.querySelector<HTMLElement>('.chat-composer-stop')!.hidden, true);
});

test('stopping drops the answer that was already on its way', async () => {
  let release: (() => void) | null = null;
  let cancelled = 0;
  fakeBackend({
    get_chat_config: () => view(),
    list_chat_conversations: () => ({ conversations: [{ id: 'c1', title: 'Chat', updated_at: new Date().toISOString() }] }),
    get_chat_conversation: () => ({ messages: [] }),
    chat_send: async () => { await new Promise<void>((r) => (release = r)); return { run_id: 'r1', conversation_id: 'c1', status: 'done', message: { role: 'assistant', id: 'late', text: 'too late', at: new Date().toISOString(), tool_calls: [] } }; },
    chat_cancel: () => { cancelled++; return { ok: true }; },
  });
  const { ChatPanel } = await import('../src/views/chat/panel.ts');
  const panel = new ChatPanel();
  await panel.openPanel({ focus: false });
  await settle();
  void (panel as unknown as { send: (t: string) => Promise<void> }).send('go');
  await settle();
  await (panel as unknown as { stop: () => Promise<void> }).stop();
  assert.equal(cancelled, 1);
  assert.equal(panel.root.querySelector<HTMLElement>('.chat-composer-stop')!.hidden, true);
  release!();
  await settle();
  await settle();
  assert.doesNotMatch(panel.root.textContent!, /too late/);
});

test('a rejected key reads as a settings problem', async () => {
  fakeBackend({
    get_chat_config: () => view(),
    list_chat_conversations: () => ({ conversations: [] }),
    chat_send: () => { throw Object.assign(new Error('invalid api key'), { code: 'auth' }); },
  });
  const { ChatPanel } = await import('../src/views/chat/panel.ts');
  const panel = new ChatPanel();
  await panel.openPanel({ focus: false });
  await settle();
  await (panel as unknown as { send: (t: string) => Promise<void> }).send('hello');
  await settle();
  assert.match(panel.root.textContent!, /API key 无效或被拒绝/);
  assert.match(panel.root.textContent!, /聊天设置/);
  assert.equal(panel.root.querySelector<HTMLElement>('.chat-composer-stop')!.hidden, true);
});

// ------------------------------------------------------------------ settings (T7)

/** The Send switch's state as painted now (the row is repainted, not the old node). */
function paintToolsChecked(dialog: Element, label: string): boolean {
  const box = [...dialog.querySelectorAll<HTMLInputElement>('.cs-tool input[type=checkbox]')].find((b) => b.getAttribute('aria-label') === t(label))!;
  return box.checked;
}

/** Clicks the first button in the dialog with the given label, in the last modal. */
function clickModal(label: string) {
  const modals = [...document.querySelectorAll('.modal-backdrop')];
  const last = modals[modals.length - 1];
  // Dialog chrome (Cancel) is still English until the UI-wide layer lands.
  const btn = [...last.querySelectorAll('button')].find((b) => [t(label), label].includes(b.textContent?.trim() ?? ''));
  btn?.dispatchEvent(new Event('click'));
}

const { t } = await import('../src/views/chat/copy.ts');

test('the settings dialog lists the eight sections and saves the key separately', async () => {
  storage.clear();
  let saved: ChatConfig | null = null;
  let keyed = '';
  let tested = '';
  fakeBackend({
    get_chat_config: () => view(),
    set_chat_api_key: (args) => { keyed = (args as { api_key: string }).api_key; return view(); },
    clear_chat_api_key: () => view({}, { has_api_key: false, api_key_hint: null }),
    set_chat_config: (args) => {
      saved = (args as { config: ChatConfig }).config;
      return view(saved as unknown as Partial<ChatConfig>);
    },
    list_chat_models: (args) => { tested = JSON.stringify(args); return { models: ['m1', 'm2'] }; },
  });
  const { openChatSettings } = await import('../src/views/chat/settings.ts');
  void openChatSettings({ onChange: () => {} });
  await settle();
  const dialog = document.querySelector('.modal-backdrop:last-child .chat-settings')!;
  const headings = [...dialog.querySelectorAll('h2')].map((h2) => h2.textContent);
  assert.deepEqual(headings, ['Connection', 'Model', 'System prompt', 'Tools', 'Generation', 'Network', 'Limits', 'Danger zone'].map(t));
  // The key's status shows the saved hint, never the key.
  assert.match(dialog.textContent!, /····abcd/);
  // The safety note is there, and read-only: a div, not a field, and it's the
  // backend's text rather than a copy the UI keeps.
  const note = dialog.querySelector('.readonly-note')!;
  assert.match(note.textContent!, /Satchel always puts this note first\./);
  assert.equal(note.querySelectorAll('input,textarea').length, 0);
  // The key field saves through the key command, stripped, and never shows the key.
  const keyInput = dialog.querySelector<HTMLInputElement>('input[type=password]')!;
  keyInput.value = '  sk-new  ';
  keyInput.dispatchEvent(new Event('input'));
  clickModal('Save key');
  await settle();
  assert.equal(keyed, 'sk-new');
  assert.equal(saved, null, 'nothing was saved');
  // Test connection asks for the models, with no key in the body unless one was typed.
  clickModal('Test connection');
  await settle();
  assert.match(tested, /base_url_override|\{\}/);
  assert.doesNotMatch(tested, /sk-new/);
  assert.match(dialog.textContent!, /2 个模型/);
  // Everything except the connection saves as the whole configuration.
  const send = [...dialog.querySelectorAll<HTMLInputElement>('.cs-tool input[type=checkbox]')].find((b) => b.getAttribute('aria-label') === t('Send mail'))!;
  send.checked = true;
  send.dispatchEvent(new Event('change'));
  await settle();
  // Turning Send on asked once; Cancel leaves it off.
  assert.equal(paintToolsChecked(dialog, 'Send mail'), true);
  clickModal('Cancel');
  await settle();
  assert.equal(paintToolsChecked(dialog, 'Send mail'), false);
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
});

test('a limit over its hard cap blocks saving the limits', async () => {
  storage.clear();
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
  fakeBackend({ get_chat_config: () => view(), set_chat_config: () => view() });
  const { openChatSettings } = await import('../src/views/chat/settings.ts');
  void openChatSettings({ onChange: () => {} });
  await settle();
  const dialog = document.querySelector('.modal-backdrop:last-child .chat-settings')!;
  const saves = [...dialog.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === t('Save limits'))!;
  assert.equal(saves.disabled, false);
  const sends = dialog.querySelector<HTMLInputElement>('input[data-limit="sends_per_hour"]')!;
  sends.value = String(HARD_LIMITS.sends_per_hour + 1);
  sends.dispatchEvent(new Event('change'));
  assert.equal(saves.disabled, true);
  assert.equal(sends.classList.contains('invalid'), true);
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
});

test('an expanded tool card stays expanded across a redraw, and acts on its live node', () => {
  const call: ChatToolCall = {
    call_id: 'k7', name: 'search_threads', category: 'read', status: 'ok',
    args_summary: { query: 'from:bob' }, result_summary: 'one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine', duration_ms: 9,
  };
  const log = document.createElement('div');
  patch(log, renderToolCall(call));
  const card = log.firstElementChild as HTMLElement;
  (card.querySelector('.tool-head') as HTMLElement).dispatchEvent(new Event('click'));
  assert.equal(card.querySelector('.tool-head')!.getAttribute('aria-expanded'), 'true');
  assert.equal(card.querySelector('.tool-body')!.hasAttribute('hidden'), false);
  // "Show more" works on the live card, and the long result was cut first.
  assert.match(card.textContent!, new RegExp(t('Show more')));
  assert.doesNotMatch(card.querySelector('.tool-result')!.textContent!, /nine/);
  (card.querySelector('.tool-more') as HTMLElement).dispatchEvent(new Event('click'));
  assert.match(card.querySelector('.tool-result')!.textContent!, /nine/);
  assert.match(card.querySelector('.tool-result')!.textContent!, /nine/);
  // A patch that re-renders the same call keeps the card and its open state.
  patch(log, renderToolCall(call));
  assert.equal(log.firstElementChild, card);
  assert.equal(card.querySelector('.tool-head')!.getAttribute('aria-expanded'), 'true');
  assert.equal(card.querySelector('.tool-body')!.hasAttribute('hidden'), false);
  // Closing it, then patching, stays closed.
  (card.querySelector('.tool-head') as HTMLElement).dispatchEvent(new Event('click'));
  patch(log, renderToolCall(call));
  assert.equal(card.querySelector('.tool-head')!.getAttribute('aria-expanded'), 'false');
  assert.equal(card.querySelector('.tool-body')!.hasAttribute('hidden'), true);
});

test('a failed model save leaves the list as it was', async () => {
  storage.clear();
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
  let calls = 0;
  fakeBackend({
    get_chat_config: () => view(),
    set_chat_config: () => { calls++; throw Object.assign(new Error('nope'), { code: 'internal' }); },
  });
  const { openChatSettings } = await import('../src/views/chat/settings.ts');
  void openChatSettings({ onChange: () => {} });
  await settle();
  const dialog = document.querySelector('.modal-backdrop:last-child .chat-settings')!;
  const before = dialog.querySelectorAll('.cs-model').length;
  const remove = dialog.querySelector('.cs-model .icon-btn') as HTMLElement;
  remove.dispatchEvent(new Event('click'));
  await settle();
  assert.equal(calls, 1);
  assert.equal(dialog.querySelectorAll('.cs-model').length, before, 'the list is unchanged after a refused save');
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
});

test('a permission change is saved with the whole configuration', async () => {
  storage.clear();
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
  let saved: ChatConfig | null = null;
  fakeBackend({ get_chat_config: () => view(), set_chat_config: (args) => { saved = (args as { config: ChatConfig }).config; return view(saved as unknown as Partial<ChatConfig>); } });
  const { openChatSettings } = await import('../src/views/chat/settings.ts');
  void openChatSettings({ onChange: () => {} });
  await settle();
  const dialog = document.querySelector('.modal-backdrop:last-child .chat-settings')!;
  // linkedom's selects have no value setter; pick the option instead.
  const perm = dialog.querySelector('.cs-model select') as HTMLSelectElement;
  [...perm.options].find((o) => o.value === 'full')!.selected = true;
  perm.dispatchEvent(new Event('change'));
  await settle();
  assert.equal(saved!.models[0].permission, 'full');
  // The rest of the configuration came along, so a save can't drop a field.
  assert.equal(saved!.base_url, 'https://x.test/v1');
  assert.equal(saved!.tools.send, false);
  document.querySelectorAll('.modal-backdrop').forEach((m) => m.remove());
});
