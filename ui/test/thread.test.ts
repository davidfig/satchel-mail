// Run with `npm test`. Samples are shaped like the core's sanitizer output: only the
// attributes it keeps (class, style, dir, div id, blockquote type) survive.

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { DOMParser } from 'linkedom';
import { findDeceptiveLink, latestFromOthers, followHref, followTarget, linkScheme, looksDesigned, looksAsSent, messageParts, planFold, routeLinks, splitForward, splitReply, splitTextForward, splitTextReply, stripHtmlQuotes, threadMarkdown, trimUrl } from '../src/lib/thread.ts';
import type { MessageDetail } from '../src/types/index.ts';

globalThis.DOMParser = DOMParser as unknown as typeof globalThis.DOMParser;

describe('findDeceptiveLink', () => {
  const link = { url: 'https://Click.Evil.test/a b?x=1', shown: 'bank.com', actual: 'click.evil.test' };

  test('matches the address a click reports, however the browser normalized it', () => {
    assert.equal(findDeceptiveLink('https://click.evil.test/a%20b?x=1', [link]), link);
  });

  test('another link on the same host is not it', () => {
    assert.equal(findDeceptiveLink('https://click.evil.test/other', [link]), undefined);
    assert.equal(findDeceptiveLink('https://click.evil.test/a%20b?x=1', []), undefined);
  });

  test('a malformed address only matches itself', () => {
    assert.equal(findDeceptiveLink('not a url', [{ ...link, url: 'not a url' }])?.shown, 'bank.com');
    assert.equal(findDeceptiveLink('not a url', [link]), undefined);
  });
});

/** Asserts the reply text survives, the history is gone, and the original is kept for "show quoted text". */
function expectStripped(html: string, kept: string[], gone: string[]) {
  const r = stripHtmlQuotes(html);
  for (const k of kept) assert.ok(r.html.includes(k), `expected to keep ${JSON.stringify(k)} in ${r.html}`);
  for (const g of gone) assert.ok(!r.html.includes(g), `expected to drop ${JSON.stringify(g)} from ${r.html}`);
  assert.equal(r.quoted, html);
}

describe('stripHtmlQuotes', () => {
  test('Gmail', () => {
    expectStripped(
      '<div dir="ltr">Sounds good, see you Monday.</div><br><div class="gmail_quote"><div dir="ltr" class="gmail_attr">On Mon, Oct 20, 2026 at 9:26 AM Bob &lt;bob@satchel.test&gt; wrote:<br></div><blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex"><div dir="ltr">Can we kick off on Monday?</div></blockquote></div>',
      ['Sounds good, see you Monday.'],
      ['wrote:', 'Can we kick off', 'gmail_quote'],
    );
  });

  test('Apple Mail, attribution inside its own cite block', () => {
    expectStripped(
      '<div dir="auto">Works for me.</div><div dir="auto"><br><blockquote type="cite">On Oct 20, 2026, at 9:26 AM, Bob &lt;bob@satchel.test&gt; wrote:<br><br></blockquote></div><blockquote type="cite"><div dir="ltr">Can we kick off on Monday?</div></blockquote>',
      ['Works for me.'],
      ['wrote:', 'Can we kick off', 'blockquote'],
    );
  });

  test('Apple Mail, attribution line just before the quote', () => {
    expectStripped(
      '<div>Works for me.</div><div>On Oct 20, 2026, at 9:26 AM, Bob wrote:</div><blockquote type="cite"><div>Can we kick off on Monday?</div></blockquote>',
      ['Works for me.'],
      ['wrote:', 'Can we kick off'],
    );
  });

  test('Outlook on the web', () => {
    expectStripped(
      '<div class="elementToProof" style="font-family:Aptos">Approved.</div><div id="appendonsend"></div><hr style="display:inline-block;width:98%"><div id="divRplyFwdMsg" dir="ltr"><font face="Calibri, sans-serif" style="font-size:11pt" color="#000000"><b>From:</b> Carol &lt;carol@satchel.test&gt;<br><b>Sent:</b> Monday, October 20, 2026 2:26 PM<br><b>To:</b> Alice<br><b>Subject:</b> Q3 budget</font><div>&nbsp;</div></div><div><div dir="ltr">Any thoughts? Need to lock it by Friday.</div></div>',
      ['Approved.'],
      ['From:', 'Any thoughts', '<hr'],
    );
  });

  test('Outlook desktop, no markers but a From/Sent/Subject header', () => {
    expectStripped(
      '<div class="WordSection1"><p class="MsoNormal">Let\'s keep travel as-is.</p><p class="MsoNormal">&nbsp;</p><div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in"><p class="MsoNormal"><b>From:</b> Dan &lt;dan@satchel.test&gt;<br><b>Sent:</b> Tuesday, October 21, 2026 11:02 AM<br><b>To:</b> Bob<br><b>Subject:</b> RE: Q3 budget</p></div><p class="MsoNormal">&nbsp;</p><p class="MsoNormal">Travel is already 15% under last year.</p></div>',
      ["Let's keep travel as-is.", 'WordSection1'],
      ['From:', 'Travel is already'],
    );
  });

  test('Outlook desktop, Date: instead of Sent:', () => {
    expectStripped(
      '<p>Thanks!</p><div><p><b>From:</b> Dan<br><b>Date:</b> Tuesday, October 21, 2026<br><b>Subject:</b> Q3</p></div><p>Old text</p>',
      ['Thanks!'],
      ['From:', 'Old text'],
    );
  });

  test('Thunderbird', () => {
    expectStripped(
      '<p>Sure, Thursday works.</p><div class="moz-cite-prefix">On 10/20/26 9:26 AM, Bob wrote:<br></div><blockquote type="cite"><p>Thursday?</p></blockquote>',
      ['Sure, Thursday works.'],
      ['wrote:', 'Thursday?'],
    );
  });

  test('Yahoo, by class', () => {
    expectStripped(
      '<div class="ydp1"><div>Yes please.</div></div><div class="yahoo_quoted"><div>On Monday, October 20, 2026, Bob wrote:</div><blockquote><div>Lunch?</div></blockquote></div>',
      ['Yes please.'],
      ['wrote:', 'Lunch?'],
    );
  });

  test('Yahoo, by id', () => {
    expectStripped(
      '<div>Yes please.</div><div id="yahoo_quoted_8812"><div>On Monday, Bob wrote:</div><blockquote><div>Lunch?</div></blockquote></div>',
      ['Yes please.'],
      ['wrote:', 'Lunch?'],
    );
  });

  test('cuts at the first marker when the history nests several clients', () => {
    expectStripped(
      '<div>Agreed.</div><div class="gmail_quote">On Tue, Dan wrote:<blockquote class="gmail_quote"><div id="divRplyFwdMsg"><b>From:</b> Bob</div><div>Older</div></blockquote></div>',
      ['Agreed.'],
      ['Dan wrote', 'Older', 'From:'],
    );
  });

  test('leaves mail without quoted history alone', () => {
    const html = '<div>Hi Alice,</div><blockquote><p>A plain blockquote is content, not history.</p></blockquote><p>Bob</p>';
    assert.deepEqual(stripHtmlQuotes(html), { html, quoted: null });
  });

  test('keeps the original when nothing but history would be left', () => {
    const html = '<br><div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------</div><div>Original text</div></div>';
    assert.deepEqual(stripHtmlQuotes(html), { html, quoted: null });
  });

  test('keeps an image-only reply', () => {
    const r = stripHtmlQuotes('<div><img src="data:image/png;base64,AAAA" alt="chart"></div><div class="gmail_quote">On Mon, Bob wrote:<blockquote>Send the chart?</blockquote></div>');
    assert.ok(r.html.includes('<img'));
    assert.ok(!r.html.includes('Send the chart'));
  });

  test('known limitation: text written below the quote is folded with it', () => {
    const r = stripHtmlQuotes('<div>See inline.</div><div class="gmail_quote"><blockquote>Question 1?</blockquote><div>Answer 1.</div></div><div>Thanks</div>');
    assert.ok(r.html.includes('See inline.'));
    assert.ok(!r.html.includes('Answer 1.'));
    assert.ok(!r.html.includes('Thanks'));
  });
});

