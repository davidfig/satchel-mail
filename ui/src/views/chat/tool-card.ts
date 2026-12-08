// One tool call, as a card: what ran, whether it worked, and what came back.
//
// The card is collapsed by default and expands in place. Everything it shows is
// text the core already shortened and redacted, so it goes in as text nodes
// (`textContent`), never `innerHTML`.

import { h, icon } from '../../lib/dom';
import { formatDuration } from '../../lib/format';
import { EN, t } from './copy';
import type { ChatToolCall, ChatToolCategory } from '../../types/chat';

/** Where a result card's buttons go: a draft into the editor, a send to Sent. */
export interface ToolActions {
  openDraft: (messageId: string) => void;
  viewSent: () => void;
}

/** A short icon per category, so a run's cards read at a glance. */
const CATEGORY_ICON: Record<ChatToolCategory, string> = {
  read: 'search',
  mail_write: 'folder',
  compose: 'draft',
  send: 'send',
  settings_read: 'settings',
  settings_write: 'settings',
  calendar: 'calendar',
  contacts: 'user',
};

const STATUS_LABEL: Record<ChatToolCall['status'], string> = {
  running: EN.running,
  ok: 'Done',
  denied: 'Not allowed',
  error: 'Failed',
};

/** After how many result lines the card offers "Show more". */
const RESULT_LINES = 8;

/** What the user opened, by call id. A card is re-rendered whenever the log
 *  redraws, and `patch` keeps the element but copies the fresh render's
 *  attributes, so the state can't live there; keying by call id also keeps a
 *  transcript's cards open when the panel is reopened. */
const openState = new Map<string, { open: boolean; full: boolean }>();

/** Forgets a conversation's cards; the panel calls this when it loads one. */
export function resetToolCards() {
  openState.clear();
}

export function renderToolCall(call: ChatToolCall, actions?: ToolActions): HTMLElement {
  const args = Object.entries(call.args_summary ?? {}).filter(([, v]) => v !== null && v !== undefined);
  const resultLines = (call.result_summary ?? '').split('\n');
  const long = resultLines.length > RESULT_LINES;

  const card = h('div.tool-card', { dataset: { call: call.call_id } });
  const state = () => openState.get(call.call_id) ?? { open: false, full: false };

  const fill = (body: HTMLElement, full: boolean, open: boolean) => {
    body.hidden = !open;
    body.replaceChildren();
    if (!open) return;
    if (args.length) body.append(h('dl.tool-args', args.flatMap(([k, v]) => [h('dt', k), h('dd', String(v))])));
    if (!call.result_summary) {
      body.append(h('p.small.muted', call.status === 'running' ? t(EN.running) : t(EN.noResult)));
      return;
    }
    const shown = full ? resultLines : resultLines.slice(0, RESULT_LINES);
    body.append(h('pre.tool-result', shown.join('\n')));
    if (long) {
      body.append(h('button.link.small.tool-more', {
        title: t(full ? EN.showLess : EN.showMore),
        on: {
          click: (e: Event) => {
            // Toggle on the live element, then refill from its new state.
            const st = openState.get(call.call_id) ?? { open: true, full: false };
            st.full = !st.full;
            openState.set(call.call_id, st);
            const b = (e.currentTarget as HTMLElement).closest('.tool-body') as HTMLElement | null;
            if (b) fill(b, st.full, true);
          },
        },
      }, t(full ? EN.showLess : EN.showMore)));
    }
  };

  const { open, full } = state();
  const body = h('div.tool-body');
  fill(body, full, open);

  const head = h('button.tool-head', {
    type: 'button',
    'aria-expanded': String(open),
    title: t(EN.toolExpand),
    on: {
      click: (e: Event) => {
        const next = !state().open;
        openState.set(call.call_id, { ...state(), open: next });
        (e.currentTarget as HTMLElement).setAttribute('aria-expanded', String(next));
        const b = (e.currentTarget as HTMLElement).closest('.tool-card')?.querySelector('.tool-body') as HTMLElement | null;
        if (b) fill(b, state().full, next);
      },
    },
  },
    icon(open ? 'chevronDown' : 'chevronRight', 12),
    icon(CATEGORY_ICON[call.category] ?? 'sparkle', 14),
    h('span.tool-name', call.name),
    h(`span.status-chip.${call.status}`, t(STATUS_LABEL[call.status] ?? call.status)),
    call.duration_ms !== null && call.duration_ms !== undefined && h('span.small.muted.tool-time', formatDuration(call.duration_ms)),
  );

  // A send or a draft left something the user can go to; the card says which.
  const links = resultLinks(call, actions);
  card.append(head, body);
  if (links) card.append(links);
  return card;
}

/** "Open in the editor" for a draft, "View Sent" for a send. */
function resultLinks(call: ChatToolCall, actions?: ToolActions): HTMLElement | null {
  const r = call.result;
  if (!r || !actions || call.status !== 'ok') return null;
  if (r.kind === 'draft') {
    return h('div.tool-links', h('button.link', {
      title: t(EN.openEditorTitle),
      on: { click: () => actions.openDraft(r.message_id ?? r.draft_id) },
    }, t(EN.openEditor)));
  }
  return h('div.tool-links', h('button.link', {
    title: t(EN.viewSentTitle),
    on: { click: () => actions.viewSent() },
  }, t(EN.viewSent)));
}

/** The status chip classes are on the card already; this keeps the label
 *  readable in the header summary too. */
export function toolSummary(calls: ChatToolCall[]): string {
  if (calls.length === 1) return t(EN.oneTool);
  return `${calls.length} ${t(EN.toolCalls)}`;
}
