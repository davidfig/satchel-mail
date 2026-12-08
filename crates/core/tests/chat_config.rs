//! The embedded chat's configuration and API key storage (T1, 0090 §6).

mod support;

use satchel_core::blobs::MemBlobStore;
use satchel_core::secrets::{FileSecretStore, MemSecretStore, SecretStore};
use satchel_core::store::Store;
use satchel_core::{EngineOptions, Mode};
use support::mail::*;

const KEY: &str = "sk-test-0123456789abcdef";

fn view(v: Value) -> ChatConfigView {
    serde_json::from_value(v).unwrap()
}

async fn user(e: &Arc<Engine>, cmd: Command) -> Value {
    e.handle(&Caller::User, cmd).await.unwrap()
}

/// An engine over `store_path` with `secrets`, so a test can hold the secret
/// store and reopen the same database.
fn engine_at(store_path: &std::path::Path, dir: &std::path::Path, secrets: Arc<dyn SecretStore>) -> Arc<Engine> {
    let store = Arc::new(Store::open(store_path).unwrap());
    let fake = Arc::new(Fake::default());
    Engine::with_parts(
        store,
        Arc::new(MemBlobStore::default()),
        EngineOptions {
            data_dir: dir.to_path_buf(),
            mode: Mode::Full,
            secrets,
            factory: Arc::new(FakeFactory(fake)),
            start_workers: false,
        },
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn defaults_are_the_ones_0090_shows() {
    let (e, _f, _a, _d) = setup().await;
    let v = view(user(&e, Command::GetChatConfig).await);
    assert!(!v.has_api_key);
    assert_eq!(v.api_key_hint, None);
    assert!(!v.safety_note.is_empty());
    assert_eq!(v.config, ChatConfig::default());
    assert_eq!(v.hard_limits, ChatLimits::hard());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_lives_in_the_secret_store_and_only_its_tail_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemSecretStore::default());
    let e = engine_at(&dir.path().join("satchel.db"), dir.path(), secrets.clone());

    let v = view(user(&e, Command::SetChatApiKey { api_key: KEY.into() }).await);
    assert!(v.has_api_key);
    assert_eq!(v.api_key_hint.as_deref(), Some("cdef"));

    // The plain key is in the secret store, not in the configuration.
    let stored = secrets.get(&satchel_core::secrets::llm_key()).unwrap();
    assert!(matches!(stored, Some(Credential::Password { password }) if password == KEY));
    let saved: Option<ChatConfig> = e.store().get_setting("chat_config").unwrap();
    assert!(saved.is_none(), "the key must not be in settings");

    // A change replaces it; a clear removes it.
    let v = view(user(&e, Command::SetChatApiKey { api_key: "sk-another-9999zzzz".into() }).await);
    assert_eq!(v.api_key_hint.as_deref(), Some("zzzz"));
    let v = view(user(&e, Command::ClearChatApiKey).await);
    assert!(!v.has_api_key);
    assert_eq!(v.api_key_hint, None);
    assert!(secrets.get(&satchel_core::secrets::llm_key()).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_short_key_gets_no_hint() {
    let (e, _f, _a, _d) = setup().await;
    let v = view(user(&e, Command::SetChatApiKey { api_key: "short".into() }).await);
    assert!(v.has_api_key);
    assert_eq!(v.api_key_hint, None);
}

/// Every response, the whole Settings, the audit log and Debug output must be
/// free of the key.
#[tokio::test(flavor = "multi_thread")]
async fn the_key_never_leaks_through_responses_settings_or_audit() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemSecretStore::default());
    let e = engine_at(&dir.path().join("satchel.db"), dir.path(), secrets.clone());

    let set = user(&e, Command::SetChatApiKey { api_key: KEY.into() }).await;
    let get = user(&e, Command::GetChatConfig).await;
    let set_cfg = user(&e, Command::SetChatConfig { config: ChatConfig::default() }).await;
    let settings = user(&e, Command::GetSettings).await;
    let audit = user(&e, Command::ListAudit { limit: None }).await;
    let stored_before = secrets.get(&satchel_core::secrets::llm_key()).unwrap();
    let cleared = user(&e, Command::ClearChatApiKey).await;

    for (what, v) in [("set key", &set), ("get", &get), ("set config", &set_cfg), ("settings", &settings), ("audit", &audit), ("cleared", &cleared)] {
        let text = v.to_string();
        assert!(!text.contains(KEY), "{what} leaked the key");
    }

    // The hint is the only key-derived value any response carries, and it is
    // the last four characters, not the key.
    let get_text = get.to_string();
    assert!(get_text.contains("\"cdef\""), "the hint should be the last four");

    // The audit records only the action.
    let text = audit.to_string();
    assert!(text.contains("chat_api_key_changed"));
    assert!(!text.contains(KEY));

    // Debug output redacts credentials (0015).
    let stored = stored_before.unwrap();
    assert!(matches!(&stored, Credential::Password { password } if password == KEY));
    assert!(!format!("{stored:?}").contains(KEY));

    // Nor does the settings table hold it.
    let rows: Vec<String> = e.store().get_setting::<serde_json::Value>("settings").unwrap().map(|v| vec![v.to_string()]).unwrap_or_default();
    for row in rows {
        assert!(!row.contains(KEY));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_config_is_not_in_the_synced_settings() {
    let (e, _f, _a, _d) = setup().await;
    let cfg = ChatConfig { base_url: "https://model.example/v1".into(), model: Some("gpt-test".into()), ..Default::default() };
    user(&e, Command::SetChatConfig { config: cfg.clone() }).await;
    user(&e, Command::SetChatApiKey { api_key: KEY.into() }).await;

    // `Settings` serialization, which the sync folder writes, has neither the
    // URL, the model nor the key.
    let settings = serde_json::to_string(&e.settings()).unwrap();
    for what in ["model.example", "gpt-test", KEY] {
        assert!(!settings.contains(what), "Settings carried {what}");
    }

    // And the folder holds none of it, even after a pass.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_string_lossy().to_string();
    user(&e, Command::EnableSync { folder: path.clone() }).await;
    user(&e, Command::SyncSettingsNow).await;
    for ent in std::fs::read_dir(folder.path()).unwrap() {
        let text = std::fs::read_to_string(ent.unwrap().path()).unwrap();
        for what in ["chat_config", "model.example", KEY, "cdef", "gpt-test"] {
            assert!(!text.contains(what), "the sync folder carried {what}");
        }
    }
    // The config itself is still local and intact.
    assert_eq!(e.chat_config().unwrap(), cfg);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_are_forbidden_every_chat_configuration_command() {
    let (e, _f, _a, _d) = setup().await;
    let caller = agent(&e, AgentPolicy::default()).await;
    let cmds = [
        Command::GetChatConfig,
        Command::SetChatConfig { config: ChatConfig::default() },
        Command::SetChatApiKey { api_key: KEY.into() },
        Command::ClearChatApiKey,
    ];
    for cmd in cmds {
        let err = e.handle(&caller, cmd.clone()).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Forbidden, "{cmd:?}");
        assert!(!cmd.allowed_for_agent(), "{cmd:?} must not be for agents");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_configuration_survives_a_reopen_without_migration() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("satchel.db");
    let cfg = ChatConfig {
        base_url: "https://kept.example/v1".into(),
        models: vec![ChatModel { id: "m1".into(), label: None, permission: ChatModelPermission::Standard }],
        model: Some("m1".into()),
        tools: ChatTools { send: true, ..Default::default() },
        limits: ChatLimits { sends_per_hour: 3, ..Default::default() },
        ..Default::default()
    };
    let secrets = Arc::new(FileSecretStore::new(dir.path().join("secrets.json")).unwrap());
    {
        let e = engine_at(&db, dir.path(), secrets.clone());
        e.save_chat_config(cfg.clone()).unwrap();
        e.set_chat_api_key(KEY).unwrap();
        assert_eq!(e.chat_config_view().unwrap().config, cfg);
        e.shutdown();
    }
    // Reopen the same database with the same file secrets: still there, with
    // no migration (the settings table already existed in v11).
    let e = engine_at(&db, dir.path(), secrets.clone());
    assert_eq!(e.chat_config().unwrap(), cfg);
    assert_eq!(e.chat_config_view().unwrap().api_key_hint.as_deref(), Some("cdef"));
}

/// T1 adds no table and no migration: a v11 database opens as it is, reads
/// the defaults, and stores the configuration in the settings row.
#[tokio::test(flavor = "multi_thread")]
async fn a_v11_database_reads_defaults_without_migration() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("satchel.db");
    {
        // Creating the database lays down the current schema and its version.
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(include_str!("../src/store/schema.sql")).unwrap();
        c.pragma_update(None, "user_version", 11).unwrap();
    }
    let e = engine_at(&db, dir.path(), Arc::new(MemSecretStore::default()));
    assert_eq!(e.chat_config().unwrap(), ChatConfig::default());
    assert_eq!(e.chat_config_view().unwrap().hard_limits, ChatLimits::hard());
    // Saving writes into the existing settings table; the version stays 11.
    e.save_chat_config(ChatConfig { base_url: "https://v11.example".into(), ..Default::default() }).unwrap();
    drop(e);
    let c = rusqlite::Connection::open(&db).unwrap();
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 11);
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_a_config_keeps_its_other_fields() {
    let (e, _f, _a, _d) = setup().await;
    let a = ChatConfig {
        base_url: "https://one.example".into(),
        system_prompt: "Be brief.".into(),
        models: vec![ChatModel { id: "one".into(), label: None, permission: ChatModelPermission::Full }],
        ..Default::default()
    };
    e.save_chat_config(a.clone()).unwrap();

    // A second save that only changes limits keeps everything else.
    let b = ChatConfig { limits: ChatLimits { tool_calls_per_turn: 5, ..a.limits }, ..a.clone() };
    let v = e.save_chat_config(b.clone()).unwrap();
    assert_eq!(v.config.base_url, "https://one.example");
    assert_eq!(v.config.system_prompt, "Be brief.");
    assert_eq!(v.config.models, a.models);
    assert_eq!(v.config.limits.tool_calls_per_turn, 5);
    assert_eq!(v.config.limits.sends_per_hour, ChatLimits::default().sends_per_hour);
}

/// Two saves from different tasks must not lose each other's fields: each
/// takes the whole configuration, so the last one wins, but neither leaves a
/// half-written row.
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_saves_leave_a_whole_configuration() {
    let (e, _f, _a, _d) = setup().await;
    let base = ChatConfig { base_url: "https://race.example".into(), ..Default::default() };
    let a = ChatConfig { system_prompt: "A".into(), ..base.clone() };
    let b = ChatConfig { system_prompt: "B".into(), ..base.clone() };
    let ea = e.clone();
    let eb = e.clone();
    let ha = tokio::spawn(async move { ea.save_chat_config(a) });
    let hb = tokio::spawn(async move { eb.save_chat_config(b) });
    ha.await.unwrap().unwrap();
    hb.await.unwrap().unwrap();
    // Whichever won, every field is one whole configuration's, never a mix.
    let got = e.chat_config().unwrap();
    assert_eq!(got.base_url, "https://race.example");
    assert!(got.system_prompt == "A" || got.system_prompt == "B", "{}", got.system_prompt);
    assert_eq!(got.limits, ChatLimits::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_config_over_a_hard_cap_or_with_a_bad_url_is_refused() {
    let (e, _f, _a, _d) = setup().await;
    let cfg = ChatConfig { limits: ChatLimits { sends_per_hour: 61, ..Default::default() }, ..Default::default() };
    let err = e.handle(&Caller::User, Command::SetChatConfig { config: cfg }).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);

    let cfg = ChatConfig { base_url: "ftp://nope".into(), ..Default::default() };
    let err = e.handle(&Caller::User, Command::SetChatConfig { config: cfg }).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);

    // Nothing was saved.
    assert_eq!(e.chat_config().unwrap(), ChatConfig::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_never_appears_in_tracing_output() {
    use std::sync::Mutex;
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    // A subscriber that keeps every event's message and fields as text, so a
    // `tracing::debug!(%key)` added later would show up here.
    #[derive(Default)]
    struct Capture(Mutex<String>);
    struct Fields<'a>(&'a mut String);
    impl Visit for Fields<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            let _ = write!(self.0, " {}={:?}", field.name(), value);
        }
    }
    impl Subscriber for Capture {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, event: &Event<'_>) {
            let mut text = String::new();
            event.record(&mut Fields(&mut text));
            self.0.lock().unwrap().push_str(&text);
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    let capture = Arc::new(Capture::default());
    // Only this test in this binary installs it, and earlier ones have run.
    let _ = tracing::subscriber::set_global_default(capture.clone());

    let (e, _f, _a, _d) = setup().await;
    user(&e, Command::SetChatApiKey { api_key: KEY.into() }).await;
    user(&e, Command::GetChatConfig).await;
    user(&e, Command::SetChatConfig { config: ChatConfig::default() }).await;
    user(&e, Command::ClearChatApiKey).await;

    let logged = capture.0.lock().unwrap();
    assert!(!logged.contains(KEY), "tracing output carried the key: {logged}");
}

#[tokio::test(flavor = "multi_thread")]
async fn configuration_changes_are_audited_without_key_material() {
    let (e, _f, _a, _d) = setup().await;
    user(&e, Command::SetChatConfig { config: ChatConfig::default() }).await;
    user(&e, Command::SetChatApiKey { api_key: KEY.into() }).await;
    user(&e, Command::ClearChatApiKey).await;

    let rows: Vec<AuditEntry> = serde_json::from_value(user(&e, Command::ListAudit { limit: None }).await).unwrap();
    let actions: Vec<&str> = rows.iter().filter(|r| r.action.starts_with("chat_")).map(|r| r.action.as_str()).collect();
    assert!(actions.contains(&"chat_config_changed"));
    assert_eq!(actions.iter().filter(|a| **a == "chat_api_key_changed").count(), 2);
    let seen = rows.iter().filter(|r| r.action == "chat_api_key_changed").map(|r| r.detail["action"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(seen, vec!["cleared", "set"]);
    for row in &rows {
        let text = serde_json::to_string(row).unwrap();
        assert!(!text.contains(KEY), "audit leaked the key");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_config_change_on_one_computer_does_not_reach_another() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_string_lossy().to_string();
    let (a, _fa, _aa, _da) = setup().await;
    let (b, _fb, _ab, _db) = setup().await;
    let code = user(&a, Command::EnableSync { folder: path.clone() }).await["code"].as_str().unwrap().to_string();
    user(&b, Command::JoinSync { folder: path, code }).await;

    let cfg = ChatConfig { base_url: "https://only-here.example".into(), ..Default::default() };
    user(&a, Command::SetChatConfig { config: cfg.clone() }).await;
    user(&a, Command::SyncSettingsNow).await;
    user(&b, Command::SyncSettingsNow).await;

    assert_eq!(b.chat_config().unwrap(), ChatConfig::default());
    assert_eq!(a.chat_config().unwrap(), cfg);
}