/** What Satchel sends when you forward (crates/mime/src/original.rs): nothing marks it but its first line. */
const satchelForward = (note: string, original: string) =>
  `${note}<br><div><div>---------- Forwarded message ---------</div><div>From: Carol</div><div>Date: Fri</div><div>Subject: Budget</div></div><br><div><div class="satchel-original">${original}</div></div>`;
const TABLE = '<table><tr><td>Design</td></tr></table>';

describe('splitForward', () => {
  test('a note above a Satchel forward is apart from the original, which keeps its look', () => {
    const f = splitForward('<style>.satchel-original p{color:red}</style>' + satchelForward('<div>Can you <b>check</b>?</div>', TABLE), 'Fwd: Budget');
    assert.ok(f);
    assert.match(f.note, /Can you <b>check<\/b>\?/);
    assert.doesNotMatch(f.note, /Forwarded|Design/);
    assert.match(f.original, /^<style>.*Forwarded message.*From: Carol.*<table>.*Design/s);
    assert.doesNotMatch(f.original, /check/);
  });

  test('no note, nothing to split', () => {
    assert.equal(splitForward(satchelForward('', TABLE), 'Fwd: Budget'), null);
    assert.equal(splitForward(satchelForward('<div><br></div>', TABLE), 'Fwd: Budget'), null);
  });

  test('a picture alone is a note', () => {
    assert.match(splitForward(satchelForward('<div><img src="data:image/png;base64,UE5H"></div>', '<p>Hi</p>'))!.note, /<img/);
  });

  test('history inside the original stays with it', () => {
    const f = splitForward(satchelForward('<div>FYI</div>', '<p>Newest</p><div class="gmail_quote"><div class="gmail_attr">On Mon, Bob wrote:</div><blockquote type="cite">Oldest</blockquote></div>'))!;
    assert.doesNotMatch(f.note, /Newest|Oldest/);
    assert.match(f.original, /Newest.*Oldest/s);
  });

  test('forwards from Gmail, Apple Mail and Outlook', () => {
    for (const [html, subject] of [
      ['<div>FYI</div><div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------<br>From: Bob</div><div>Original</div></div>', 'Fwd: Hi'],
      ['<div>FYI</div><blockquote type="cite"><div>Begin forwarded message:</div><div>Original</div></blockquote>', 'Fwd: Hi'],
      ['<div>FYI</div><div id="divRplyFwdMsg">From: Bob</div><div>Original</div>', 'FW: Hi'],
    ]) {
      const f = splitForward(html, subject);
      assert.ok(f, html);
      assert.match(f.note, /FYI/);
      assert.match(f.original, /Original/);
    }
  });

  test('replies are not forwards, even to one', () => {
    assert.equal(splitForward('<div>Yes</div><div class="gmail_quote"><div class="gmail_attr">On Mon, Bob wrote:</div><blockquote class="gmail_quote">' + satchelForward('<div>FYI</div>', TABLE) + '</blockquote></div>', 'Re: Fwd: Budget'), null);
    assert.equal(splitForward('<div>Yes</div><div>On Mon, Bob wrote:</div>' + satchelForward('<div>FYI</div>', TABLE), 'Re: Fwd: Budget'), null);
    assert.equal(splitForward('<div>The line says ---------- Forwarded message ---------</div>'), null);
    assert.equal(splitForward('<div>Hi</div>', 'Fwd: Hi'), null);
  });
});

