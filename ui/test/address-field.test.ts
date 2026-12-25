// The composer's address lines: suggestions, Tab, and the commas between addresses.

import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { beforeEach, describe, test } from 'node:test';
import { parseHTML } from 'linkedom';

// Vite's extensionless imports, and a stand-in for the API (which needs a host).
registerHooks({
  resolve(spec, context, next) {
    if (spec.endsWith('/api')) return { url: 'data:text/javascript,export const api = globalThis.fakeApi', shortCircuit: true };
    return next(/^\.\.?\/(?!.*\.ts$)/.test(spec) ? `${spec}.ts` : spec, context);
  },
});

const PEOPLE = [
  { name: 'Alice', email: 'alice@satchel.test' },
  { name: 'Doe, John', email: 'john@satchel.test' },
  { name: 'Alan', email: 'alan@satchel.test' },
  { name: null, email: 'bob@satchel.test' },
];
const ALICE = 'Alice <alice@satchel.test>';
const JOHN = '"Doe, John" <john@satchel.test>';
const SMITH = '"Smith, Al" <al@x.test>';
let asked: string[] = [];
/** How long the API takes to answer. */
let lag = 0;
const { document, Node, Element, Event } = parseHTML('<!doctype html><html><body></body></html>');
let focused: unknown = null;
Object.defineProperty(document, 'activeElement', { get: () => focused });
Object.assign(globalThis, {
  document, Node, Element, innerWidth: 800, innerHeight: 600, addEventListener() {}, removeEventListener() {},
  fakeApi: {
    suggestAddresses: async (q: string) => {
      asked.push(q);
      if (lag) await wait(lag);
      return PEOPLE.filter((p) => `${p.name} ${p.email}`.toLowerCase().includes(q.toLowerCase()));
    },
  },
});
// What linkedom leaves out of a text field.
const proto = Object.getPrototypeOf(document.createElement('input'));
for (const [k, value] of Object.entries({
  getBoundingClientRect: () => ({ left: 0, top: 0, bottom: 20, right: 300, width: 300, height: 20 }),
  getClientRects: () => [{}],
  scrollIntoView: () => {},
})) Object.defineProperty(Element.prototype, k, { value, configurable: true });
Object.assign(proto, {
  setSelectionRange(this: HTMLInputElement, a: number, b: number) { [this.selectionStart, this.selectionEnd] = [a, b]; },
  setRangeText(this: HTMLInputElement, text: string, a: number, b: number) {
    const at = this.selectionStart!;
    this.value = this.value.slice(0, a) + text + this.value.slice(b);
    this.selectionStart = this.selectionEnd = Math.min(at, this.value.length);
  },
  focus(this: HTMLInputElement) {
    if (focused === this) return;
    // Nothing has the focus during the event, as in a browser.
    const left = focused as HTMLElement | null;
    focused = null;
    left?.dispatchEvent(new Event('blur'));
    focused = this;
    this.dispatchEvent(new Event('focus'));
  },
});

const { addrField } = await import('../src/views/mail/address-field.ts');
const { parseAddresses } = await import('../src/lib/format.ts');

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
let input: HTMLInputElement;
let next: HTMLInputElement;
let sent = '';

function open(value = '') {
  document.body.innerHTML = '';
  lag = 0;
  focused = null;
  asked = [];
  sent = value;
  const row = addrField('To', value, (v) => (sent = v));
  input = row.querySelector('input')!;
  next = document.createElement('input');
  document.body.append(row, next);
  input.focus();
  input.setSelectionRange(value.length, value.length);
}
const caretTo = (at: number) => input.setSelectionRange(at, at);
/** Types or pastes `text` at the caret. */
function put(text: string) {
  const at = input.selectionStart!;
  input.value = input.value.slice(0, at) + text + input.value.slice(at);
  caretTo(at + text.length);
  input.dispatchEvent(new Event('input'));
}
const type = (text: string) => [...text].forEach(put);
function backspace() {
  const at = input.selectionStart!;
  input.value = input.value.slice(0, at - 1) + input.value.slice(at);
  caretTo(at - 1);
  input.dispatchEvent(new Event('input'));
}
/** Presses a key; true if the field took it (so Tab wouldn't move focus). */
function press(key: string, mods = {}) {
  const e = Object.assign(new Event('keydown', { cancelable: true, bubbles: true }), { key, ...mods });
  input.dispatchEvent(e);
  return e.defaultPrevented;
}
const options = () => [...document.querySelectorAll('.menu [role="option"]')];
const shown = () => wait(180);

