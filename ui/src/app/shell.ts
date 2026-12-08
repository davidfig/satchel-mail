import { api } from '../api';
import { transport } from '../transport';
import { h, icon, patch, replace } from '../lib/dom';
import { deleteFolder, emptiable, emptyFolder, folderDialog, folderTree } from '../lib/folders';
import { deleteSmartFolder, moveSmartFolder, smartFolderDialog } from '../lib/smart-folders';
import { fullDate, relative, relativeShort, shortProgress } from '../lib/format';
import { watchSignOuts } from '../lib/notify';
import { throttled } from '../lib/throttle';
import { installUndo, undoable } from '../lib/undo';
import { bind, contextMenu, errorToast, keyLabel, setScope, toast, trigger } from '../lib/ui';
import type { MenuItem } from '../lib/ui';
import { type MailSource, type View, store } from '../state';
import type { Account, Mailbox, MailboxRole } from '../types';
import { CalendarView } from '../views/calendar';
import { ContactsView } from '../views/contacts';
import { openComposer } from '../views/mail/composer';
import { MailView } from '../views/mail';
import { ReviewView } from '../views/review';
import { SettingsView } from '../views/settings';
import { ChatPanel, DefaultChatWidth, readChatWidth, writeChatWidth } from '../views/chat/panel';
import { showShortcuts } from './help';
import { COLLAPSED_KEY, FAVORITES, LOCATION_KEY, SECTIONS_KEY, UNIFIED, readCollapsed, readJson, writeJson } from './location';
import { installMenu } from './menu';
import { palette } from './palette';
import { signInAgain, signInBanners } from './sign-in';

/** Each account's built-in folders, in sidebar order: the ones the
 *  combined list under Mail shows, then Gmail's Important and All Mail. */
const BUILT_IN: { role: MailboxRole; icon: string }[] = [
  ...UNIFIED,
  { role: 'important', icon: 'label' },
  { role: 'all', icon: 'archive' },
];

/** Coming back to the app checks for mail, but not on every quick app switch
 *  (a check also syncs address books). */
const SYNC_ON_FOCUS_EVERY_MS = 30_000;

/** The app frame: sidebar navigation and the current view. */
/** Mark a mailbox, a role's mailboxes, or a smart folder's conversations read, with undo. */
async function markAllRead(mailboxId: string | null, role: MailboxRole | null, smartFolderId: string | null) {
  try {
    const { message_ids } = await api.markAllRead(mailboxId, role, smartFolderId);
    if (!message_ids.length) return;
    undoable(`Marked ${message_ids.length} message${message_ids.length === 1 ? '' : 's'} as read`, () => api.setFlags(message_ids, false, null), { done: 'Marked unread again' });
  } catch (e) {
    errorToast(e);
  }
}

export class Shell {
  private sidebar = h('nav.sidebar', { 'aria-label': 'Navigation' });
  private content = h('main.content');
  /** The AI chat, to the right of the view (0090, T6). It renders itself. */
  private chat = new ChatPanel();
  /** The view and the chat beside it, with the resize grip between them. */
  private main = h('div.main-body', this.content, this.chat.root);
  /** Above every view: accounts that were signed out. */
  private banners = h('div.signin-banners');
  private app = h('div.app', this.sidebar, h('div.main-column', this.banners, this.main));
  /** Each view, and what it adds to the sidebar under the nav. `side` is an
   *  `<aside>`, so patching the sidebar never reuses it as another node. */
  private views: Partial<Record<View, { root: HTMLElement; show?: () => void; side?: HTMLElement }>> = {};
  /** Sidebar account sections the user has expanded, by account id; the rest start shrunk. */
  private openSections = new Set(readJson<string[]>(SECTIONS_KEY) ?? []);

  constructor() {
    this.app.classList.toggle('collapsed', readCollapsed());
    document.body.append(this.app);
    store.subscribe((_, changed) => {
      if (changed.has('view')) this.showView();
      if (changed.has('view') || changed.has('source')) writeJson(LOCATION_KEY, { view: store.state.view, source: store.state.source });
      if (changed.has('accounts')) patch(this.banners, ...signInBanners(store.state.accounts));
      if (['view', 'accounts', 'mailboxes', 'smartFolders', 'pendingProposals', 'source', 'favorites'].some((k) => changed.has(k as never))) this.renderSidebar();
    });
    patch(this.banners, ...signInBanners(store.state.accounts));
    this.renderSidebar();
    this.showView();
    this.bindKeys();
    this.installChatResize();
    installMenu(this);
    watchSignOuts();
    window.addEventListener('focus', throttled(() => void api.syncNow(null).catch(() => {}), SYNC_ON_FOCUS_EVERY_MS));
  }