describe('splitForward, from review', () => {
  test('a long run of dashes is not slow', () => {
    const html = `<div>hi ${'-'.repeat(80_000)}</div>` + satchelForward('', '<p>o</p>');
    const start = performance.now();
    splitForward(html, 'Fwd: Hi');
    assert.ok(performance.now() - start < 1000);
  });
  test('replies in other languages, or with a bare attribution, stay whole', () => {
    const inner = satchelForward('<div>FYI</div>', TABLE);
    assert.equal(splitForward(`<div>Ja</div><div><b>Von:</b> Bob<br><b>Betreff:</b> Fwd: B</div>${inner}`, 'AW: Fwd: B'), null);
    assert.equal(splitForward(`<div>Ja</div>Am Mo schrieb Bob:<blockquote>${inner}</blockquote>`, 'Re: Fwd: B'), null);
    assert.equal(splitForward(`Yes<br>On Mon, Bob wrote:<br>${inner}`), null);
  });
  test('iOS Mail puts its line with the note', () => {
    const ios = (note: string) => `<div dir="ltr">${note}<br>Begin forwarded message:<br><br></div><blockquote type="cite">From: Bob</blockquote><blockquote type="cite">Original</blockquote>`;
    assert.equal(splitForward(ios(''), 'Fwd: Hi'), null);
    const f = splitForward(ios('FYI'), 'Fwd: Hi')!;
    assert.match(f.note, /FYI/);
    assert.doesNotMatch(f.note, /Begin/);
    assert.match(f.original, /Begin forwarded message:.*Original/s);
  });
  test('iOS Mail, with a blank line before the quote', () => {
    const f = splitForward('<p>FYI</p><p>Begin forwarded message:</p><br><blockquote type="cite">Original</blockquote>', 'Fwd: Hi')!;
    assert.doesNotMatch(f.note, /Begin/);
    assert.match(f.original, /Begin forwarded message:.*Original/s);
  });
  test('a note that quotes someone in passing is still a note', () => {
    const note = 'On Monday Bob wrote: call Carol. See this.';
    assert.match(splitForward(satchelForward(`<div>${note}</div>`, TABLE), 'Fwd: B')!.note, /call Carol/);
    assert.equal(splitTextForward(`${note}\n\n---------- Forwarded message ---------\nFrom: C`)?.note, note);
  });
  test('what was forwarded never ends up in the note', () => {
    const outlook = '<p>Newest</p><div id="divRplyFwdMsg">From: Al<br>Sent: x<br>Subject: B</div><div>Older</div>';
    assert.equal(splitForward(satchelForward('<div>Yes<br>On Mon, Bob wrote:<br>FYI</div>', outlook), 'Fwd: B'), null);
  });
  test('plain replies to a forward stay whole', () => {
    const fwd = 'FYI\n\n---------- Forwarded message ---------\nFrom: C\n\norig';
    assert.equal(splitTextForward(`Yes\n\n________________________________\nFrom: Bob\nSent: Mon\nSubject: Fwd: x\n\n${fwd}`), null);
    assert.equal(splitTextForward(`Yes\n\nOn Mon, Dec 1, 2026 at 1 PM Bob Long\n<bob@x.test> wrote:\n\n${fwd}`), null);
    assert.equal(splitTextForward(`Ja\n\nAm Mo schrieb Bob:\n\n${fwd}`, 'AW: Fwd: x'), null);
    assert.equal(splitTextForward('Hi\n-- Forwarded message handling is broken\nBye'), null);
  });
  test('answers told apart by colour keep it when a signature follows', () => {
    const p = messageParts('<div>My answers are in red below.</div><div class="gmail_quote"><div class="gmail_attr">On Mon, Bob wrote:</div><blockquote class="gmail_quote">Lunch? <span style="color:red">Yes</span></blockquote></div><div>-- <br>Dave</div>');
    assert.equal(looksAsSent(p.find((x) => x.quoted)!), true);
  });
});

describe('splitTextForward', () => {
  const FWD = '---------- Forwarded message ---------\nFrom: Bob\n\nLunch?';
  test('a note above a plain forward', () => {
    assert.deepEqual(splitTextForward(`FYI\n\n${FWD}\n`), { note: 'FYI', original: FWD });
    assert.equal(splitTextForward('See this\n\nBegin forwarded message:\n\nFrom: Bob')?.note, 'See this');
  });
  test('not without a note, or in a reply to one', () => {
    assert.equal(splitTextForward(`\n${FWD}`), null);
    assert.equal(splitTextForward(`Yes\n\nOn Mon, Bob wrote:\n> FYI\n> ${FWD}`), null);
    assert.equal(splitTextForward(`Yes\n\nOn Mon, Bob wrote:\n${FWD}`), null);
    assert.equal(splitTextForward('Lunch?'), null);
  });
});

