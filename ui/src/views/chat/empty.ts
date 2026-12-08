// What the chat shows before it can run: a setup prompt when no model is
// connected, and a quiet invitation when there's nothing said yet.

import { h, icon } from '../../lib/dom';
import { EN, t } from './copy';

/** No API key or no model yet: one button, which opens the settings dialog. */
export function notConfigured(onOpenSettings: () => void): HTMLElement {
  return h('div.chat-empty.setup', { role: 'note' },
    icon('sparkle', 28),
    h('h2', t(EN.notConfiguredTitle)),
    h('p.muted', t(EN.notConfiguredBody)),
    h('button.primary', { title: t(EN.settingsFor), on: { click: onOpenSettings } }, icon('settings', 16), h('span', t(EN.notConfiguredAction))),
  );
}

/** Configured, but nothing asked yet. */
export function emptyConversation(): HTMLElement {
  return h('div.chat-empty',
    icon('sparkle', 28),
    h('h2', t(EN.emptyTitle)),
    h('p.muted', t(EN.emptyBody)),
  );
}

/** The conversation couldn't be loaded: say so, and let them try again. */
export function loadFailed(message: string, onRetry: () => void): HTMLElement {
  return h('div.chat-empty.error', { role: 'alert' },
    icon('warning', 24),
    h('p', message),
    h('button', { title: t(EN.retry), on: { click: onRetry } }, icon('refresh', 16), h('span', t(EN.retry))),
  );
}
