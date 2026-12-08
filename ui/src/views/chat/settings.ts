// The chat's settings (T7): one dialog, eight sections, from 0090 §2–§9.
//
// Saving: the connection's address and the key each have a Save button; every
// other field saves as it changes (the whole configuration is sent each time),
// with a quiet toast, and what was typed stays if the save fails. The limits
// have their own Save button, because a value over a hard cap must never be
// sent at all.
//
// Sections are drawn once and not redrawn while the dialog is open: they hold
// fields being typed into, and swapping them would drop the caret. The few
// pieces that change after a save (key status, model list) are repainted on
// their own.

import { h, icon, patch } from '../../lib/dom';
import { confirmDialog, errorToast, modal, toast } from '../../lib/ui';
import { field } from './settings-form';
import type { ChatConfig, ChatConfigView, ChatModel, ChatToolCategory } from '../../types/chat';
import { chatApi } from './api';
import { CATEGORY_COPY, CATEGORY_ORDER, DANGER_TOGGLE_WARNING, EN, t } from './copy';
import { SETTINGS_WRITE_ALLOWLIST, cleanBaseUrl, defaultChatConfig, validBaseUrl } from './limits';
import { generationSection, limitsSection, networkSection } from './settings-form';

export interface SettingsHandlers {
  /** Every save, with the configuration and key status the backend returned. */
  onChange: (view: ChatConfigView) => void;
}

