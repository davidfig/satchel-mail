//! The macOS menu bar. Its own items send their id to the UI as a
//! `satchel://menu` event, which runs the same action as the button or
//! shortcut (`ui/src/app/menu.ts`); the system items (Edit, Window, Hide,
//! Quit) are handled natively.
//!
//! Key equivalents reach the web page first, so where the UI already binds a
//! ⌘ shortcut (⌘K, ⌘\) the page handles the key and the menu only fires on a
//! click. The rest (⌘R, ⇧⌘U, …) are menu-only, like Apple Mail's.

use chrono::{Datelike, Local};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSDictionary, NSString};
use tauri::menu::{HELP_SUBMENU_ID, Menu, MenuItemBuilder, SubmenuBuilder, WINDOW_SUBMENU_ID};
use tauri::{AppHandle, Emitter, Runtime};

const ABOUT: &str = "about";

/// Builds the menu bar. Ids starting `key:` run the UI's binding for that key
/// (see `bind` in `ui/src/lib/ui.ts`), `help:` open a page (`HELP_LINKS` in
/// `ui/src/app/help.ts`); the others are named actions.
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let item = |id: &str, label: &str, accel: Option<&str>| {
        let b = MenuItemBuilder::with_id(id, label);
        match accel {
            Some(a) => b.accelerator(a),
            None => b,
        }
        .build(app)
    };
    let info = app.package_info();

    let app_menu = SubmenuBuilder::new(app, &info.name)
        // Not the system's item: that fixes its text when the menu is built.
        .item(&item(ABOUT, &format!("About {}", info.name), None)?)
        .separator()
        .item(&item("key:g ,", "Settings…", Some("Cmd+,"))?)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;

    let file = SubmenuBuilder::new(app, "File")
        .item(&item("compose", "New Message", Some("Cmd+N"))?)
        .item(&item("new-event", "New Event", None)?)
        .item(&item("new-contact", "New Contact", None)?)
        .separator()
        .item(&item("sync", "Sync All Accounts", Some("Shift+Cmd+N"))?)
        .build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&item("key:/", "Search Mail", Some("Alt+Cmd+F"))?)
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(&item("go:mail", "Mail", Some("Cmd+1"))?)
        .item(&item("go:calendar", "Calendar", Some("Cmd+2"))?)
        .item(&item("go:contacts", "Contacts", Some("Cmd+3"))?)
        .item(&item("go:review", "AI Proposals", Some("Cmd+4"))?)
        .separator()
        .item(&item("key:mod+k", "Command Palette…", Some("Cmd+K"))?)
        .item(&item("key:mod+\\", "Show or Hide Sidebar", Some("Cmd+\\"))?)
        .item(&item("theme", "Toggle Dark Mode", None)?)
        .build()?;

    let mailbox = SubmenuBuilder::new(app, "Mailbox")
        .item(&item("key:g i", "Go to Inbox", None)?)
        .item(&item("key:g s", "Go to Flagged", None)?)
        .item(&item("key:g t", "Go to Sent", None)?)
        .item(&item("key:g d", "Go to Drafts", None)?)
        .build()?;

    let message = SubmenuBuilder::new(app, "Message")
        .item(&item("key:r", "Reply", Some("Cmd+R"))?)
        .item(&item("key:a", "Reply All", Some("Shift+Cmd+R"))?)
        .item(&item("key:f", "Forward", Some("Shift+Cmd+F"))?)
        .separator()
        .item(&item("key:e", "Archive", Some("Ctrl+Cmd+A"))?)
        .item(&item("key:v", "Move to…", None)?)
        .item(&item("key:#", "Delete", Some("Cmd+Backspace"))?)
        .item(&item("key:!", "Mark as Spam / Not Spam", Some("Shift+Cmd+J"))?)
        .separator()
        .item(&item("key:u", "Mark as Unread", Some("Shift+Cmd+U"))?)
        .item(&item("key:shift+i", "Mark as Read", None)?)
        .item(&item("key:s", "Flag / Unflag", Some("Shift+Cmd+L"))?)
        .build()?;

    let window = SubmenuBuilder::with_id(app, WINDOW_SUBMENU_ID, "Window")
        .minimize()
        .maximize()
        .build()?;

    let help = SubmenuBuilder::with_id(app, HELP_SUBMENU_ID, "Help")
        .item(&item("key:?", "Keyboard Shortcuts", Some("Cmd+/"))?)
        .item(&item("help:feedback", "Send Feedback", None)?)
        .separator()
        .item(&item("whats-new", "What’s New", None)?)
        .item(&item("check-updates", "Check for Updates…", None)?)
        .separator()
        .item(&item("help:website", "satchel.email Website", None)?)
        .item(&item("help:privacy", "Privacy Policy", None)?)
        .item(&item("help:terms", "Terms of Service", None)?)
        .build()?;

    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &mailbox, &message, &window, &help])
}

/// Hands a click on one of our items to the UI, except About, which is ours.
pub fn forward<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if id == ABOUT {
        return show_about(app);
    }
    let _ = app.emit_to("main", "satchel://menu", id);
}

/// The copyright line for a year.
fn copyright(year: i32) -> String {
    format!("© {year} satchel.email")
}

/// Opens the system's About window, with the year as it is now: the app can
/// stay open from one year into the next.
fn show_about<R: Runtime>(app: &AppHandle<R>) {
    let info = app.package_info();
    let options = [
        ("ApplicationName", info.name.clone()),
        ("ApplicationVersion", info.version.to_string()),
        ("Copyright", copyright(Local::now().year())),
    ];
    let keys = options.each_ref().map(|(key, _)| NSString::from_str(key));
    let values = options.each_ref().map(|(_, value)| NSString::from_str(value));
    let options = NSDictionary::from_slices(&keys.each_ref().map(|k| &**k), &values.each_ref().map(|v| &**v));
    // SAFETY: menu events arrive on the main thread, where AppKit has to be
    // called, and every option is one the panel takes a string for.
    unsafe {
        let ns_app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![ns_app, orderFrontStandardAboutPanelWithOptions: &*options];
    }
}

#[cfg(test)]
mod tests {
    use super::copyright;

    #[test]
    fn the_copyright_line_has_the_year_given() {
        assert_eq!(copyright(2031), "© 2031 satchel.email");
    }
}
