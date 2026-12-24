// An address line of the composer (To, Cc, Bcc), with suggestions as you type.

import { api } from '../../api';
import { h, patch } from '../../lib/dom';
import { formatAddress } from '../../lib/format';

export function addrField(label: string, value: string, onInput: (v: string) => void) {
  const input = h('input', { type: 'text', value, autocomplete: 'off', spellcheck: false, 'aria-label': label });
  const list = h('div.suggest');
  let timer: number | undefined;
  input.addEventListener('input', () => {
    onInput(input.value);
    clearTimeout(timer);
    const token = input.value.split(',').pop()?.trim() ?? '';
    if (token.length < 2) {
      list.replaceChildren();
      return;
    }
    timer = window.setTimeout(async () => {
      try {
        const res = await api.suggestAddresses(token);
        // Patched: this redraws on every keystroke.
        patch(list,
          res.map((a) =>
            h('button.suggest-item', {
              type: 'button',
              on: {
                mousedown: (e: MouseEvent) => {
                  e.preventDefault();
                  const parts = input.value.split(',');
                  parts[parts.length - 1] = ` ${formatAddress(a)}`;
                  input.value = parts.join(',').replace(/^\s+/, '') + ', ';
                  onInput(input.value);
                  list.replaceChildren();
                },
              },
            }, formatAddress(a)),
          ),
        );
      } catch {
        /* suggestions are best-effort */
      }
    }, 150);
  });
  input.addEventListener('blur', () => setTimeout(() => list.replaceChildren(), 150));
  return h('label.field-row', h('span.field-label', label), h('div.field-input', input, list));
}
