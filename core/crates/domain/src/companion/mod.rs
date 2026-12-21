mod profiles;
mod state;

use std::fmt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior};

use profiles::{
    insert_default_role, read_role, read_user, read_world, save_role, save_user, save_world,
};
use state::{StoredState, MAX_ELAPSED_MS};

pub use profiles::{EraMode, RoleAvatar, RoleProfile, UserProfile, WorldBlueprint};
pub use state::{CareAction, RoleState};

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug)]
pub enum LocalError {
    Storage(rusqlite::Error),
    SchemaVersion(i64),
    Field(&'static str),
    StatePaused,
}

impl fmt::Display for LocalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(_) => f.write_str("storage_unavailable"),
            Self::SchemaVersion(_) => f.write_str("schema_unsupported"),
            Self::Field(field) => write!(f, "field:{field}"),
            Self::StatePaused => f.write_str("simulation_paused"),
        }
    }
}

impl std::error::Error for LocalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for LocalError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

type Result<T> = std::result::Result<T, LocalError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalMessage {
    pub seq: u32,
    pub speaker: String,
    pub text: String,
    pub status: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MessagePage {
    pub messages: Vec<LocalMessage>,
    pub has_older: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompanionSnapshot {
    pub setup_completed: bool,
    pub role_id: String,
    pub conversation_id: String,
    pub role: RoleProfile,
    pub world: WorldBlueprint,
    pub user: UserProfile,
    pub state: RoleState,
    pub history: MessagePage,
}

pub struct CompanionStore {
    db: Connection,
    last_tick: Option<i64>,
}

impl CompanionStore {
    pub fn open(path: &Path) -> Result<Self> {
        Self::initialize(Connection::open(path)?, Moment::now().utc_ms)
    }

    fn initialize(mut db: Connection, utc_ms: i64) -> Result<Self> {
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
        match version {
            0 => {
                tx.execute_batch(include_str!("schema.sql"))?;
                insert_default_role(&tx)?;
                tx.execute_batch(
                    "INSERT INTO world_blueprint (role_id) VALUES (1);
                     INSERT INTO user_profile (id) VALUES (1);
                     INSERT INTO main_conversation (id, role_id) VALUES (1, 1);
                     INSERT INTO local_setup (id) VALUES (1);",
                )?;
                StoredState::initialize(&tx, utc_ms)?;
            }
            SCHEMA_VERSION => {}
            _ => return Err(LocalError::SchemaVersion(version)),
        }
        tx.commit()?;
        Ok(Self {
            db,
            last_tick: None,
        })
    }

    pub fn snapshot(&mut self) -> Result<CompanionSnapshot> {
        self.snapshot_at(Moment::now(), false)
    }

    pub fn complete_setup(&mut self) -> Result<CompanionSnapshot> {
        self.snapshot_at(Moment::now(), true)
    }

    fn snapshot_at(&mut self, now: Moment, complete: bool) -> Result<CompanionSnapshot> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if complete {
            tx.execute(
                "UPDATE local_setup SET completed = 1 WHERE id = 1 AND completed = 0",
                [],
            )?;
        }
        let mut state = StoredState::read(&tx)?;
        let elapsed = now.elapsed_since(self.last_tick, state.last_utc_ms);
        if elapsed != 0 || state.last_utc_ms != now.utc_ms {
            state.settle(now.utc_ms, elapsed);
            state.save(&tx)?;
        }
        let snapshot = CompanionSnapshot {
            setup_completed: tx.query_row(
                "SELECT completed FROM local_setup WHERE id = 1",
                [],
                |row| row.get(0),
            )?,
            role_id: tx.query_row("SELECT role_id FROM role_profile WHERE id = 1", [], |row| {
                row.get(0)
            })?,
            conversation_id: tx.query_row(
                "SELECT conversation_id FROM main_conversation WHERE id = 1",
                [],
                |row| row.get(0),
            )?,
            role: read_role(&tx)?,
            world: read_world(&tx)?,
            user: read_user(&tx)?,
            state: state.summary(),
            history: read_messages(&tx, i64::MAX)?,
        };
        tx.commit()?;
        self.last_tick = now.tick_ms;
        Ok(snapshot)
    }

    pub fn messages_before(&self, before_seq: u32) -> Result<MessagePage> {
        Ok(read_messages(&self.db, before_seq.into())?)
    }

    pub fn save_role_profile(&mut self, profile: RoleProfile) -> Result<RoleProfile> {
        let tx = self.db.transaction()?;
        let saved = save_role(&tx, profile)?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn reset_role_profile(&mut self) -> Result<RoleProfile> {
        self.save_role_profile(RoleProfile::default())
    }

    pub fn save_world_blueprint(&mut self, profile: WorldBlueprint) -> Result<WorldBlueprint> {
        let tx = self.db.transaction()?;
        let saved = save_world(&tx, profile)?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn save_user_profile(&mut self, profile: UserProfile) -> Result<UserProfile> {
        let tx = self.db.transaction()?;
        let saved = save_user(&tx, profile)?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn record_care(&mut self, event_id: &str, action: CareAction) -> Result<RoleState> {
        self.record_care_at(event_id, action, Moment::now())
    }

    fn record_care_at(
        &mut self,
        event_id: &str,
        action: CareAction,
        now: Moment,
    ) -> Result<RoleState> {
        if event_id.is_empty()
            || event_id.len() > 64
            || !event_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(LocalError::Field("event_id"));
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = tx.execute(
            "INSERT INTO care_event (event_id, role_id, action, utc_ms) VALUES (?1, 1, ?2, ?3)
             ON CONFLICT(event_id) DO NOTHING",
            (event_id, action.as_str(), now.utc_ms),
        )?;
        let mut state = StoredState::read(&tx)?;
        if inserted == 0 {
            return Ok(state.summary());
        }
        state.settle(
            now.utc_ms,
            now.elapsed_since(self.last_tick, state.last_utc_ms),
        );
        state.apply(action)?;
        state.save(&tx)?;
        tx.commit()?;
        self.last_tick = now.tick_ms;
        Ok(state.summary())
    }
}

fn read_messages(db: &Connection, before_seq: i64) -> rusqlite::Result<MessagePage> {
    const PAGE_SIZE: u16 = 50;
    let mut statement = db.prepare(
        "SELECT seq, speaker, text, status FROM message
         WHERE conversation_id = 1 AND seq < ?1 ORDER BY seq DESC LIMIT ?2",
    )?;
    let mut messages = statement
        .query_map((before_seq, PAGE_SIZE + 1), |row| {
            Ok(LocalMessage {
                seq: row.get(0)?,
                speaker: row.get(1)?,
                text: row.get(2)?,
                status: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_older = messages.len() > usize::from(PAGE_SIZE);
    messages.truncate(usize::from(PAGE_SIZE));
    messages.reverse();
    Ok(MessagePage {
        messages,
        has_older,
    })
}

#[derive(Clone, Copy)]
struct Moment {
    utc_ms: i64,
    tick_ms: Option<i64>,
}

impl Moment {
    fn now() -> Self {
        let utc_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or_else(|error| -millis(error.duration()), millis);
        Self {
            utc_ms,
            tick_ms: monotonic_ms(),
        }
    }

    fn elapsed_since(self, last_tick: Option<i64>, last_utc_ms: i64) -> i64 {
        self.tick_ms
            .zip(last_tick)
            .map_or_else(
                || self.utc_ms.saturating_sub(last_utc_ms),
                |(now, last)| now.saturating_sub(last),
            )
            .clamp(0, MAX_ELAPSED_MS)
    }
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(not(target_os = "android"))]
fn monotonic_ms() -> Option<i64> {
    use std::sync::LazyLock;
    use std::time::Instant;

    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    Some(millis(START.elapsed()))
}

#[cfg(target_os = "android")]
fn monotonic_ms() -> Option<i64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // BOOTTIME includes time spent in device suspend, unlike CLOCK_MONOTONIC.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) };
    (result == 0).then(|| millis(Duration::new(time.tv_sec as u64, time.tv_nsec as u32)))
}

#[cfg(test)]
mod tests;
