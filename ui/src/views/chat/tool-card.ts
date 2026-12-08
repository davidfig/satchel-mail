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

export function renderToolCall(call: ChatToolCall, actions?: ToolActions): HTMLElement {
  const expanded = h('div.tool-body', { hidden: true });
  const more = h('button.link.small.tool-more');
  let open = false;
  let full = false;

  const args = Object.entries(call.args_summary ?? {}).filter(([, v]) => v !== null && v !== undefined);
  const resultLines = (call.result_summary ?? '').split('\n');
  const long = resultLines.length > RESULT_LINES;

  const showResult = () => {
    const shown = full ? resultLines : resultLines.slice(0, RESULT_LINES);
    more.textContent = long ? t(full ? EN.showLess : EN.showMore) : '';
    more.hidden = !long;
    return h('pre.tool-result', shown.join('\n'));
  };

  const paint = () => {
    expanded.hidden = !open;
    expanded.replaceChildren();
    if (!open) return;
    if (args.length) {
      expanded.append(
        h('dl.tool-args', args.flatMap(([k, v]) => [h('dt', k), h('dd', String(v))])),
      );
    }
    if (call.result_summary) {
      expanded.append(showResult(), more);
    } else {
      expanded.append(h('p.small.muted', call.status === 'running' ? t(EN.running) : t(EN.noResult)));
    }
  };

  more.addEventListener('click', () => {
    full = !full;
    paint();
  });

  const head = h('button.tool-head', {
    type: 'button',
    'aria-expanded': 'false',
    title: t(EN.toolExpand),
    on: {
      click: (e: Event) => {
        open = !open;
        (e.currentTarget as HTMLElement).setAttribute('aria-expanded', String(open));
        paint();
      },
    },
  },
    icon(open ? 'chevronDown' : 'chevronRight', 12),
    icon(CATEGORY_ICON[call.category] ?? 'sparkle', 14),
    h('span.tool-name', call.name),
    h(`span.status-chip.${call.status}`, t(STATUS_LABEL[call.status] ?? call.status)),
    call.duration_ms !== null && call.duration_ms !== undefined && h('span.small.muted.tool-time', formatDuration(call.duration_ms)),
  );

  paint();
  // A send or a draft left something the user can go to; the card says which.
  const links = resultLinks(call, actions);
  return h('div.tool-card', { dataset: { call: call.call_id } }, head, expanded, links);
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