describe('splitReply', () => {
  const gmail = (note: string, original: string, after = '') => `<div>${note}</div><br><div class="gmail_quote"><div class="gmail_attr">On Mon, Bob wrote:</div><blockquote type="cite" class="gmail_quote">${original}</blockquote></div>${after}`;
  test('what was typed is apart from the original, which keeps its look', () => {
    const r = splitReply('<style>.a{color:red}</style>' + gmail('Yes, <b>Tuesday</b>.', '<h2 class="a">Cabin</h2>'), 'Re: Cabin')!;
    assert.match(r.note, /<b>Tuesday<\/b>/);
    assert.doesNotMatch(r.note, /Cabin|wrote/);
    assert.match(r.original, /^<style>.*On Mon, Bob wrote:.*<h2 class="a">Cabin/s);
    assert.doesNotMatch(r.original, /Tuesday/);
    assert.equal(r.open, false);
  });
  test('it starts open when the text points to answers in it', () => {
    assert.equal(splitReply(gmail('My answers are in red.', 'Lunch?'))!.open, true);
  });
  test('answers between or below the quotes stay beside them', () => {
    assert.equal(splitReply(gmail('Hi', 'Lunch?', '<div>Yes</div>')), null);
  });
  test('not without anything typed, any history, or for a forward', () => {
    assert.equal(splitReply(gmail('', 'Lunch?')), null);
    assert.equal(splitReply('<div>Hi</div>'), null);
    assert.equal(splitReply(satchelForward('<div>FYI</div>', TABLE), 'Fwd: B'), null);
  });
  test('an Outlook reply to a Gmail thread is cut at Outlook’s header, not the older quote', () => {
    const html = (note: string) => `${note}<div><div style="border-top:solid"><p><b>From:</b> Bob<br><b>Sent:</b> Mon<br><b>To:</b> Me<br><b>Subject:</b> x</p></div></div><p>Bob text</p><div class="gmail_quote"><div class="gmail_attr">On Sun, Me wrote:</div><blockquote class="gmail_quote">Oldest</blockquote></div>`;
    const r = splitReply(html('<p>My answer</p>'), 'RE: x')!;
    assert.match(r.note, /My answer/);
    assert.doesNotMatch(r.note, /Bob/);
    assert.match(r.original, /From:.*Bob text.*Oldest/s);
    const f = splitForward(html('<p>FYI</p>'), 'FW: x')!;
    assert.doesNotMatch(f.note, /Bob/);
    assert.match(f.original, /Bob text.*Oldest/s);
  });
  test('a header is a mail client’s in any of the styles they write', () => {
    const lines = (from: string) => `${from} Bob<br>Sent: Mon<br>To: Me<br>Subject: x`;
    for (const header of [
      `<div id="mail-editor-reference-message-container"><div style="border-width:1pt medium medium;border-style:solid none none">${lines('From:')}</div></div>`,
      `<div style="BORDER-TOP: #b5c4df 1pt solid">${lines('From:')}</div>`,
      `<div style="background:#f5f5f5">${lines('From:')}</div>`,
      `<hr><div>${lines('From:')}</div>`,
      `<div>${lines('<b>From:</b>')}</div>`,
      `<p><span style="font-weight:bold">From:</span>${lines('')}</p>`,
      `<p><span style="font:bold 11pt Calibri">From:</span>${lines('')}</p>`,
      `<div>-----Original Message-----</div><div>${lines('From:')}</div>`,
      `<div>-----Original Message-----<br></div><br><div>${lines('From:')}</div>`,
      `<hr><br><div>${lines('From:')}</div>`,
      `<div>${'_'.repeat(32)}</div><div>${lines('From:')}</div>`,
      `<div><div><hr></div>${lines('From:')}</div>`,
      `<div style="border-width: 0px; border-top: 1px solid #ccc">${lines('From:')}</div>`,
      `<div style="border-top: 1px solid rgb(0 0 0)">${lines('From:')}</div>`,
      `<div><hr></div><div>${lines('From:')}</div>`,
      `<div style="border-top:1px solid #ccc"><p>${lines('From:')}</p><p>${'Long. '.repeat(120)}</p></div>`,
    ]) {
      const html = `<div>Typed</div>${header}<div>Bob text</div>${gmail('', 'Oldest')}`;
      const r = splitReply(html, 'RE: x')!;
      assert.match(r.note, /Typed/);
      assert.doesNotMatch(r.note, /Bob/, header);
      assert.match(r.original, /Bob text.*Oldest/s);
      assert.doesNotMatch(splitForward(html, 'FW: x')!.note, /Bob/);
    }
  });
  test('a header in one element with its message and an older quote', () => {
    for (const [style, from] of [['', '<b>From:</b>'], ['border-top: 1px solid #ccc', 'From:']]) {
      const r = splitReply(`<div>Typed</div><div style="${style}">${from} Bob<br>Sent: x<br>Subject: y<br><br>Bob text<br>${gmail('', 'Oldest')}</div>`, 'RE: x')!;
      assert.doesNotMatch(r.note, /Bob/);
      assert.match(r.original, /Bob text.*Oldest/s);
    }
  });
  test('hostile styles and rules above a header are not slow', () => {
    const start = performance.now();
    const header = (style: string) => `<div style="${style}">From: Bob<br>Sent: x<br>Subject: y</div>`;
    for (const html of [header('font:'.repeat(20_000)), header('border'.repeat(20_000)), `<div>${'-'.repeat(100_000)}</div>${header('')}`]) splitReply(`<div>Hi</div>${html}${gmail('', 'Lunch?')}`, 'Re: x');
    splitReply(`<div>Hi</div>${'<div>'.repeat(400)}${header('')}${gmail('', 'Lunch?')}${'<b></b>'.repeat(5000)}${'</div>'.repeat(400)}`, 'Re: x');
    assert.ok(performance.now() - start < 1000);
  });
  test('what follows a header pasted into a reply was typed too', () => {
    const pasted = '<div>This one bounced:</div><div>From: Ann<br>Date: Monday<br>Subject: Plan</div>';
    const r = splitReply(`${pasted}${gmail('Can you resend it by noon?', 'Lunch?')}`, 'Re: x')!;
    assert.match(r.note, /bounced.*From: Ann.*resend it by noon/s);
    assert.match(r.original, /^<div class="gmail_quote">.*Lunch\?/s);
    const styles = ['', 'font-weight:400;background-color:#fff;border:none', 'border: none', 'border: 0px solid', 'border: medium', 'border-radius: 4px', 'border-collapse: collapse', 'border-color: #000',
      'background: none', 'background: transparent', 'background-color: white', 'background-color: #ffffff', 'background-color: rgb(255, 255, 255)', 'background-color: rgba(0, 0, 0, 0)', 'background-color: rgba(255, 255, 255, 1)', 'background-color: inherit',
      'background: rgb(255, 255, 255) none repeat scroll 0% 0%', 'background-color: white !important', 'border-style: solid; border-width: 0px'];
    for (const style of styles) {
      const plain = `<div style="${style}">From: Ann<br>Date: Monday<br>Subject: Plan</div>`;
      for (const html of [`<div>Hi</div>${plain}${gmail('Typed', 'Lunch?')}`, `<div>Hi</div><div>${plain}${gmail('Typed', 'Lunch?')}</div>`]) {
        assert.match(splitReply(html, 'Re: x')!.note, /Hi.*Ann.*Typed/s, style);
      }
    }
    const parts = messageParts(`${pasted}<div>Typed A</div><blockquote type="cite">Lunch?</blockquote><div>Typed B</div>`, 'Re: x');
    const typed = parts.filter((p) => !p.quoted).map((p) => p.html).join('');
    assert.match(typed, /bounced.*Typed A.*Typed B/s);
  });
  test('an unmarked forward inside a reply is not taken for what was typed', () => {
    assert.equal(splitReply(`<div>Ja</div><div>Am Mo schrieb Bob:</div>${satchelForward('<div>FYI</div>', '<p>Newest</p><div id="divRplyFwdMsg">From: Al<br>Subject: B</div><div>Older</div>')}`, 'AW: Fwd: B'), null);
  });
});

