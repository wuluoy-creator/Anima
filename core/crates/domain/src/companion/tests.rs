use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const HOUR: i64 = 3_600_000;

fn at(utc: i64, tick: i64) -> Moment {
    Moment {
        utc_ms: utc,
        tick_ms: Some(tick),
    }
}

fn in_memory() -> CompanionStore {
    CompanionStore::initialize(Connection::open_in_memory().unwrap(), 0).unwrap()
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let prefix = format!(
            "anima-companion-{}-{}-{}",
            std::process::id(),
            Moment::now().utc_ms,
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(prefix);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("companion.sqlite3"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[test]
fn startup_reuses_singletons_and_preserves_partial_setup_and_existing_history() {
    let dir = TestDirectory::new();
    let path = dir.0.join("companion.sqlite3");
    let mut store = CompanionStore::initialize(Connection::open(&path).unwrap(), 0).unwrap();
    let initial = store.snapshot_at(at(0, 0), false).unwrap();
    assert!(!initial.setup_completed);
    assert_eq!(
        initial.world,
        WorldBlueprint {
            revision: 1,
            ..WorldBlueprint::default()
        }
    );
    assert_eq!(
        initial.user,
        UserProfile {
            revision: 1,
            ..UserProfile::default()
        }
    );
    assert!(initial.history.messages.is_empty());
    assert!(!initial.history.has_older);

    let edited = store
        .save_role_profile(RoleProfile {
            display_name: "  小芽  ".into(),
            avatar_ref: RoleAvatar::Moon,
            ..initial.role.clone()
        })
        .unwrap();
    store
        .db
        .execute_batch(
            "INSERT INTO message (conversation_id, turn_id, seq, speaker, text, utc_ms, status)
         VALUES (1, 'turn1', 1, 'user', '合成历史', 0, 'completed'),
                (1, 'turn1', 2, 'assistant', '保留片段', 0, 'interrupted');",
        )
        .unwrap();
    let fed = store
        .record_care_at("initial-feed", CareAction::Feed, at(0, 0))
        .unwrap();
    drop(store);

    let mut store = CompanionStore::initialize(Connection::open(&path).unwrap(), 0).unwrap();
    let reopened = store.snapshot_at(at(0, 0), false).unwrap();
    assert_eq!(reopened.role_id, initial.role_id);
    assert_eq!(reopened.conversation_id, initial.conversation_id);
    assert_eq!(reopened.role, edited);
    assert_eq!(reopened.role.display_name, "小芽");
    assert_eq!(reopened.role.revision, 2);
    assert_eq!(reopened.state, fed);
    assert_eq!(
        reopened
            .history
            .messages
            .iter()
            .map(|message| (message.seq, message.text.as_str(), message.status.as_str()))
            .collect::<Vec<_>>(),
        [(1, "合成历史", "completed"), (2, "保留片段", "interrupted")]
    );
    assert!(!reopened.setup_completed);
    assert_eq!(
        store
            .record_care_at("initial-feed", CareAction::Feed, at(0, 0))
            .unwrap(),
        fed
    );
    let completed = store.snapshot_at(at(0, 0), true).unwrap();
    assert_eq!(
        completed,
        CompanionSnapshot {
            setup_completed: true,
            ..reopened
        }
    );
    assert_eq!(store.snapshot_at(at(0, 0), true).unwrap(), completed);
    drop(store);

    let mut store = CompanionStore::initialize(Connection::open(&path).unwrap(), 0).unwrap();
    assert_eq!(store.snapshot_at(at(0, 0), false).unwrap(), completed);
    assert!(store
        .db
        .execute(
            "INSERT INTO main_conversation (id, role_id) VALUES (2, 1)",
            []
        )
        .is_err());
    assert!(store
        .db
        .execute("UPDATE role_profile SET id = 2", [])
        .is_err());
}

#[test]
fn profile_validation_and_independent_resets_do_not_mutate_saved_data() {
    let mut store = in_memory();
    let start = store.snapshot_at(at(0, 0), true).unwrap();
    let role = store
        .save_role_profile(RoleProfile {
            display_name: "小禾".into(),
            voice: "先听，不急着给建议。".into(),
            ..start.role.clone()
        })
        .unwrap();
    let world = store
        .save_world_blueprint(WorldBlueprint {
            world_name: "江畔书肆".into(),
            era_mode: Some(EraMode::Ancient),
            rules: "靠书信传递消息。".into(),
            ..WorldBlueprint::default()
        })
        .unwrap();
    let user = store
        .save_user_profile(UserProfile {
            preferred_name: "阿禾".into(),
            bio: "🌱".repeat(1000),
            ..UserProfile::default()
        })
        .unwrap();
    let fed = store
        .record_care_at("profile-feed", CareAction::Feed, at(0, 0))
        .unwrap();
    store.db.execute_batch(
        "INSERT INTO message (conversation_id, turn_id, seq, speaker, text, utc_ms, status, recall_eligibility)
         VALUES (1, 'turn1', 1, 'user', '档案外的历史', 0, 'completed', 'eligible');",
    ).unwrap();
    let edited = store.snapshot_at(at(0, 0), false).unwrap();

    assert!(matches!(
        store.save_role_profile(RoleProfile {
            display_name: "\n\u{3000}".into(),
            ..role.clone()
        }),
        Err(LocalError::Field("display_name"))
    ));
    assert!(matches!(
        store.save_role_profile(RoleProfile {
            appearance: "芽".repeat(1001),
            ..role.clone()
        }),
        Err(LocalError::Field("appearance"))
    ));
    assert!(matches!(
        store.save_world_blueprint(WorldBlueprint {
            world_name: "镇".repeat(61),
            ..world.clone()
        }),
        Err(LocalError::Field("world_name"))
    ));
    assert!(matches!(
        store.save_user_profile(UserProfile {
            bio: "🌱".repeat(1001),
            ..user.clone()
        }),
        Err(LocalError::Field("bio"))
    ));
    assert_eq!(store.snapshot_at(at(0, 0), false).unwrap(), edited);

    let restored = store.reset_role_profile().unwrap();
    assert_eq!(
        restored,
        RoleProfile {
            revision: role.revision + 1,
            ..RoleProfile::default()
        }
    );
    let after_restore = store.snapshot_at(at(0, 0), false).unwrap();
    assert_eq!(
        after_restore,
        CompanionSnapshot {
            role: restored.clone(),
            ..edited
        }
    );
    assert_eq!(after_restore.world, world);
    assert_eq!(after_restore.user, user);
    assert_eq!(after_restore.state, fed);
    assert!(after_restore.setup_completed);
    let cleared_world = store
        .save_world_blueprint(WorldBlueprint::default())
        .unwrap();
    let after_world = store.snapshot_at(at(0, 0), false).unwrap();
    assert_eq!(
        after_world,
        CompanionSnapshot {
            world: cleared_world,
            ..after_restore
        }
    );
    let cleared_user = store.save_user_profile(UserProfile::default()).unwrap();
    assert_eq!(
        store.snapshot_at(at(0, 0), false).unwrap(),
        CompanionSnapshot {
            user: cleared_user,
            ..after_world
        }
    );
    let eligibility: String = store
        .db
        .query_row(
            "SELECT recall_eligibility FROM message WHERE seq = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(eligibility, "eligible");
}

#[test]
fn care_is_idempotent_and_rest_is_bounded_even_across_wall_clock_changes() {
    let mut store = in_memory();
    let before = store.snapshot_at(at(3 * HOUR, 0), false).unwrap();
    let fed = store
        .record_care_at("feed-1", CareAction::Feed, at(3 * HOUR, 0))
        .unwrap();
    assert_eq!(fed.satiety, before.state.satiety + 20);
    assert_eq!(fed.last_change, "fed");
    assert_eq!(
        store
            .record_care_at("feed-1", CareAction::Feed, at(3 * HOUR, 0))
            .unwrap(),
        fed
    );
    let resting = store
        .record_care_at("rest-1", CareAction::StartRest, at(3 * HOUR, 0))
        .unwrap();
    assert!(resting.resting);
    let back = store.snapshot_at(at(HOUR, HOUR), false).unwrap().state;
    assert_eq!(back.energy, resting.energy + 12);
    assert_eq!(back.satiety, resting.satiety - 6);
    assert_eq!(back.last_change, "rest_elapsed");
    let jump = store
        .snapshot_at(at(1_000 * HOUR, 2 * HOUR), false)
        .unwrap()
        .state;
    assert_eq!(jump.energy, back.energy + 12);
    assert_eq!(jump.satiety, back.satiety - 6);
    let ended = store
        .record_care_at("rest-2", CareAction::EndRest, at(1_001 * HOUR, 3 * HOUR))
        .unwrap();
    assert_eq!(ended.energy, 100);
    assert!(!ended.resting);
    assert_eq!(ended.last_change, "rest_ended");
    let count: u32 = store
        .db
        .query_row("SELECT count(*) FROM care_event", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 3);
}

#[test]
fn paused_time_is_not_replayed_and_reopening_uses_bounded_utc() {
    let mut store = in_memory();
    let paused = store
        .record_care_at("pause-1", CareAction::Pause, at(0, 0))
        .unwrap();
    assert!(paused.paused);
    assert!(matches!(
        store.record_care_at("blocked-feed", CareAction::Feed, at(HOUR, HOUR)),
        Err(LocalError::StatePaused)
    ));
    assert_eq!(
        store
            .snapshot_at(at(1000 * HOUR, 30 * HOUR), false)
            .unwrap()
            .state,
        paused
    );
    let resumed = store
        .record_care_at("resume-1", CareAction::Resume, at(1001 * HOUR, 31 * HOUR))
        .unwrap();
    assert_eq!(
        resumed,
        RoleState {
            paused: false,
            last_change: "resumed".into(),
            ..paused
        }
    );
    let next = store
        .snapshot_at(at(1002 * HOUR, 32 * HOUR), false)
        .unwrap()
        .state;
    assert_eq!(next.energy, resumed.energy - 4);
    assert!(store
        .record_care_at("blocked-feed", CareAction::Feed, at(1002 * HOUR, 32 * HOUR))
        .is_ok());

    let mut store = in_memory();
    let initial = store.snapshot_at(at(0, 0), false).unwrap().state;
    store.last_tick = None;
    let back = store.snapshot_at(at(-1000 * HOUR, 0), false).unwrap().state;
    assert_eq!(back, initial);
    assert_eq!(
        store
            .snapshot_at(at(-999 * HOUR, HOUR), false)
            .unwrap()
            .state
            .mood,
        initial.mood - 2
    );
    store.last_tick = None;
    let long = store.snapshot_at(at(1000 * HOUR, 0), false).unwrap().state;
    assert_eq!(long.mood, initial.mood - 2 - 48);
    assert_eq!((long.energy, long.satiety), (0, 0));
    assert_eq!(
        store.snapshot_at(at(1000 * HOUR, 0), false).unwrap().state,
        long
    );
}

#[test]
fn preserved_history_pages_do_not_skip_or_duplicate_messages() {
    let mut store = in_memory();
    store.db.execute_batch(
        "WITH RECURSIVE seqs(seq) AS (VALUES (1) UNION ALL SELECT seq+1 FROM seqs WHERE seq < 103)
         INSERT INTO message (conversation_id, turn_id, seq, speaker, text, utc_ms, status)
         SELECT 1, 'turn' || seq, seq, 'user', '合成消息 ' || seq, seq, 'completed' FROM seqs;",
    ).unwrap();
    let recent = store.snapshot_at(at(0, 0), false).unwrap().history;
    assert!(recent.has_older);
    let middle = store.messages_before(recent.messages[0].seq).unwrap();
    assert!(middle.has_older);
    let oldest = store.messages_before(middle.messages[0].seq).unwrap();
    assert!(!oldest.has_older);
    assert_eq!(
        oldest
            .messages
            .into_iter()
            .chain(middle.messages)
            .chain(recent.messages)
            .map(|message| message.seq)
            .collect::<Vec<_>>(),
        (1..=103).collect::<Vec<_>>()
    );
}

#[test]
fn unknown_schema_is_not_downgraded_or_reinitialized() {
    let db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        CompanionStore::initialize(db, 0),
        Err(LocalError::SchemaVersion(2))
    ));
}
