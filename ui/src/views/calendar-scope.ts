// Asking how far a change to one occurrence of a repeating event reaches (0087).

import { chooseDialog } from '../lib/ui';
import type { RecurrenceScope } from '../types';

/** Ask whether a change or delete is for this occurrence, it and those after
 *  it, or the whole series; null when cancelled. `canThis` is false when the
 *  change can't apply to one occurrence alone (its repeat rule changed). */
export function askScope(action: 'change' | 'delete', canThis = true): Promise<RecurrenceScope | null> {
  const verb = action === 'delete' ? 'Delete' : 'Change';
  const choices: { label: string; title: string; value: RecurrenceScope }[] = [
    { label: 'All events', title: `${verb} every occurrence of the series`, value: 'all' },
    { label: 'This and following', title: `${verb} this occurrence and every one after it`, value: 'following' },
  ];
  if (canThis) choices.push({ label: 'This event', title: `${verb} only this occurrence`, value: 'this' });
  const message = action === 'delete'
    ? 'This is a repeating event. Which occurrences do you want to delete?'
    : canThis
      ? 'This is a repeating event. Which occurrences should the change apply to?'
      : 'You changed how this event repeats, so the change can’t apply to this occurrence alone.';
  return chooseDialog(action === 'delete' ? 'Delete repeating event' : 'Change repeating event', message, choices, `Don’t ${action} anything`);
}