  toggleSidebar() {
    const collapsed = this.app.classList.toggle('collapsed');
    try {
      localStorage.setItem(COLLAPSED_KEY, collapsed ? '1' : '0');
    } catch {
      /* remembering is a convenience */
    }
    this.renderSidebar();
  }

  private toggleSection(id: string) {
    if (!this.openSections.delete(id)) this.openSections.add(id);
    writeJson(SECTIONS_KEY, [...this.openSections]);
    this.renderSidebar();
  }

  /** A section header that expands or shrinks the items under it. */
  private sectionHeader(id: string, ...label: (Node | string | null)[]) {
    const open = this.openSections.has(id);
    const el = h('button.mb-section.mb-toggle', { 'aria-expanded': String(open), on: { click: () => this.toggleSection(id) } },
      icon(open ? 'chevronDown' : 'chevronRight', 12), ...label);
    const account = store.state.accounts.find((a) => a.id === id);
    contextMenu(el, () => [
      { label: open ? 'Collapse' : 'Expand', icon: open ? 'chevronRight' : 'chevronDown', run: () => this.toggleSection(id) },
      ...(account ? [{ label: 'New folder…', icon: 'plus', run: () => void this.newFolder(account.id, null) }] : []),
      '-',
      { label: account ? 'Sync this account now' : 'Sync all accounts now', icon: 'refresh', run: () => this.syncNow(account?.id ?? null) },
      ...(account
        ? [
            { label: `Compose from ${account.email}`, icon: 'compose', run: () => openComposer({ account_id: account.id }) },
            { label: 'Account settings', icon: 'settings', run: () => store.set({ view: 'settings', settingsSection: 'accounts' }) },
          ]
        : []),
    ]);
    return el;
  }

  private syncNow(accountId: string | null) {
    api.syncNow(accountId).then(() => toast('Syncing…', { quiet: true }), errorToast);
  }

  /** Right-click menu for a mailbox in the sidebar. */
  private sourceMenu(source: MailSource, unread: number): (MenuItem | '-')[] {
    const mb = source.kind === 'mailbox' ? store.mailbox(source.mailbox_id) : undefined;
    const role = source.kind === 'role' ? source.role : null;
    const markRead = () => markAllRead(mb?.id ?? null, role, null);
    // Where "New folder" goes: this account, or the only one.
    const accountId = mb?.account_id ?? (store.state.accounts.length === 1 ? store.state.accounts[0].id : null);
    const kind = mb?.is_label ? 'label' : 'folder';
    const folderItems: (MenuItem | '-')[] = [
      ...(accountId ? ['-' as const, { label: `New ${kind}…`, icon: 'plus', run: () => void this.newFolder(accountId, null) }] : []),
      ...(mb?.role === 'custom'
        ? [
            { label: `New ${kind} inside…`, icon: 'folder', run: () => void this.newFolder(mb.account_id, mb.id) },
            { label: 'Rename or move…', icon: 'draft', run: () => void this.editFolder(mb) },
            { label: `Delete ${kind}…`, icon: 'trash', danger: true, run: () => void this.removeFolder(mb) },
          ]
        : []),
    ];
    const empty = emptiable(source);
    return [
      { label: 'Open', icon: 'mailOpen', run: () => this.go('mail', source) },
      // Drafts show a total, not unread.
      ...(role !== 'drafts' && source.kind !== 'search' ? [{ label: 'Mark all as read', icon: 'check', disabled: unread === 0, run: () => void markRead() }] : []),
      ...(empty ? [{ label: `Empty ${empty.label}…`, icon: 'trash', danger: true, disabled: empty.count === 0, run: () => void emptyFolder(source) }] : []),
      '-',
      { label: mb ? 'Sync this account now' : 'Sync all accounts now', icon: 'refresh', run: () => this.syncNow(mb?.account_id ?? null) },
      { label: 'Compose', icon: 'compose', hint: 'c', run: () => openComposer(mb ? { account_id: mb.account_id } : {}) },
      ...folderItems,
    ];
  }

