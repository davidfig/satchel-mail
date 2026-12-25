# 0098. Read style blocks before opening a draft as plain text

- **Status:** Accepted
- **Date:** 2026-12-25

## Context
0091 didn't read `<style>` blocks, so a draft whose bold came only from a class
opened as plain text, and saving it dropped the bold without asking. Counting
every style block isn't an answer: Outlook and others put one in each draft,
and most do nothing the writer would notice.

## Decision
- `has_formatting` reads style blocks (`crates/mime/src/styles.rs`). A rule
  counts if it sets something an inline style would count for, and every part
  of one of its selectors names an element, class, id or attribute the message
  has. That can match too much, which only means asking when there's no need.
- Not counted: the colour and underline of links, the indent of quotes and the
  page, states such as `:hover`, and rules for print or dark mode.
- An `@import`, an escaped name and very deep nesting count, as what they do
  isn't known.
- A draft with formatting the composer can edit and any style block still asks,
  as before (0095): the editor doesn't apply style blocks.

## Consequences
- An app that gives all its text a colour other than black in a style block is
  asked about, as it would be for an inline one.
- What inline styles don't count for (fonts, sizes, borders, the `margin`
  shorthand) doesn't count here either.