describe('splitTextReply', () => {
  test('the original loses one level of quoting', () => {
    assert.deepEqual(splitTextReply('Yes\n\nOn Mon, Bob wrote:\n> Lunch?\n>\n> > Older\n'), { note: 'Yes', original: 'On Mon, Bob wrote:\n\nLunch?\n\n> Older', open: false });
  });
  test('an attribution over two lines goes with the original', () => {
    const r = splitTextReply('Yes\n\nOn Mon, Dec 1, 2026 at 1 PM Bob Long\n<bob@x.test> wrote:\n\n> Lunch?')!;
    assert.equal(r.note, 'Yes');
    assert.match(r.original, /^On Mon.*wrote:\n\nLunch\?$/s);
    assert.equal(splitTextReply('Yes\n\nOn Mon, Dec 1, 2026 at 1 PM Bob\nLong wrote:\n> Lunch?')!.note, 'Yes');
  });
  test('answers between or below the quotes stay beside them', () => {
    assert.equal(splitTextReply('Hi\n\nOn Mon, Bob wrote:\n> Lunch?\nYes\n> Where?'), null);
    assert.equal(splitTextReply('Hi\n> Lunch?\nYes'), null);
  });
  test('a typed line above the attribution stays', () => {
    for (const typed of [
      'Hi Bob,\n\nOn Tuesday I can come at noon.\n', 'Hi\n\nOn second thought, no.', 'Sure.\nOn 5 March I can come', 'Sure.\nOn 5 March works', 'On 3 March, no.',
      'On 5 March', 'On 5 March at 9:00', 'On Tuesday 10:30 works', 'Sure.\nOn 5 March 2026 we fly at 9:00', 'On 3 Mar 2026 at 9:00 I can come', 'On 3/3/2026 at 10:00 PM I land',
      'Hi Bob,\nOn 3/3/2026 at 10:00 there is a call.\nWe can talk then.', 'On 3/3/2026 at 10:00 sounds good.', 'On 3/3/2026 at 10:00 please.', 'On 3/3/2026 at 10:00? Yes!', 'On 3/3/2026 at 10:00. Thanks',
      'Hi\nOn vacation until 2027\nCheers\nDavid', 'On 3/3/2026 at 10:00\nCheers\nDavid', 'On my way!',
    ]) {
      for (const from of ['Bob Long wrote:', 'Bob Long <bob@x.test> wrote:']) {
        assert.deepEqual(splitTextReply(`${typed}\n${from}\n> Lunch?`), { note: typed.trim(), original: `${from}\n\nLunch?`, open: false });
      }
    }
    // Only an address: the line above may be the rest of the attribution, but not without a full date.
    for (const typed of ['Sure.\nOn second thought, no.', 'On Tuesday I can come', 'On my way!', 'On 5 March I can come', 'Sure.\nOn 3/3/2026 I can come.', 'On 5 March 2026 we fly at 9:00.', 'On 3/3/2026? Yes!', 'Sure.\nOn 5 March 2026.']) {
      for (const from of ['bob@x.test wrote:', '<bob@x.test> wrote:']) assert.equal(splitTextReply(`${typed}\n${from}\n> Lunch?`)!.note, typed);
    }
    assert.equal(splitTextReply('On 12 May I am free\nOn Mon, 3 Mar 2026, Bob Smith\n<bob@x.test> wrote:\n> When?')!.note, 'On 12 May I am free');
  });
  test('a line that may have been typed stays, even one that looks like an attribution', () => {
    for (const line of ['Look at what Carol wrote:', 'See what carol@x.test wrote:', 'bob smith wrote:', 'In 2026 you wrote:', 'On 3 Mar 2026 at 9:00 AM\nI disagree with what Bob wrote:', 'I agree with what Carol <carol@x.test> wrote:']) {
      assert.deepEqual(splitTextReply(`I disagree.\n${line}\n> We ship Friday`), { note: `I disagree.\n${line}`, original: 'We ship Friday', open: false });
    }
  });
  test('a very long line above the quote is not slow', () => {
    const start = performance.now();
    assert.ok(splitTextReply(`Hi\n${'@'.repeat(200_000)} x wrote:\n> q`));
    assert.ok(performance.now() - start < 1000);
  });
  test('an attribution goes with the original, wherever a mail app wraps it', () => {
    const at = 'On Mon, Mar 3, 2026 at 9:00 AM';
    for (const from of [
      ...['Alexandra Smith (she/her)', 'Friends of the Library', 'Bob Smith via the-list', 'will smith', 'Henry I', 'Acme Inc.', 'Bob Smith, Esq.', 'Bob Smith Ph.D.'].map((name) => `${at} ${name}\n<alex@x.test> wrote:`),
      `${at} Bob Smith <\nbob@x.test> wrote:`,
      `${at} Alexandra Smith (she/her) <alex@x.test>\nwrote:`,
      `${at} Bartholomew\nMontgomery-Smith\n<bob@x.test> wrote:`,
      `${at}\nBob Smith <bob@x.test> wrote:`,
      'On Mon, 3 Mar 2026 at 09:00, Robert J.\nSmith <bob@x.test> wrote:',
      'On 3 Mar 2026, at 9:00 a.m.\nBob Smith <bob@x.test> wrote:',
      'On 3/3/26 9:00 AM, Émile Béla\nZoë wrote:',
      'On 3/3/26, bob smith <bob.smith@a-long-company.test>\nwrote:',
      'On 2026-03-03, bob smith\n<bob@x.test> wrote:',
      'On Mon, 3rd Mar 2026, bob smith\n<bob@x.test> wrote:',
      'On 03.03.26 um 9:00, bob smith\nwrote:',
      'Bob Smith (she/her) wrote:',
      'Mary Jane Smith wrote:',
      'bob@x.test wrote:',
      'Mary Jane Smith <mary@x.test> wrote:',
      'In article <abc@x.test>, Bob Smith <bob@x.test> wrote:',
      'Monday, March 3, 2026, 9:00:00 AM, you wrote:',
    ]) {
      assert.deepEqual(splitTextReply(`Yes.\n\n${from}\n> When?`), { note: 'Yes.', original: `${from}\n\nWhen?`, open: false });
    }
  });
  test('not without anything typed, or any quote', () => {
    assert.equal(splitTextReply('On Mon, Bob wrote:\n> Lunch?'), null);
    assert.equal(splitTextReply('Lunch?'), null);
  });
});