beforeEach(() => open());

describe('commas', () => {
  test('none after a picked address', async () => {
    type('ali');
    await shown();
    options()[0].dispatchEvent(new Event('click'));
    assert.equal(input.value, ALICE);
    assert.equal(sent, ALICE);
    assert.equal(options().length, 0);
  });

  test('typing on after a picked address starts another', async () => {
    type('bob');
    press('Tab');
    await wait(0);
    assert.equal(input.value, 'bob@satchel.test');
    type('john');
    assert.equal(input.value, 'bob@satchel.test, john');
    press('Tab');
    await wait(0);
    assert.equal(input.value, `bob@satchel.test, ${JOHN}`);
    assert.deepEqual(parseAddresses(sent).map((a) => a.email), ['bob@satchel.test', 'john@satchel.test']);
    type('x');
    assert.equal(sent, `bob@satchel.test, ${JOHN}, x`);
  });

  test('a typed comma, semicolon or space isn’t doubled', () => {
    for (const [typed, want] of [[', b', `${ALICE}, b`], [';b', `${ALICE};b`], [' b', `${ALICE}, b`]]) {
      open(ALICE);
      type(typed);
      assert.equal(input.value, want);
    }
  });

  test('a list pasted after an address is kept apart', () => {
    open(ALICE);
    put(`c@d.test, ${JOHN}`);
    assert.equal(input.value, `${ALICE}, c@d.test, ${JOHN}`);
  });

  test('an address being typed or corrected is left alone', () => {
    open('bob@x.co');
    type('m');
    assert.equal(input.value, 'bob@x.com');
    open(ALICE);
    backspace();
    type('>');
    assert.equal(input.value, ALICE);
  });

  test('one left at the end goes when the field is left', () => {
    type('carol@x.test, ');
    next.focus();
    assert.equal(input.value, 'carol@x.test');
    input.focus();
    type('d');
    assert.equal(input.value, 'carol@x.test, d');
  });
});

describe('picking in a list', () => {
  test('replaces only the address at the caret', async () => {
    open(`${JOHN}, , bob@satchel.test`);
    input.setSelectionRange(JOHN.length + 2, JOHN.length + 2);
    type('ali');
    press('Tab');
    await wait(0);
    assert.equal(input.value, `${JOHN}, ${ALICE}, bob@satchel.test`);
    assert.equal(input.selectionStart, `${JOHN}, ${ALICE}`.length);
  });

  test('a quoted name is looked up past its comma, and the rest is kept', async () => {
    open(', bob@satchel.test');
    input.setSelectionRange(0, 0);
    type('"Doe, J');
    press('Tab');
    await wait(0);
    assert.deepEqual(asked, ['Doe, J']);
    assert.equal(input.value, `${JOHN}, bob@satchel.test`);
  });
});