  private view(v: View) {
    if (!this.views[v]) {
      this.views[v] = v === 'mail' ? new MailView() : v === 'calendar' ? new CalendarView() : v === 'contacts' ? new ContactsView() : v === 'review' ? new ReviewView() : new SettingsView();
    }
    return this.views[v]!;
  }

  private showView() {
    const v = this.view(store.state.view);
    setScope(store.state.view);
    replace(this.content, v.root);
    v.show?.();
  }

  go(view: View, source?: MailSource) {
    store.set(source ? { view, source, selectedThread: null } : { view });
  }

  private navItem(view: View, label: string, ic: string, badge?: number) {
    const active = store.state.view === view;
    return h(`button.nav-item${active ? '.active' : ''}`, { title: label, 'aria-label': label, 'aria-current': active ? 'page' : undefined, on: { click: () => this.go(view) } },
      icon(ic), h('span', label), badge ? h('span.badge', String(badge)) : null);
  }

  private sourceItem(source: MailSource, ic: string, count: number, opts: { text?: string; depth?: number } = {}) {
    const s = store.state.source;
    // With one account, "Inbox" (g i, the default) is that account's Inbox.
    const sole = store.state.accounts.length === 1 && s.kind === 'role' && source.kind === 'mailbox' && store.mailbox(source.mailbox_id)?.role === s.role;
    const active = store.state.view === 'mail' && (sole || (s.kind === source.kind && (s.kind === 'role' ? s.role === (source as { role: string }).role
      : s.kind === 'mailbox' ? s.mailbox_id === (source as { mailbox_id: string }).mailbox_id
      : s.kind === 'search' && s.query === (source as { query: string }).query)));
    const el = h(`button.mb-item${active ? '.active' : ''}`, { title: source.label, style: opts.depth ? { paddingLeft: `${10 + opts.depth * 16}px` } : undefined, on: { click: () => this.go('mail', source) } },
      icon(ic, 16),
      h('span.mb-name', opts.text ?? source.label),
      count > 0 && h('span.mb-count', String(count)));
    contextMenu(el, () => this.sourceMenu(source, count));
    return el;
  }

