// The chat settings' own form sections: generation, network and limits.
//
// They are built as plain elements and handed the whole configuration and the
// dialog's save function, so they hold no state of their own beyond what's
// typed. Limits have their own Save: a value over a hard cap must never be sent
// at all, and that is checked before anything else happens.

import { h } from '../../lib/dom';
import type { ChatConfig, ChatConfigReady, ChatLimits } from '../../types/chat';
import { t } from './copy';
import { LIMIT_FIELDS, limitErrorText, limitErrors } from './limits';

/** A labelled field: its label, its control, and a hint or error under it.
 *  (The settings view's own `field` takes a string hint; the chat's rows hand
 *  in elements, so the whole element is used.) */
export function field(label: string, control: HTMLElement, hint?: HTMLElement | string | null): HTMLElement {
  return h('label.cs-field', h('span.form-label', label), control, hint ?? null);
}

/** How these sections save: the whole configuration, vocabulary included. */
export type SaveConfig = (change: Partial<ChatConfig>, what?: string) => Promise<boolean>;

/** Streaming is off and disabled in v1; `confirm_send` is a plain preference. */
export function generationSection(view: ChatConfigReady, change: SaveConfig): HTMLElement {
  const confirmSend = h('input', {
    type: 'checkbox',
    checked: view.config.confirm_send,
    'aria-label': t('Ask before sending'),
    on: { change: () => void change({ confirm_send: confirmSend.checked }) },
  });
  return h('section.cs-section',
    h('h2', t('Generation')),
    h('label.row.inline', h('input', { type: 'checkbox', checked: false, disabled: true, 'aria-label': t('Stream answers as they arrive') }),
      h('span', h('span', t('Stream answers as they arrive')), h('span.small.muted', ` · ${t('coming in v1.1')}`))),
    h('label.row.inline', confirmSend,
      h('span', h('span', t('Ask before the model sends mail')), h('span.small.muted', ` · ${t('only when Send is on')}`))),
  );
}

/** The chat's proxy: its own setting, off by default, never an account's. */
export function networkSection(view: ChatConfigReady, change: SaveConfig): HTMLElement {
  const current = view.config.proxy;
  const on = h('input', { type: 'checkbox', checked: !!current, 'aria-label': t('Use a proxy') });
  const kind = h('select', { 'aria-label': t('Proxy type') },
    h('option', { value: 'http', selected: current?.kind !== 'socks5' }, 'HTTP'),
    h('option', { value: 'socks5', selected: current?.kind === 'socks5' }, 'SOCKS5'));
  const host = h('input', { type: 'text', value: current?.host ?? '', placeholder: '127.0.0.1', 'aria-label': t('Proxy host'), spellcheck: false });
  const port = h('input', { type: 'number', value: String(current?.port ?? 8080), 'aria-label': t('Proxy port') });
  const user = h('input', { type: 'text', value: current?.username ?? '', placeholder: t('Blank if none'), 'aria-label': t('Proxy user name'), spellcheck: false });

  const read = () => {
    if (!on.checked) return null;
    const hst = host.value.trim();
    if (!hst) return null;
    const base = { host: hst, port: Number(port.value) || 8080, username: user.value.trim() || null };
    return kind.value === 'socks5' ? ({ kind: 'socks5', ...base } as const) : ({ kind: 'http', ...base } as const);
  };
  const fields = h('div.cs-proxy',
    field(t('Proxy type'), kind),
    field(t('Host'), host),
    field(t('Port'), port),
    field(t('User name'), user));
  const note = h('p.small.muted');
  const paint = () => {
    fields.hidden = !on.checked;
    note.textContent = on.checked
      ? t('Only the chat goes through this proxy. Your accounts keep their own.')
      : t('The chat connects directly. Your accounts keep their own proxy settings.');
  };
  const commit = () => void change({ proxy: read() });
  on.addEventListener('change', () => { paint(); commit(); });
  for (const el of [kind, host, port, user]) el.addEventListener('change', commit);
  paint();

  return h('section.cs-section',
    h('h2', t('Network')),
    h('label.row.inline', on, t('Reach the model through a proxy')),
    fields,
    note);
}

/** Each limit against its hard cap, with the cap shown beside it. A value over
 *  it marks the field and blocks the section's own Save. */
export function limitsSection(view: ChatConfigReady, change: SaveConfig): HTMLElement {
  const hard = view.hard_limits;
  const draft: ChatLimits = { ...view.config.limits };
  const errors = new Map<keyof ChatLimits, HTMLElement>();
  const inputs = new Map<keyof ChatLimits, HTMLInputElement>();
  const saveBtn = h('button.primary', { type: 'button', title: t('Save these limits') }, t('Save limits'));

  const check = () => {
    const problems = limitErrors(draft, hard);
    for (const { key } of LIMIT_FIELDS) {
      const msg = problems[key];
      inputs.get(key)?.classList.toggle('invalid', !!msg);
      const err = errors.get(key);
      if (err) {
        err.hidden = !msg;
        err.textContent = msg ? t(limitErrorText(msg)) : '';
      }
    }
    const bad = Object.keys(problems).length > 0;
    saveBtn.disabled = bad;
    saveBtn.title = bad ? t('Fix the values above first') : t('Save these limits');
    return !bad;
  };

  const rows = LIMIT_FIELDS.map(({ key, label, min }) => {
    const input = h('input.cs-limit', {
      type: 'number',
      value: String(draft[key]),
      min: String(min),
      max: String(hard[key]),
      'aria-label': t(label),
      dataset: { limit: key },
      on: {
        change: () => {
          draft[key] = Math.round(Number(input.value)) || 0;
          check();
        },
      },
    });
    inputs.set(key, input);
    const err = h('span.form-hint.error', { hidden: true });
    errors.set(key, err);
    const hint = h('span.form-hint', `${t('Default')} ${view.config.limits[key].toLocaleString()} · ${t('Max')} ${hard[key].toLocaleString()}`);
    return field(t(label), input, h('div', err, hint));
  });
  saveBtn.addEventListener('click', () => {
    if (check()) void change({ limits: { ...draft } }, t('Limits saved'));
  });
  const section = h('section.cs-section',
    h('h2', t('Limits')),
    h('p.muted.small', t('What one turn may spend. A value over the hard cap isn’t accepted; the app enforces the same caps itself.')),
    rows,
    h('div.row', saveBtn));
  check();
  return section;
}
