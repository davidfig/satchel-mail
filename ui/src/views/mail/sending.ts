// Sending with a short time to change your mind.

import { api } from '../../api';
import { errorToast, toast } from '../../lib/ui';
import type { Draft } from '../../types';

const UNDO_SECONDS = 5;

/** Sends waiting out their undo window: they live only in memory until then. */
let waiting = 0;
export const sendsWaiting = () => waiting > 0;

/** Sends after a short undo window, counting down, with Send now to skip the wait;
 *  `restore` reopens the message for editing on undo or failure. */
export function sendWithUndo(d: Draft, restore: () => void) {
  let left = UNDO_SECONDS;
  let settled = false;
  const message = () => `Sending in ${left} second${left === 1 ? '' : 's'}…`;
  waiting++;
  const settle = () => {
    if (settled) return false;
    settled = true;
    waiting--;
    clearInterval(tick);
    clearTimeout(timer);
    return true;
  };
  const send = async () => {
    if (!settle()) return;
    try {
      await api.send(d);
      toast('Sent', { kind: 'success' });
    } catch (e) {
      errorToast(e);
      restore();
    }
  };
  const shown = toast(message(), {
    ms: UNDO_SECONDS * 1000,
    action: [
      { label: 'Send now', title: 'Send it without waiting', run: () => void send() },
      { label: 'Undo', title: 'Don’t send; reopen the message', run: () => settle() && restore() },
    ],
  });
  const tick = window.setInterval(() => {
    if (--left > 0) shown.setMessage(message());
  }, 1000);
  const timer = window.setTimeout(() => void send(), UNDO_SECONDS * 1000);
}