  private renderSidebar() {
    const { accounts, mailboxes, pendingProposals } = store.state;
    const unread = (role: MailboxRole) => mailboxes.filter((m) => m.role === role).reduce((n, m) => n + (role === 'drafts' ? m.total : m.unread), 0);
    const syncing = accounts.filter((a) => a.sync.state === 'syncing');
    const collapsed = this.app.classList.contains('collapsed');
    const errors = accounts.filter((a) => a.sync.state === 'error' || a.sync.state === 'offline' || a.sync.state === 'sign_in');
    // The one problem, if it's a sign-out: the footer can fix it directly.
    const loneSignOut = errors.length === 1 && errors[0].sync.state === 'sign_in' ? errors[0] : null;
    // Offline is not an account problem: say so, and count only real errors.
    const attention = errors.filter((a) => a.sync.state !== 'offline').length;
    const offlineLabel = attention === 0 ? 'No internet connection' : attention > 1 ? `${attention} accounts need attention` : '1 account needs attention';
    const combined = store.state.view === 'mail' && !collapsed && accounts.length > 1;
    const inboxUnread = unread('inbox');
    // Shown once there's a favorite (and while it's open, so removing the
    // last one doesn't pull the list out from under you).
    const s = store.state.source;
    const favorites = (store.state.favorites.size > 0 || (s.kind === 'search' && s.query === 'is:favorite')) && this.sourceItem(FAVORITES, 'heart', 0);
    transport.setTitle(inboxUnread > 0 ? `(${inboxUnread}) satchel.email` : 'satchel.email');
    // Patched, not replaced: this runs on every sync tick, and swapping the
    // nodes out from under the pointer made hover and tooltips flicker.
    patch(
      this.sidebar,
      h('div.brand', h('img.logo', { src: '/favicon.svg', alt: '' }), h('span.brand-name', 'satchel.email'),
        h('button.icon-btn.collapse-btn', {
          title: `${collapsed ? 'Expand' : 'Collapse'} sidebar (${navigator.platform.includes('Mac') ? '⌘' : 'Ctrl+'}\\)`,
          'aria-label': collapsed ? 'Expand sidebar' : 'Collapse sidebar',
          'aria-expanded': String(!collapsed),
          on: { click: () => this.toggleSidebar() },
        }, icon(collapsed ? 'chevronRight' : 'chevronLeft', 16))),
      // The primary action follows the view: a new event in Calendar, a new
      // contact in Contacts, otherwise a new message.
      store.state.view === 'calendar' || store.state.view === 'contacts'
        ? this.newButton(store.state.view === 'calendar' ? 'New event' : 'New contact')
        : h('button.primary.compose-btn', { title: 'Compose (c)', 'aria-label': 'Compose', on: { click: () => openComposer({}) } }, icon('compose', 16), h('span', 'Compose')),
      h('div.nav',
        this.navItem('mail', 'Mail', 'mail'),
        this.navItem('calendar', 'Calendar', 'calendar'),
        this.navItem('contacts', 'Contacts', 'user'),
        this.navItem('review', 'AI Proposals', 'sparkle', pendingProposals),
        this.navItem('settings', 'Settings', 'settings'),
        // The chat opens beside the view, so it's a button here, not a view row.
        h(`button.nav-item.chat-toggle${this.chat.isOpen ? '.active' : ''}`, {
          title: `${this.chat.isOpen ? 'Close' : 'Open'} AI chat (${keyLabel('mod+j')})`,
          'aria-label': 'AI chat',
          'aria-expanded': String(this.chat.isOpen),
          on: { click: () => this.toggleChat() },
        }, icon('sparkle'), h('span', 'AI chat'))),
      store.state.view === 'mail' && !collapsed &&
        h('div.mailboxes',
          // Every account's Inbox, Flagged, … together, above the accounts.
          // Kept out of the nav so the mode rows above never move. With one
          // account its own section says it all.
          combined ? h('div.nav-sub', this.unifiedItems(favorites || null, unread)) : favorites && h('div.nav-sub', favorites),
          this.smartFolders(),
          accounts.map((a) => this.accountSection(a, mailboxes.filter((m) => m.account_id === a.id)))),
      // Another view's own section (Calendar's month and calendar list); the
      // view keeps it up to date.
      store.state.view !== 'mail' && !collapsed && this.view(store.state.view).side,
      h('div.sidebar-foot',
        errors.length
          ? h('button.sync-status.error', {
              title: errors.map((a) => `${a.email}: ${a.sync.error}`).join('\n'),
              on: { click: () => (loneSignOut ? signInAgain(loneSignOut) : store.set({ view: 'settings', settingsSection: 'accounts' })) },
            }, icon('warning', 14), loneSignOut ? 'Sign in again' : offlineLabel)
          : syncing.length
            // One row per syncing account, marked with its color.
            ? syncing.map((a) => h('div.sync-status', { title: `${a.email}: ${a.sync.detail ?? 'Syncing…'}` },
                h('span.acct-dot.busy', { style: { background: a.color } }), h('span.sync-text', a.sync.detail ?? 'Syncing…')))
            : h('div.sync-status', icon('check', 14),
                accounts.length ? `Updated ${relative(accounts.map((a) => a.sync.last_success).filter(Boolean).sort().pop() ?? null)}` : 'No accounts')),
    );
    // Progress too wide for the sidebar drops its noun ("Downloading: 31,295
    // left") before it gets cut off; the tooltip keeps the full text.
    for (const t of this.sidebar.querySelectorAll<HTMLElement>('.sync-text')) {
      if (t.scrollWidth > t.clientWidth) t.textContent = shortProgress(t.textContent ?? '');
    }
  }

  /** Every account's Inbox, Flagged, … with Favorites after Flagged (or Inbox). */
  private unifiedItems(favorites: HTMLElement | null, unread: (role: MailboxRole) => number) {
    const roles = UNIFIED.filter((u) => store.state.mailboxes.some((m) => m.role === u.role) || u.role === 'inbox');
    const after = roles.some((u) => u.role === 'flagged') ? 'flagged' : 'inbox';
    return roles.flatMap((u) => [this.sourceItem({ kind: 'role', role: u.role, label: u.label }, u.icon, unread(u.role)), ...(u.role === after && favorites ? [favorites] : [])]);
  }