describe('what a pick may change', () => {
  test('only the address looked up, not one the caret moved to', async () => {
    for (const key of ['Tab', 'Enter', 'click']) {
      open('carol@x.test, ');
      type('al');
      await shown();
      caretTo(5);
      if (key === 'click') options()[0].dispatchEvent(new Event('click'));
      else assert.equal(press(key), false, key);
      assert.equal(input.value, 'carol@x.test, al', key);
      assert.equal(options().length, 0, key);
    }
    open('carol@x.test, ');
    lag = 30;
    type('al');
    press('Tab');
    caretTo(5);
    await wait(50);
    assert.equal(input.value, 'carol@x.test, al');
    assert.ok(focused === input);
  });

  test('moving the caret away closes the list', async () => {
    type('x, al');
    await shown();
    document.dispatchEvent(new Event('selectionchange'));
    assert.equal(options().length, 2);
    caretTo(0);
    document.dispatchEvent(new Event('selectionchange'));
    assert.equal(options().length, 0);
  });

  test('an address after the caret is kept, with a comma before it', async () => {
    for (const after of ['bob@satchel.test', 'Bob <bob@satchel.test>', `${SMITH}, bob@satchel.test`]) {
      for (const how of ['Tab', 'click']) {
        open(after);
        caretTo(0);
        type('ali ');
        await shown();
        if (how === 'Tab') press('Tab');
        else options()[0].dispatchEvent(new Event('click'));
        assert.equal(input.value, `${ALICE}, ${after}`);
        assert.equal(sent, input.value);
        assert.equal(input.selectionStart, ALICE.length);
      }
    }
  });

  test('nothing is offered while changing part of an address', async () => {
    for (const [value, at] of [['bo@x.test', 2], ['Al Smith <x@x.test>', 2], ['"Al, John" <x@x.test>', 3], ['bob@x.test', 0]] as const) {
      open(value);
      caretTo(at);
      type('al');
      await shown();
      assert.equal(options().length, 0, value);
      assert.equal(press('Tab'), false, value);
    }
  });

  test('an open quote doesn’t reach into the next name’s quotes', async () => {
    open(`, ${SMITH}, bob@satchel.test`);
    caretTo(0);
    type('"Doe, J');
    press('Tab');
    await wait(0);
    assert.equal(input.value, `${JOHN}, ${SMITH}, bob@satchel.test`);
  });
});

describe('leaving and coming back', () => {
  const leave = () => { next.focus(); input.focus(); caretTo(input.value.length); };

  test('a finished address stays finished while another is edited', () => {
    type('carol@x.test, dave@x.test, ');
    leave();
    caretTo(5);
    type('e');
    caretTo(input.value.length);
    type('john');
    assert.equal(input.value, 'carole@x.test, dave@x.test, john');
  });

  test('a comma deleted on purpose isn’t put back', () => {
    type('bob@x.co, ');
    backspace();
    backspace();
    type('m');
    assert.equal(input.value, 'bob@x.com');
    type(', ');
    leave();
    type(',');
    backspace();
    type('x');
    assert.equal(input.value, 'bob@x.comx');
  });

  test('only a comma is taken off, and only one between addresses', () => {
    type('Mary ');
    leave();
    type('Smith <mary@x.test>');
    assert.equal(input.value, 'Mary Smith <mary@x.test>');
    open();
    type('"Doe, ');
    leave();
    assert.equal(input.value, '"Doe, ');
  });
});

describe('the list while typing on', () => {
  test('Enter doesn’t pick from an older list', async () => {
    type('al');
    await shown();
    type('an');
    assert.equal(press('Enter'), true);
    await wait(0);
    assert.equal(input.value, 'Alan <alan@satchel.test>');
  });

  test('Escape drops a lookup on its way', async () => {
    type('al');
    await shown();
    type('i');
    press('Escape');
    assert.equal(press('Tab'), false);
    await shown();
    assert.equal(options().length, 0);
    assert.equal(input.value, 'ali');
  });

  test('a chosen suggestion stays chosen when an answer comes in', async () => {
    const chosen = () => options().filter((o) => o.getAttribute('aria-selected') === 'true').map((o) => o.textContent);
    type('a');
    type('l');
    await shown();
    type('i');
    backspace();
    press('ArrowDown');
    await shown();
    assert.deepEqual(chosen(), ['Alan <alan@satchel.test>']);
    assert.equal(input.getAttribute('aria-activedescendant'), options()[1].id);
    // Not listed any more: nothing takes its place.
    type('i');
    press('ArrowDown');
    await shown();
    assert.deepEqual(chosen(), []);
    assert.equal(input.getAttribute('aria-activedescendant'), null);
    assert.equal(press('Tab'), false);
  });

  test('keys belong to the input method while it composes', async () => {
    for (const mods of [{ isComposing: true }, { keyCode: 229 }]) {
      for (const key of ['Enter', 'Tab', 'ArrowDown', 'Escape']) {
        open();
        type('al');
        await shown();
        assert.equal(press(key, mods), false, key);
        assert.equal(input.value, 'al');
        assert.equal(options().length, 2);
        open();
        type('al');
        assert.equal(press(key, mods), false, key);
      }
    }
  });

  test('composed text gets its comma and its suggestions once it’s done', async () => {
    open(ALICE);
    input.value += 'jo';
    caretTo(input.value.length);
    input.dispatchEvent(Object.assign(new Event('input'), { isComposing: true }));
    assert.equal(input.value, `${ALICE}jo`);
    input.dispatchEvent(new Event('compositionend'));
    assert.equal(input.value, `${ALICE}, jo`);
    await shown();
    assert.equal(options().length, 1);
  });
});