describe('looksAsSent', () => {
  const quoted = (note: string, original: string) => messageParts(`<div>${note}</div><div class="gmail_quote"><div class="gmail_attr">On Mon, Bob wrote:</div><blockquote type="cite">${original}</blockquote></div>`)[1];
  test('a simple original is drawn like the bubble around it', () => {
    assert.equal(looksAsSent(quoted('Yes', '<h2 style="color:red">Cabin</h2><p>Hi <img src="a"></p><ul><li>Lake</li></ul>')), false);
  });
  test('a designed one keeps its look', () => {
    assert.equal(looksAsSent(quoted('Yes', TABLE)), true);
    assert.equal(looksAsSent(quoted('Yes', '<img src="a"><img src="b">')), true);
  });
  test('so does one with answers told apart by colour', () => {
    assert.equal(looksAsSent(quoted('My answers are in red.', '<p>Lunch? <span style="color:red">Yes</span></p>')), true);
  });
});

describe('messageParts', () => {
  const parts = (html: string) => messageParts(html).map((p) => [p.quoted, p.html]);
  const GMAIL = '<div class="gmail_attr">On Mon, Bob wrote:</div>';

  test('a message with no history is one part', () => {
    assert.deepEqual(parts('<div>Hi</div>'), [[false, '<div>Hi</div>']]);
  });

  test('the history keeps its layout and the styles from above it', () => {
    const [own, quoted, ...rest] = parts('<style>.box{color:red}</style><div>Yes.</div><div class="gmail_quote">' + GMAIL + '<blockquote class="gmail_quote"><table class="box"><tr><td>Soup</td></tr></table></blockquote></div>');
    assert.equal(rest.length, 0);
    assert.equal(own[0], false);
    assert.ok(!String(own[1]).includes('Soup'));
    assert.equal(quoted[0], true);
    assert.match(String(quoted[1]), /^<style>.*<table class="box">/);
    assert.ok(!String(quoted[1]).includes('Yes.'));
  });

  test('history nested in the same wrapper as the answer', () => {
    const p = parts('<div class="WordSection1"><p>Fine.</p><div id="divRplyFwdMsg">From: Bob</div><p>Old</p></div>');
    assert.deepEqual(p.map((x) => x[0]), [false, true]);
    assert.equal(p[1][1], '<div class="WordSection1"><div id="divRplyFwdMsg">From: Bob</div><p>Old</p></div>');
  });

  test('answers between and below the quotes stay in view', () => {
    const p = parts('<div>See below.</div><div class="gmail_quote">' + GMAIL + '<blockquote class="gmail_quote">Q1?</blockquote><div><br></div><div>A1.</div><blockquote class="gmail_quote">Q2?</blockquote><div>A2.</div></div>');
    assert.deepEqual(p.map((x) => x[0]), [false, true, false, false, false]);
    assert.ok(String(p[1][1]).includes('Q1?'));
    assert.equal(p[2][1], '<div class="gmail_quote"><div>A1.</div></div>');
    assert.ok(String(p[3][1]).includes('Q2?'));
    assert.equal(p[4][1], '<div class="gmail_quote"><div>A2.</div></div>');
  });

  test('an answer written under the quote (Thunderbird)', () => {
    const p = parts('<div class="moz-cite-prefix">On 10/20/26, Bob wrote:</div><blockquote type="cite">Thursday?</blockquote><p>Sure.</p>');
    assert.deepEqual(p.map((x) => x[0]), [true, false]);
    assert.equal(p[1][1], '<p>Sure.</p>');
  });

  test('what a forward passes on, and history with answers in it, starts open', () => {
    const open = (note: string, head: string, subject = '') => messageParts(`<style>a{}</style><div>${note}</div><div id="divRplyFwdMsg">${head}</div><div>Original</div>`, subject)[1].open;
    assert.equal(open('FYI', '---------- Forwarded message ---------<br>From: Bob'), true);
    assert.equal(open('FYI', 'On Mon, Bob wrote:', 'Fwd: Hi'), false);
    assert.equal(open('FYI', 'From: Bob', 'FW: Invoice'), true);
    assert.equal(open('FYI', 'From: Bob', 'RE: FW: Invoice'), false);
    assert.equal(open('<div>See my answers below</div><div>Thanks</div>', 'From: Bob', 'RE: Invoice'), true);
    assert.equal(open('<style>img{display:inline}</style>Yes', 'From: Bob', 'RE: Invoice'), false);
    assert.equal(open('My answers are below in red.', 'From: Bob', 'RE: Invoice'), true);
  });

  test('an answer under Yahoo history', () => {
    const p = parts('<div class="yahoo_quoted" id="yahoo_quoted_1">On Mon, Bob wrote: Lunch?</div><div>Yes.</div>');
    assert.deepEqual(p.map((x) => x[0]), [true, false]);
  });

  test('an answer that shares a line block with "On …, X wrote:" stays', () => {
    for (const own of ['On my way!<br><br>On Mon, Dec 1, Bob wrote:', '<div>On my way!</div><div>On Mon, Dec 1, Bob wrote:</div>']) {
      const p = messageParts(`<div>${own}</div><blockquote type="cite">Where are you?</blockquote><div>Bob</div>`);
      assert.ok(p.some((x) => !x.quoted && x.html.includes('On my way!')));
    }
  });

  test('pieces keep the formatting around them', () => {
    const p = parts('<b>Now: <i>x</i> y<blockquote type="cite">q</blockquote>do it</b>');
    assert.deepEqual(p.map((x) => x[1]), ['<b>Now: <i>x</i> y</b>', '<b><blockquote type="cite">q</blockquote></b>', '<b>do it</b>']);
  });

  test('a list split by quotes doesn’t start counting again', () => {
    const p = parts('<ol><li>First<blockquote type="cite">q</blockquote></li><li>Second</li></ol>');
    assert.ok(p.every((x) => !String(x[1]).includes('<ol')));
  });

  test('hostile mail in thousands of pieces is one part', () => {
    const html = '<blockquote type="cite">z</blockquote>b' + '<div class="gmail_attr">-- Forwarded message</div>a'.repeat(2000);
    assert.deepEqual(parts(html), [[false, html]]);
  });

  test('a forward with nothing typed is shown whole', () => {
    const html = '<div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------</div><div>Original</div></div>';
    assert.deepEqual(parts(html), [[false, html]]);
  });
});