export async function openChatSettings(handlers: SettingsHandlers): Promise<void> {
  let view: ChatConfigView;
  try {
    view = await chatApi.getConfig();
  } catch (e) {
    errorToast(e);
    return;
  }

  const adopt = (next: ChatConfigView) => {
    view = next;
    handlers.onChange(view);
  };

  /** Saves the whole configuration; `what` is the change being confirmed. */
  const save = async (next: ChatConfig, what = t('Saved')): Promise<boolean> => {
    try {
      adopt(await chatApi.setConfig(next));
      toast(what, { quiet: true });
      paintKeyStatus();
      return true;
    } catch (e) {
      errorToast(e);
      return false;
    }
  };
  const change = (patchTo: Partial<ChatConfig>, what?: string) => save({ ...view.config, ...patchTo }, what);

  /** Repaints everything that key state or a new model list changes. */
  const paintKeyStatus = () => {
    for (const fn of keyPainters) fn();
  };
  const keyPainters: (() => void)[] = [];

  /** The section elements, in dialog order. */
  const els = {
    connect: h('section.cs-section'),
    models: h('section.cs-section'),
    prompt: h('section.cs-section'),
    tools: h('section.cs-section'),
    generation: generationSection(view, change),
    network: networkSection(view, change),
    limits: limitsSection(view, change),
    danger: h('section.cs-section'),
  };
  const body = h('div.chat-settings', Object.values(els));

  // ---------------------------------------------------------------- connection
  const base = h('input', { type: 'text', value: view.config.base_url, placeholder: 'https://api.example.com/v1', spellcheck: false, 'aria-label': t('Base URL') });
  const baseError = h('span.form-hint.error', { hidden: true });
  const key = h('input', { type: 'password', value: '', autocomplete: 'off', 'aria-label': t('API key') });
  const keyStatus = h('span.form-hint');
  const testResult = h('p.small.cs-test-result');
  const testBtn = h('button', { type: 'button', title: t('Ask the model service which models it offers') }, icon('refresh', 16), h('span', t('Test connection')));
  const saveKeyBtn = h('button', { type: 'button', title: t('Save this key'), disabled: true }, t('Save key'));
  const clearKeyBtn = h('button', { type: 'button', title: t('Remove the saved key'), on: { click: () => void clearKey() } }, t('Clear key'));

  const saveBase = async () => {
    const value = cleanBaseUrl(base.value);
    if (!validBaseUrl(value)) {
      baseError.textContent = t('Enter an http:// or https:// address.');
      baseError.hidden = false;
      base.classList.add('invalid');
      return;
    }
    baseError.hidden = true;
    base.classList.remove('invalid');
    if (value === view.config.base_url) return;
    if (await change({ base_url: value }, t('Address saved'))) base.value = view.config.base_url;
  };

  const saveKey = async () => {
    const value = key.value.trim();
    if (!value) return;
    try {
      adopt(await chatApi.setApiKey(value));
      key.value = '';
      toast(t('API key saved'), { quiet: true });
      paintKeyStatus();
      void drawModels();
    } catch (e) {
      errorToast(e);
    }
  };

  const clearKey = async () => {
    if (!(await confirmDialog(t('Remove the API key?'), t('The chat stops working until you enter a key again.'), t('Remove key'), true))) return;
    try {
      adopt(await chatApi.clearApiKey());
      toast(t('API key removed'), { quiet: true });
      paintKeyStatus();
    } catch (e) {
      errorToast(e);
    }
  };

  const test = async () => {
    testResult.textContent = t('Testing…');
    testResult.className = 'small cs-test-result';
    const override = cleanBaseUrl(base.value);
    try {
      const models = await chatApi.listModels({
        base_url_override: validBaseUrl(override) && override !== view.config.base_url ? override : undefined,
        api_key_override: key.value.trim() || undefined,
      });
      testResult.textContent = models.length ? `${t('Connected')} · ${models.length} ${t('models')}` : t('Connected, but it offers no models.');
      testResult.className = 'small cs-test-result ok';
      drawModels(models);
    } catch (e) {
      // The provider's own words stay as written; ours are translated.
      testResult.textContent = `${t('Couldn’t connect')}: ${e instanceof Error ? e.message : String(e)}`;
      testResult.className = 'small cs-test-result error';
    }
  };

  keyPainters.push(() => {
    keyStatus.textContent = view.has_api_key
      ? view.api_key_hint ? `${t('Saved')} ····${view.api_key_hint}` : t('Saved')
      : t('Not set');
    keyStatus.className = `form-hint${view.has_api_key ? '' : ' muted'}`;
    key.placeholder = view.has_api_key ? t('A key is saved. Type a new one to replace it.') : t('Not set');
    clearKeyBtn.disabled = !view.has_api_key;
    saveKeyBtn.disabled = !key.value.trim();
  });
  key.addEventListener('input', paintKeyStatus);
  testBtn.addEventListener('click', () => void test());
  saveKeyBtn.addEventListener('click', () => void saveKey());

  patch(els.connect,
    h('h2', t('Connection')),
    field(t('Base URL'), h('div.cs-field-row', base, h('button', { type: 'button', title: t('Save the address'), on: { click: () => void saveBase() } }, h('span', t('Save')))), baseError),
    field(t('API key'), h('div.cs-field-row', key, saveKeyBtn, clearKeyBtn), keyStatus),
    h('div.row', testBtn),
    testResult,
  );

  // ---------------------------------------------------------------- models
  /** `fetched` is what /models just returned; its ids are merged with the
   *  saved list, keeping the permission each known model already had. */
  async function drawModels(fetched?: string[]) {
    if (fetched) {
      const known = new Map(view.config.models.map((m) => [m.id, m]));
      // A model the service offers that isn't known starts read-only.
      const models = fetched.map((id) => known.get(id) ?? { id, label: id, permission: 'read_only' as const });
      if (JSON.stringify(models) !== JSON.stringify(view.config.models)) await change({ models }, t('Models updated'));
    }
    const models = view.config.models;
    const current = h('select', { 'aria-label': t('Current model') },
      models.map((m) => h('option', { value: m.id, selected: view.config.model === m.id }, m.label || m.id)));
    current.addEventListener('change', () => void change({ model: chosen(current) || null }, t('Model changed')));
    const manual = h('input', { type: 'text', placeholder: t('Add a model by its id'), 'aria-label': t('Model id') });
    const add = async () => {
      const id = manual.value.trim();
      if (!id || models.some((m) => m.id === id)) return;
      if (await change({ models: [...models, { id, label: id, permission: 'read_only' }] }, t('Model added'))) {
        manual.value = '';
        await drawModels();
      }
    };
    const list = models.length
      ? h('div.cs-model-list', models.map((m) => modelRow(m, models)))
      : h('p.small.muted', t('No models yet. Test the connection to fetch them, or add one below.'));
    patch(els.models,
      h('h2', t('Model')),
      h('p.muted.small', t('A model’s permission only changes what the chat offers it by default. What the model may actually do is the tool switches below.')),
      list,
      h('div.cs-field-row', manual, h('button', { type: 'button', title: t('Add this model to the list'), on: { click: () => void add() } }, icon('plus', 16), h('span', t('Add')))),
      field(t('Current model'), current),
    );
  }

  /** One model: what it's called, how far it's trusted, and a way to drop it.
   *  Saves wait for the server before the list is redrawn, so a failure leaves
   *  the list as it was. */
  function modelRow(m: ChatModel, models: ChatModel[]): HTMLElement {
    const perm = h('select', { 'aria-label': t('Permission') },
      ([['read_only', t('Read only')], ['standard', t('Standard')], ['full', t('Full')]] as [ChatModel['permission'], string][])
        .map(([v, l]) => h('option', { value: v, selected: m.permission === v }, l)));
    perm.addEventListener('change', async () => {
      const next = chosen(perm) as ChatModel['permission'];
      if (await change({ models: models.map((x) => (x.id === m.id ? { ...x, permission: next } : x)) })) await drawModels();
      else perm.value = m.permission;
    });
    const remove = h('button.icon-btn', {
      type: 'button',
      title: t('Remove this model'),
      'aria-label': t('Remove this model'),
      on: {
        click: async () => {
          const saved = await change({ models: models.filter((x) => x.id !== m.id), model: view.config.model === m.id ? null : view.config.model }, t('Model removed'));
          if (saved) await drawModels();
        },
      },
    }, icon('close', 14));
    return h('div.cs-row.cs-model', h('span.grow', m.label || m.id), perm, remove);
  }

  // ---------------------------------------------------------------- prompt
  const promptArea = h('textarea.prompt-area', { rows: '8', 'aria-label': t('System prompt') });
  promptArea.value = view.config.system_prompt;
  promptArea.addEventListener('change', () => {
    if (promptArea.value !== view.config.system_prompt) void change({ system_prompt: promptArea.value }, t('Prompt saved'));
  });
  patch(els.prompt,
    h('h2', t('System prompt')),
    h('p.muted.small', t('Your instructions go after the safety note above. You can change or delete your own text here; the note is always kept.')),
    h('div.readonly-note', { role: 'note' },
      h('strong', t(EN.safeNoteHeading)),
      h('p', view.safety_note)),
    promptArea,
    h('div.row', h('button', {
      type: 'button',
      title: t('Reset only your prompt; the safety note stays'),
      on: {
        click: () => {
          promptArea.value = '';
          void change({ system_prompt: '' }, t('Prompt reset'));
        },
      },
    }, t('Reset to default'))),
  );

  // ---------------------------------------------------------------- tools
  const toolRows = new Map<ChatToolCategory, HTMLElement>();
  const paintTools = () => {
    for (const [cat, row] of toolRows) {
      row.classList.toggle('on', view.config.tools[cat]);
      const box = row.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      box.checked = view.config.tools[cat];
      const allow = row.querySelector<HTMLElement>('.cs-allowlist');
      if (allow) allow.hidden = !(cat === 'settings_write' && view.config.tools[cat]);
    }
  };
  patch(els.tools,
    h('h2', t('Tools')),
    h('p.muted.small', t('Each switch is a whole category. Turning one off stops every tool in it, whatever the model asks for.')),
    CATEGORY_ORDER.map((cat) => toolRow(cat)),
  );

  function toolRow(cat: ChatToolCategory): HTMLElement {
    const copy = CATEGORY_COPY[cat];
    const box = h('input', { type: 'checkbox', checked: view.config.tools[cat], 'aria-label': t(copy.label), on: { change: () => void toggleCategory(cat, box) } });
    // The fields settings_write may change are a fixed list (0090 §4), shown
    // only while the category is on.
    const listed = view.settings_write_allowlist ?? [];
    const allow = cat === 'settings_write' && h('div.cs-allowlist', { hidden: !view.config.tools[cat] },
      h('span.small.muted', t('It may change only:')),
      h('ul.plain-list', listed.map((k) => h('li.small', t(labelOf(k))))));
    const row = h(`div.cs-row.cs-tool${copy.danger ? '.danger' : ''}`, box,
      h('div.grow',
        h('span.tool-label', copy.danger ? icon('warning', 13) : null, h('span', t(copy.label))),
        h('p.small.muted', t(copy.help)),
        allow || null));
    toolRows.set(cat, row);
    return row;
  }

  /** Turning `send` or `settings_write` on for the first time asks once, plainly. */
  async function toggleCategory(cat: ChatToolCategory, box: HTMLInputElement) {
    const on = box.checked;
    if (on && (cat === 'send' || cat === 'settings_write')) {
      if (!(await confirmDialog(t('Turn this on?'), t(DANGER_TOGGLE_WARNING[cat]), t(EN.yes), true))) {
        box.checked = false;
        paintTools();
        return;
      }
    }
    const tools = { ...view.config.tools, [cat]: on };
    if (!(await change({ tools }, on ? t('Turned on') : t('Turned off')))) box.checked = !on;
    paintTools();
  }

  // ---------------------------------------------------------------- danger zone
  const resetChat = h('button.danger', {
    type: 'button',
    title: t('Reset every chat setting, including the API key'),
    on: {
      click: async () => {
        if (!(await confirmDialog(t('Reset chat settings?'), t('This clears the model address, models, prompt and tool switches, and turns Send and Change settings back off.'), t('Reset')))) return;
        if (await save(defaultChatConfig(), t('Chat settings reset'))) {
          void drawModels();
          paintTools();
          promptArea.value = view.config.system_prompt;
        }
      },
    },
  }, t('Reset chat settings'));
  patch(els.danger,
    h('h2', t('Danger zone')),
    h('p.muted.small', t('These remove the key or every chat setting. The rest of Satchel is left alone.')),
    h('div.cs-danger',
      h('button.danger', {
        type: 'button',
        title: t('Remove the saved API key; the rest of the setup stays'),
        on: { click: () => void clearKey() },
      }, t('Clear API key')),
      resetChat),
  );
  keyPainters.push(() => {
    const btn = els.danger.querySelector<HTMLButtonElement>('.cs-danger button');
    if (btn) btn.disabled = !view.has_api_key;
  });

  const m = modal(t(EN.settings), body, { wide: true, footer: h('div.row.end', h('button', { title: t('Close'), on: { click: () => m.close() } }, t('Done'))) });
  void drawModels();
  paintKeyStatus();
}

// ------------------------------------------------------------------ helpers

/** The value picked in a select: `selectedOptions` isn't everywhere (linkedom
 *  in the tests has no such list), but the selected option is. */
function chosen(select: HTMLSelectElement): string {
  return [...select.options].find((o) => o.selected)?.value ?? '';
}

/** A white-listed settings key as the label Satchel's settings use for it. */
function labelOf(key: string): string {
  return SETTINGS_WRITE_ALLOWLIST.find((f) => f.key === key)?.label ?? key;
}
