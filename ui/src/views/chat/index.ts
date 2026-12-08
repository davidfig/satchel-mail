// The embedded AI chat (0090, T6/T7): a collapsible panel beside the view, and
// the settings dialog behind it.
//
// - panel.ts       the panel and the conversation state; send, stop, open/close
// - message.ts     one message: the user's, the model's, or an app notice
// - tool-card.ts   one tool call, collapsed and expanded
// - composer.ts    the input: Enter sends, Shift+Enter breaks a line, Stop runs
// - empty.ts       setup and empty states
// - settings.ts    the settings dialog's frame: connection, models, prompt,
//                  tools, danger zone
// - settings-form.ts  its generation, network and limits sections
// - api.ts         the one adapter to the backend's commands
// - limits.ts      defaults, hard caps and their validation
// - copy.ts        the chat's strings and the error-code → copy table

export { ChatPanel, readChatWidth, writeChatWidth } from './panel';
export { openChatSettings } from './settings';