  /** The sidebar's primary button for a view whose `n` shortcut creates something. */
  private newButton(label: string) {
    return h('button.primary.compose-btn', { title: `${label} (n)`, 'aria-label': label, on: { click: () => trigger('n') } }, icon('plus', 16), h('span', label));
  }

  /** Smart folders, above the accounts: each searches every account's folders. */
  private smartFolders() {
    const s = store.state.source;
    const folders = store.state.smartFolders;
    return h('div.smart-folders',
      folders.map((f, i) => {
        const active = s.kind === 'smart' && s.id === f.id;
        const open = () => this.go('mail', { kind: 'smart', id: f.id, label: f.name });
        const el = h(`button.mb-item.smart-item${active ? '.active' : ''}`, {
          title: `${f.name}: ${f.query}`,
          on: { click: open, dblclick: () => void smartFolderDialog({ folder: f }) },
        }, icon('smartFolder', 16), h('span.mb-name', f.name), f.badge !== 'none' && f.count > 0 && h('span.mb-count', String(f.count)));
        contextMenu(el, () => [
          { label: 'Open', icon: 'mailOpen', run: open },
          // The count is only known when the badge counts unread.
          { label: 'Mark all as read', icon: 'check', disabled: f.badge === 'unread' && f.count === 0, run: () => void markAllRead(null, null, f.id) },
          '-',
          { label: 'Edit…', icon: 'draft', run: () => void smartFolderDialog({ folder: f }) },
          { label: 'Move up', disabled: i === 0, run: () => moveSmartFolder(f, -1) },
          { label: 'Move down', disabled: i === folders.length - 1, run: () => moveSmartFolder(f, 1) },
          '-',
          { label: 'New smart folder…', icon: 'plus', run: () => void this.newSmartFolder() },
          { label: 'Delete smart folder…', icon: 'trash', danger: true, run: () => void deleteSmartFolder(f) },
        ]);
        return el;
      }),
      h('button.mb-item.smart-item.smart-add', { title: 'New smart folder: a saved search across all your mail', on: { click: () => void this.newSmartFolder() } },
        icon('plus', 16), h('span.mb-name', folders.length ? 'New smart folder' : 'Add a smart folder')));
  }

  async newSmartFolder(query?: string) {
    const f = await smartFolderDialog({ query });
    if (f) this.go('mail', { kind: 'smart', id: f.id, label: f.name });
  }

  private accountSection(a: Account, boxes: Mailbox[]) {
    const err = a.sync.state === 'error' || a.sync.state === 'offline' || a.sync.state === 'sign_in';
    const signedOut = a.sync.state === 'sign_in';
    const open = this.openSections.has(a.id);
    const labels = boxes.some((m) => m.is_label);
    return h('div.account-section',
      h('div.mb-section-row',
        this.sectionHeader(a.id, h(`span.acct-dot${a.sync.state === 'syncing' ? '.busy' : ''}`, { style: { background: a.color } }), h('span.acct-email', a.email),
          signedOut ? null : h('span.acct-synced', { title: a.sync.last_success ? `Last synced ${fullDate(a.sync.last_success)}` : 'Not synced yet' }, relativeShort(a.sync.last_success)),
          err && !signedOut ? h('span.state-dot.err', { title: a.sync.state === 'offline' ? 'Offline' : 'Sync error' }) : null),
        signedOut
          ? h('button.acct-signin', { title: `Sign in again to ${a.email} to resume syncing`, on: { click: () => signInAgain(a) } }, icon('warning', 12), 'Sign in')
          : h('button.icon-btn.mb-add', { title: labels ? 'New label' : 'New folder', on: { click: () => void this.newFolder(a.id, null) } }, icon('plus', 14))),
      open && BUILT_IN.flatMap(({ role, icon: ic }) => boxes.filter((m) => m.role === role).map((m) =>
        this.sourceItem({ kind: 'mailbox', mailbox_id: m.id, label: m.name }, ic, role === 'drafts' ? m.total : role === 'all' || role === 'sent' || role === 'trash' ? 0 : m.unread))),
      open && folderTree(boxes).map(({ box, depth }) =>
        this.sourceItem({ kind: 'mailbox', mailbox_id: box.id, label: box.path }, box.is_label ? 'label' : 'folder', box.unread, { text: box.name, depth })));
  }

