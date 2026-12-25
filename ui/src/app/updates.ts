// Offers to restart into a new version once the desktop app has downloaded it (0063), and says
// once that it installed. Both toasts open What's New at that version (0082).

import { transport } from '../transport';
import { confirmDialog, errorToast, toast, type ToastHandle } from '../lib/ui';
import { showChangelog } from './changelog';
import { atRisk, composing } from '../views/mail/composer';
import { replyTyped } from '../views/mail/reply-box';
import { AUTO_UPDATE_TICK_MS, autoUpdateMinutes, autoUpdateTick, storedLastUpdate, storeLastUpdate, watchActivity, type AutoUpdateHost } from './auto-update';

/** The version this window last ran, to tell that an update installed. */
const LAST_VERSION_KEY = 'satchel.lastVersion';

/** Opens What's New at `version`; the toast stays up. */
function whatsNew(version: string, run = () => showChangelog({ version })) {
  return { label: 'What’s new', title: `What changed in ${version}`, keep: true, run };
}

/** What's New for a version downloaded but not yet installed: this build's
 *  changelog doesn't have it, so its notes come from the update feed. */
function whatsNewUpcoming(version: string) {
  return whatsNew(version, () => {
    void transport.host<string | null>('update_notes')
      .catch(() => null)
      .then((notes) => showChangelog({ version, upcoming: { version, notes: notes ?? '' } }));
  });
}

/** Installs the update the user asked for, asking first if that would lose something they've written. */
async function restart(version: string) {
  let saving: ToastHandle | null = null;
  const slow = window.setTimeout(() => { saving = toast('Saving your message…', { persist: true }); }, 300);
  const risks = await atRisk();
  clearTimeout(slow);
  (saving as ToastHandle | null)?.dismiss();
  if (replyTyped()) risks.push('A reply you’ve typed hasn’t been sent.');
  if (risks.length && !(await confirmDialog('Restart anyway?', `${risks.join(' ')} Restarting now loses unsaved work.`, 'Restart anyway', true))) {
    offer(version);
    return;
  }
  await transport.host('install_update').catch(errorToast);
}

function offer(version: string) {
  toast(`satchel.email ${version} is ready to install`, {
    sticky: true,
    action: [
      { label: 'Restart to update', run: () => void restart(version) },
      whatsNewUpcoming(version),
    ],
  });
}

/** After a restart into a new version, says so once, with its notes a click away. Not on a first run. */
async function announceUpdate() {
  const version = await transport.host<string>('app_version');
  let last: string | null = null;
  try {
    last = localStorage.getItem(LAST_VERSION_KEY);
    localStorage.setItem(LAST_VERSION_KEY, version);
  } catch {
    return;
  }
  if (last && last !== version) toast(`Updated to satchel.email ${version}`, { kind: 'success', ms: 12000, action: whatsNew(version) });
}

/** Update automatically (0083): installs a downloaded update once the app has been left alone. */
function updateWhenIdle() {
  const lastActivity = watchActivity(window);
  const host: AutoUpdateHost = {
    now: Date.now,
    minutes: autoUpdateMinutes,
    lastActivity,
    busy: () => composing()
      ?? (replyTyped() ? 'reply typed' : null)
      ?? (document.querySelector('.modal-backdrop') ? 'dialog open' : null),
    pending: () => transport.host<string | null>('update_ready').catch(() => null),
    apply: async () => {
      const shown = toast('Installing the update. Satchel restarts when it’s done…', { persist: true, fixed: true });
      // On success the app restarts; a failure is shown, and the gap stops it trying again at once.
      await transport.host('install_update').catch((e) => {
        shown.dismiss();
        throw e;
      });
    },
    lastUpdate: storedLastUpdate,
    noteUpdate: storeLastUpdate,
  };
  window.setInterval(() => void autoUpdateTick(host).catch(errorToast), AUTO_UPDATE_TICK_MS);
}

/** The toast of a check the user asked for, while it runs. */
let checking: ToastHandle | null = null;

export function installUpdates() {
  if (transport.kind === 'tauri') void announceUpdate().catch(() => {});
  // Only a check the user is waiting on shows the download; the timer's stays quiet.
  transport.onUpdateProgress(({ version, percent }) => {
    checking?.setMessage(`Downloading satchel.email ${version}…${percent === null ? '' : ` ${percent}%`}`);
  });
  if (transport.kind === 'tauri') updateWhenIdle();
  let offered = '';
  transport.onUpdateReady((version) => {
    if (version === offered) return;
    offered = version;
    offer(version);
  });
}

/** Help > Check for Updates: looks now, and says what it's doing and what
 *  it found. A newer version downloads first (tens of MB), so the toast
 *  stays up with its progress until then. A version already offered and
 *  dismissed is offered again, since the user asked. */
export async function checkForUpdates() {
  if (checking) return;
  const shown = toast('Checking for updates…', { persist: true, fixed: true });
  checking = shown;
  try {
    const { current, ready } = await transport.host<{ current: string; ready: string | null }>('check_for_updates');
    shown.dismiss();
    if (ready) offer(ready);
    else toast(`You’re on the latest version (${current}).`, { kind: 'success' });
  } catch (e) {
    shown.dismiss();
    toast(`Couldn’t check for updates: ${e instanceof Error ? e.message : String(e)}`, { kind: 'error', ms: 7000 });
  } finally {
    checking = null;
  }
}
