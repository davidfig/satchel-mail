// The chat's input: a growing textarea, Send, and Stop while a turn runs.
//
// Enter sends, Shift+Enter adds a line. The element is built once and never
// redrawn with the message log, so the caret and the text stay put while
// answers arrive (0046).

import { h, icon } from '../../lib/dom';
import { EN, t } from './copy';

export interface ComposerHandlers {
  send: (text: string) => void;
  stop: () => void;
}

export interface Composer {
  el: HTMLElement;
  textarea: HTMLTextAreaElement;
  /** Turns the controls for a running turn (or a missing setup) on or off. */
  setState: (state: { running: boolean; ready: boolean; stopping?: boolean }) => void;
}

const MAX_ROWS = 8;

export function renderComposer(handlers: ComposerHandlers): Composer {
  const textarea = h('textarea.chat-composer-input', {
    rows: '1',
    'aria-label': t(EN.placeholder),
    placeholder: t(EN.placeholder),
    spellcheck: 'true',
  });
  const send = h('button.primary.chat-composer-send', { type: 'button', title: `${t(EN.send)} (Enter)`, on: { click: () => submit() } }, icon('send', 16), h('span', t(EN.send)));
  const stop = h('button.chat-composer-stop', { type: 'button', title: t(EN.stop), hidden: true, on: { click: () => handlers.stop() } }, icon('stop', 14), h('span', t(EN.stop)));
  const hint = h('div.small.muted.chat-composer-hint', t(EN.sendHint));

  const grow = () => {
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, window.innerHeight * (MAX_ROWS / 40))}px`;
  };

  const submit = () => {
    const text = textarea.value.trim();
    if (!text || send.disabled) return;
    textarea.value = '';
    grow();
    handlers.send(text);
  };

  textarea.addEventListener('input', grow);
  textarea.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      submit();
    }
  });

  // The hint goes under the box, not beside it: the panel is narrow, and the
  // box gets the whole width for typing.
  const el = h('div.chat-composer',
    h('div.chat-composer-box', textarea, h('div.chat-composer-actions', stop, send)),
    hint);
  requestAnimationFrame(grow);

  return {
    el,
    textarea,
    setState({ running, ready, stopping }) {
      send.hidden = running;
      send.disabled = !ready;
      stop.hidden = !running;
      stop.disabled = !!stopping;
      textarea.disabled = !ready;
      textarea.placeholder = ready ? t(EN.placeholder) : t(EN.placeholderDisabled);
      hint.hidden = running;
    },
  };
}