  private async newFolder(accountId: string, parentId: string | null) {
    const f = await folderDialog(accountId, { parentId });
    if (f) this.go('mail', { kind: 'mailbox', mailbox_id: f.id, label: f.path });
  }

  private async editFolder(f: Mailbox) {
    const saved = await folderDialog(f.account_id, { folder: f });
    const s = store.state.source;
    if (saved && s.kind === 'mailbox' && s.mailbox_id === f.id) store.set({ source: { ...s, label: saved.path } });
  }

  private async removeFolder(f: Mailbox) {
    const s = store.state.source;
    if ((await deleteFolder(f)) && s.kind === 'mailbox' && s.mailbox_id === f.id) this.go('mail', { kind: 'role', role: 'inbox', label: 'Inbox' });
  }

  private bindKeys() {
    bind('c', 'Compose', () => openComposer({}));
    bind('g i', 'Go to Inbox', () => this.go('mail', { kind: 'role', role: 'inbox', label: 'Inbox' }));
    bind('g s', 'Go to Flagged', () => this.go('mail', { kind: 'role', role: 'flagged', label: 'Flagged' }));
    bind('g f', 'Go to Favorites', () => this.go('mail', FAVORITES));
    bind('g t', 'Go to Sent', () => this.go('mail', { kind: 'role', role: 'sent', label: 'Sent' }));
    bind('g d', 'Go to Drafts', () => this.go('mail', { kind: 'role', role: 'drafts', label: 'Drafts' }));
    bind('g c', 'Go to Calendar', () => this.go('calendar'));
    bind('g p', 'Go to Contacts (people)', () => this.go('contacts'));
    bind('g r', 'Go to AI Proposals', () => this.go('review'));
    bind('g ,', 'Go to Settings', () => this.go('settings'));
    bind('mod+k', 'Command palette', () => this.palette());
    bind('mod+\\', 'Collapse or expand sidebar', () => this.toggleSidebar());
    bind('mod+j', 'Open or close AI chat', () => this.toggleChat());
    installUndo();
    bind('?', 'Keyboard shortcuts', () => showShortcuts());
  }

  private palette() {
    palette(this);
  }

  private toggleChat() {
    this.chat.toggle();
    this.renderSidebar();
  }

  /** Sets the saved width, and lets the grip between the view and the chat
   *  resize the panel within what the contract allows. */
  private installChatResize() {
    // One custom property carries the width: the stylesheet sizes the panel
    // from it (and clamps it there), and its narrow-screen rule still wins.
    this.chat.root.style.setProperty('--chat-width', `${readChatWidth()}px`);
    const grip = h('div.chat-grip', { title: 'Drag to resize the chat', role: 'separator', 'aria-orientation': 'vertical' });
    this.main.insertBefore(grip, this.chat.root);
    grip.addEventListener('pointerdown', (e: PointerEvent) => {
      e.preventDefault();
      grip.setPointerCapture(e.pointerId);
      const startX = e.clientX;
      const startW = this.chat.root.getBoundingClientRect().width;
      const move = (ev: PointerEvent) => {
        this.chat.root.style.setProperty('--chat-width', `${writeChatWidth(startW + (startX - ev.clientX))}px`);
      };
      const up = () => {
        grip.removeEventListener('pointermove', move);
        grip.removeEventListener('pointerup', up);
        grip.classList.remove('dragging');
      };
      grip.classList.add('dragging');
      grip.addEventListener('pointermove', move);
      grip.addEventListener('pointerup', up);
    });
    // Double-click returns it to the comfortable default width.
    grip.addEventListener('dblclick', () => {
      this.chat.root.style.setProperty('--chat-width', `${writeChatWidth(DefaultChatWidth)}px`);
    });
    // The panel hides itself from its own close button; keep the sidebar's
    // button in step.
    this.chat.onOpenChange = () => this.renderSidebar();
  }
}