describe('looksDesigned', () => {
  test('tables and several images keep formatting', () => {
    assert.equal(looksDesigned('<table><tr><td>Receipt</td></tr></table>'), true);
    assert.equal(looksDesigned('<p>Hi</p><img src="a"><img src="b">'), true);
  });
  test('plain replies, even with a signature logo, become bubbles', () => {
    assert.equal(looksDesigned('<div>Thanks!</div>'), false);
    assert.equal(looksDesigned('<div>Thanks!</div><div><img src="logo"></div>'), false);
  });
});

describe('planFold', () => {
  const me = 'alice@satchel.test';
  const mine = (a: { email: string } | null | undefined) => a?.email === me;
  /** 'r' read from someone else, 'n' new from someone else, 'm' mine. */
  const thread = (pattern: string) =>
    [...pattern].map((c) => ({ flags: { seen: c !== 'n', flagged: false, answered: false, draft: false }, from: { email: c === 'm' ? me : 'bob@satchel.test', name: null } }));
  const plan = (pattern: string) => planFold(thread(pattern) as never, mine);

  test('short threads never fold', () => {
    assert.deepEqual(plan(''), { firstNew: -1, fold: null });
    assert.deepEqual(plan('r'), { firstNew: -1, fold: null });
    assert.deepEqual(plan('rmrn'), { firstNew: 3, fold: null });
    assert.deepEqual(plan('rrrrr'), { firstNew: -1, fold: null });
  });

  test('all read: first message, fold, latest three', () => {
    assert.deepEqual(plan('rmrmrmrmrm'), { firstNew: -1, fold: { start: 1, end: 7 } });
  });

  test('new messages: fold stops one message before the first new one', () => {
    assert.deepEqual(plan('rrrrrrrrnn'), { firstNew: 8, fold: { start: 1, end: 7 } });
    assert.deepEqual(plan('rrrrnrrrrr'), { firstNew: 4, fold: { start: 1, end: 3 } });
  });

  test('a fold of one message is not worth it', () => {
    assert.deepEqual(plan('rrrnrrrrrr'), { firstNew: 3, fold: null });
  });

  test('everything new: nothing folds', () => {
    assert.deepEqual(plan('nnnnnnnnnn'), { firstNew: 0, fold: null });
  });

  test('my own unread messages are not "new"', () => {
    const msgs = thread('rrrrrrrrrr');
    msgs[5].flags.seen = false;
    msgs[5].from.email = me;
    assert.deepEqual(planFold(msgs as never, mine), { firstNew: -1, fold: { start: 1, end: 7 } });
  });
});

describe('trimUrl', () => {
  test('drops trailing punctuation and an unopened closing bracket', () => {
    assert.deepEqual(trimUrl('https://x.test/notes).'), ['https://x.test/notes', ').']);
    assert.deepEqual(trimUrl('https://x.test/a,'), ['https://x.test/a', ',']);
    assert.deepEqual(trimUrl('https://x.test/a]'), ['https://x.test/a', ']']);
  });
  test('keeps brackets that belong to the URL', () => {
    assert.deepEqual(trimUrl('https://en.wikipedia.org/wiki/Satchel_(bag)'), ['https://en.wikipedia.org/wiki/Satchel_(bag)', '']);
    assert.deepEqual(trimUrl('https://en.wikipedia.org/wiki/Satchel_(bag)).'), ['https://en.wikipedia.org/wiki/Satchel_(bag)', ').']);
    assert.deepEqual(trimUrl('https://x.test/?q=a'), ['https://x.test/?q=a', '']);
  });
});