describe('Tab', () => {
  test('picks the first suggestion, then moves on', async () => {
    type('al');
    await shown();
    assert.equal(press('Tab'), true);
    assert.equal(input.value, ALICE);
    assert.equal(press('Tab'), false);
  });

  test('picks the one moved to', async () => {
    type('al');
    await shown();
    press('ArrowDown');
    press('Tab');
    assert.equal(input.value, 'Alan <alan@satchel.test>');
  });

  test('pressed before the list, picks from it as soon as it’s in', async () => {
    type('ali');
    assert.equal(press('Tab'), true);
    await wait(0);
    assert.equal(input.value, ALICE);
    assert.ok(focused === input);
    await shown();
    assert.deepEqual(asked, ['ali']);
    assert.equal(options().length, 0);
  });

  test('pressed before the list, doesn’t pick from an older one', async () => {
    type('al');
    await shown();
    type('an');
    press('Tab');
    await wait(0);
    assert.equal(input.value, 'Alan <alan@satchel.test>');
  });

  test('moves on when nothing matches', async () => {
    type('zz');
    press('Tab');
    await wait(0);
    assert.ok(focused === next);
    assert.equal(input.value, 'zz');
  });

  test('is left alone with nothing to complete', async () => {
    assert.equal(press('Tab'), false);
    type('a');
    assert.equal(press('Tab'), false);
    open(ALICE);
    await shown();
    assert.equal(press('Tab'), false);
    assert.deepEqual(asked, []);
    open();
    type('alice@satchel.test');
    assert.equal(press('Tab'), false);
    await shown();
    assert.equal(options().length, 1);
    assert.equal(press('Tab'), false);
    assert.equal(input.value, 'alice@satchel.test');
  });

  test('Shift+Tab always moves back, and Escape closes the list', async () => {
    type('ali');
    assert.equal(press('Tab', { shiftKey: true }), false);
    await shown();
    assert.equal(press('Tab', { shiftKey: true }), false);
    assert.equal(press('Escape'), true);
    assert.equal(options().length, 0);
    assert.equal(press('Tab'), false);
    assert.equal(input.value, 'ali');
  });

  /** Another window comes to the front, then this one again. The field stays
   *  the active element. */
  const switchWindows = () => { for (const e of ['blur', 'focus']) input.dispatchEvent(new Event(e)); };

  test('still works after switching windows while typing', async () => {
    type('ali');
    await shown();
    switchWindows();
    await shown();
    assert.equal(options().length, 1);
    press('Tab');
    assert.equal(input.value, ALICE);

    // In front of an address, with the space typed after coming back.
    open(SMITH);
    caretTo(0);
    type('ali');
    switchWindows();
    type(' ');
    await shown();
    press('Tab');
    assert.equal(input.value, `${ALICE}, ${SMITH}`);

    // A comma at the end stays, so the text is still what was typed.
    open(`${SMITH}, `);
    caretTo(0);
    type('ali');
    switchWindows();
    assert.equal(input.value, `ali${SMITH}, `);
    type(' ');
    await shown();
    press('Tab');
    assert.equal(input.value, `${ALICE}, ${SMITH}, `);
  });

  test('doesn’t take text that changed or moved while away for what was typed', async () => {
    // Leaving for another field drops the last comma.
    open(`${SMITH}, `);
    caretTo(0);
    type('ali ');
    next.focus();
    input.focus();
    await shown();
    assert.equal(options().length, 0);
    assert.equal(press('Tab'), false);
    assert.equal(input.value, `ali ${SMITH}`);

    open(SMITH);
    caretTo(0);
    type('ali ');
    switchWindows();
    caretTo(6);
    await shown();
    assert.equal(options().length, 0);
    assert.equal(press('Tab'), false);
  });

  test('turns off spelling changes', () => {
    assert.equal(input.getAttribute('spellcheck'), 'false');
    assert.equal(input.getAttribute('autocorrect'), 'off');
  });
});
