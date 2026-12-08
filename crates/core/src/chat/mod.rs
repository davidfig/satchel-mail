//! The embedded chat's configuration (0090 §6).
//!
//! The configuration lives in the `settings` table under its own key, apart
//! from [`satchel_api::Settings`] and outside 0080's synced keys, so it stays
//! on this computer. The model API key lives only in the secret store.

use anyhow::Result;
use satchel_api::*;
use serde_json::json;

use crate::engine::Engine;
use crate::error::invalid;
use crate::secrets::llm_key;

/// The `settings` key the chat's configuration is stored under.
const CHAT_CONFIG: &str = "chat_config";

/// The last four characters of `key`, when it is long enough for that not to
/// give most of it away. Shorter keys get no hint at all.
pub fn key_hint(key: &str) -> Option<String> {
    let n = key.chars().count();
    (n >= 8).then(|| key.chars().skip(n - 4).collect())
}

/// The API key as stored, if any. Only [`key_hint`] of it ever leaves here.
fn stored_key(engine: &Engine) -> Result<Option<String>> {
    Ok(match engine.secrets.get(&llm_key())? {
        Some(Credential::Password { password }) => Some(password),
        _ => None,
    })
}

/// The redacted view every chat-configuration command returns. It carries
/// whether a key is stored and its hint, never the key itself.
fn view(engine: &Engine) -> Result<ChatConfigView> {
    let key = stored_key(engine)?;
    Ok(ChatConfigView {
        config: engine.chat_config()?,
        has_api_key: key.is_some(),
        api_key_hint: key.as_deref().and_then(key_hint),
        safety_note: SAFETY_NOTE.into(),
        hard_limits: ChatLimits::hard(),
    })
}

impl Engine {
    /// The chat's saved configuration, or the defaults (0090 §2, §9).
    pub fn chat_config(&self) -> Result<ChatConfig> {
        Ok(self.store.get_setting(CHAT_CONFIG)?.unwrap_or_default())
    }

    /// The configuration plus the masked key state.
    pub fn chat_config_view(&self) -> Result<ChatConfigView> {
        view(self)
    }

    /// Replace the configuration. A field over its hard cap is refused, so a
    /// bad client can't widen the limits past 0090 §9.
    pub fn save_chat_config(&self, config: ChatConfig) -> Result<ChatConfigView> {
        validate(&config)?;
        self.store.set_setting(CHAT_CONFIG, &config)?;
        self.store.audit("user", "chat_config_changed", &json!({
            "base_url": config.base_url,
            "model": config.model,
            "send": config.tools.send,
            "settings_write": config.tools.settings_write,
        }))?;
        view(self)
    }

    /// Store the model API key under its own secret key. Only the last four
    /// characters are ever returned, and the audit records that it was set,
    /// never the value.
    pub fn set_chat_api_key(&self, api_key: &str) -> Result<ChatConfigView> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(invalid("the API key is empty"));
        }
        self.secrets.set(&llm_key(), &Credential::Password { password: api_key.into() })?;
        self.store.audit("user", "chat_api_key_changed", &json!({ "action": "set" }))?;
        view(self)
    }

    /// Remove the stored model API key.
    pub fn clear_chat_api_key(&self) -> Result<ChatConfigView> {
        self.secrets.delete(&llm_key())?;
        self.store.audit("user", "chat_api_key_changed", &json!({ "action": "cleared" }))?;
        view(self)
    }
}

/// Refuses a configuration the UI should not be able to save: a base URL that
/// isn't HTTP(S), or any limit above its hard cap.
fn validate(config: &ChatConfig) -> Result<()> {
    let url = config.base_url.trim();
    if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(invalid("the chat base URL must start with http:// or https://"));
    }
    if let Some(field) = config.limits.exceeds_hard() {
        return Err(invalid(format!("{field} is above its hard cap")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_key_gets_no_hint() {
        assert_eq!(key_hint("1234567"), None);
        assert_eq!(key_hint(""), None);
        assert_eq!(key_hint("12345678"), Some("5678".into()));
        assert_eq!(key_hint("sk-abcdefghijkl"), Some("ijkl".into()));
        assert_eq!(key_hint("ключ-длинный-ключ"), Some("ключ".into()));
    }
}