describe('routeLinks', () => {
  const origin = 'http://127.0.0.1:7781';
  const hrefs = (html: string) => [...new DOMParser().parseFromString(`<html><body>${html}</body></html>`, 'text/html').querySelectorAll('a')].map((a) => a.getAttribute('href'));

  test('web and email links go through our #follow page, which gives them back', () => {
    const html = routeLinks('<p><a href="https://evil.test/a?b=1&amp;c=2#x">bank.com</a> <a href="mailto:a@x.test?subject=hi">mail</a></p>', origin, false);
    const [web, mail] = hrefs(html);
    assert.equal(web, `${origin}/#follow=${encodeURIComponent('https://evil.test/a?b=1&c=2#x')}`);
    assert.deepEqual(followTarget(web!, origin), { url: 'https://evil.test/a?b=1&c=2#x', cautious: false });
    assert.deepEqual(followTarget(mail!, origin), { url: 'mailto:a@x.test?subject=hi', cautious: false });
    assert.ok(html.includes('target="_blank"') && html.includes('rel="noopener noreferrer"'));
  });

  test('cautious mail says so', () => {
    const [href] = hrefs(routeLinks('<a href="https://x.test/">x</a>', origin, true));
    assert.ok(href!.endsWith('&cautious=1'));
    assert.deepEqual(followTarget(href!, origin), { url: 'https://x.test/', cautious: true });
  });

  test('anchors and cid: parts stay; other schemes are routed and then refused', () => {
    const [top, cid, js] = hrefs(routeLinks('<a href="#top">top</a><a href="cid:logo">logo</a><a href="javascript:alert(1)">x</a>', origin, false));
    assert.equal(top, '#top');
    assert.equal(cid, 'cid:logo');
    assert.equal(linkScheme(followTarget(js!, origin)!.url), null);
  });

  test('HTML without links comes back unchanged', () => {
    assert.equal(routeLinks('<p>Hi <b>there</b></p>', origin, false), '<p>Hi <b>there</b></p>');
  });

  test('only our own origin’s #follow counts, and #session is left alone', () => {
    assert.equal(followTarget(followHref('http://evil.test', 'https://x.test/', false), origin), null);
    assert.equal(followTarget(`${origin}/#session=abc`, origin), null);
    assert.equal(followTarget(`${origin}/other#follow=x`, origin), null);
    assert.equal(followTarget('not a url', origin), null);
  });
});

describe('linkScheme', () => {
  test('follows web and email links only', () => {
    assert.equal(linkScheme('HTTPS://x.test'), 'web');
    assert.equal(linkScheme('http://x.test'), 'web');
    assert.equal(linkScheme('mailto:a@x.test'), 'mail');
    for (const u of ['javascript:alert(1)', 'data:text/html,x', 'file:///etc/passwd', 'ftp://x.test', '//x.test', '']) assert.equal(linkScheme(u), null);
  });
});

describe('threadMarkdown', () => {
  const msg = (over: Partial<MessageDetail>): MessageDetail => ({
    id: 'm1', account_id: 'a', thread_id: 't', subject: 'Lunch', from: { name: 'Bob', email: 'bob@satchel.test' }, to: [{ name: null, email: 'alice@satchel.test' }],
    date: '2026-10-30T12:00:00Z', snippet: 'snip', flags: { seen: true, flagged: false, answered: false, draft: false }, mailbox_ids: [], has_attachments: false,
    cc: [], bcc: [], reply_to: [], message_id_header: null, in_reply_to: null, references: [], text_body: 'Hi', html_body: null,
    remote_images_blocked: false, remote_images_allowed: false, attachments: [], body_pending: false, ...over,
  } as MessageDetail);

  test('fences each body and lists who it was from and to', () => {
    const md = threadMarkdown('Lunch', [msg({ text_body: 'Noon?' })]);
    assert.match(md, /^# Lunch\n/);
    assert.match(md, /## Bob <bob@satchel.test>/);
    assert.match(md, /- to: alice@satchel.test/);
    assert.match(md, /```text\nNoon\?\n```/);
  });

  test('trims quoted history in a thread, keeps it for one message', () => {
    const reply = msg({ id: 'm2', text_body: 'Sure.\n\nOn Mon, Bob wrote:\n> Noon?' });
    assert.ok(!threadMarkdown('Lunch', [msg({}), reply]).includes('> Noon?'));
    assert.ok(threadMarkdown('Lunch', [reply]).includes('> Noon?'));
  });

  test('a body with backticks gets a longer fence', () => {
    assert.match(threadMarkdown('x', [msg({ text_body: 'run ```ls```' })]), /````text\nrun ```ls```\n````/);
  });
});

describe('latestFromOthers', () => {
  const me = new Set(['me@x.test']);
  const m = (id: string, email: string | null) => ({ id, from: email ? { name: null, email } : null });

  test('skips your own replies at the end', () => {
    assert.equal(latestFromOthers([m('1', 'bob@x.test'), m('2', 'carol@x.test'), m('3', 'Me@X.test')], me), '2');
  });

  test('falls back to the latest when every message is yours', () => {
    assert.equal(latestFromOthers([m('1', 'me@x.test'), m('2', 'me@x.test')], me), '2');
  });

  test('an empty conversation marks nothing', () => {
    assert.equal(latestFromOthers([], me), undefined);
  });
});
