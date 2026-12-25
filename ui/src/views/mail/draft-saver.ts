// Saves a draft while it's being written. An edit counts as saved only once a
// save that includes it has succeeded, so one made during a save, or a save
// that fails, always leaves something to save. No app imports, so tests can load it.

const AUTOSAVE_MS = 4000;

export function draftSaver(opts: {
  /** Saves the draft as it is now. */
  write: () => Promise<unknown>;
  /** It was sent or discarded: there's nothing left to save. */
  gone: () => boolean;
  /** Says how it went. */
  status: (text: string) => void;
  /** What it starts with isn't saved anywhere yet. */
  unsaved: boolean;
}) {
  let edits = opts.unsaved ? 1 : 0;
  let savedEdits = 0;
  /** The last save failed: autosave waits for a change before trying again. */
  let failed = false;
  let saving: Promise<boolean> | null = null;
  const dirty = () => !opts.gone() && edits !== savedEdits;

  const saveOnce = () => {
    const included = edits;
    saving = (async () => {
      try {
        await opts.write();
        savedEdits = included;
        failed = false;
        opts.status(dirty() ? '' : 'Draft saved');
        return true;
      } catch (e) {
        failed = edits === included;
        opts.status('Could not save draft');
        console.warn(e);
        return false;
      } finally {
        saving = null;
      }
    })();
    return saving;
  };
  /** Waits for a save under way. */
  const settled = async () => {
    while (saving) await saving;
  };
  const autosave = window.setInterval(() => {
    if (dirty() && !failed && !saving) void saveOnce();
  }, AUTOSAVE_MS);

  return {
    dirty,
    settled,
    /** The draft changed. */
    touch() {
      edits++;
      failed = false;
      opts.status('');
    },
    /** Saves until nothing is left to save; false if that fails. */
    async save(): Promise<boolean> {
      for (;;) {
        // One save at a time: a second one before the first returns the
        // draft's id would create another draft. Not `settled()`: it returns
        // a step after its own check, so two callers could both get past it.
        while (saving) await saving;
        if (!dirty()) return true;
        if (!(await saveOnce())) return false;
      }
    },
    stop: () => clearInterval(autosave),
  };
}
