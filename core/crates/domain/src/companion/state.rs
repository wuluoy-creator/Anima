use rusqlite::{params, Connection};

use super::{LocalError, Result};

// Keep fractional points so settling more often does not change the rates.
const POINT: i64 = 1_800_000;
const MAX_SCORE: i64 = 100 * POINT;
pub(super) const MAX_ELAPSED_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CareAction {
    Feed,
    StartRest,
    EndRest,
    Pause,
    Resume,
}

impl CareAction {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Feed => "feed",
            Self::StartRest => "start_rest",
            Self::EndRest => "end_rest",
            Self::Pause => "pause",
            Self::Resume => "resume",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleState {
    pub mood: u8,
    pub energy: u8,
    pub satiety: u8,
    pub resting: bool,
    pub paused: bool,
    pub last_change: String,
}

pub(super) struct StoredState {
    mood: i64,
    energy: i64,
    satiety: i64,
    resting: bool,
    paused: bool,
    pub last_utc_ms: i64,
    last_change: String,
}

impl StoredState {
    pub fn initialize(db: &Connection, utc_ms: i64) -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO role_state (role_id, mood, energy, satiety, last_utc_ms)
             VALUES (1, ?1, ?2, ?3, ?4)",
            (75 * POINT, 85 * POINT, 70 * POINT, utc_ms),
        )?;
        Ok(())
    }

    pub fn read(db: &Connection) -> rusqlite::Result<Self> {
        db.query_row(
            "SELECT mood, energy, satiety, resting, paused, last_utc_ms, last_change
             FROM role_state WHERE role_id = 1",
            [],
            |row| {
                Ok(Self {
                    mood: row.get(0)?,
                    energy: row.get(1)?,
                    satiety: row.get(2)?,
                    resting: row.get(3)?,
                    paused: row.get(4)?,
                    last_utc_ms: row.get(5)?,
                    last_change: row.get(6)?,
                })
            },
        )
    }

    pub fn save(&self, db: &Connection) -> rusqlite::Result<()> {
        db.execute(
            "UPDATE role_state SET mood = ?1, energy = ?2, satiety = ?3, resting = ?4,
             paused = ?5, last_utc_ms = ?6, last_change = ?7 WHERE role_id = 1",
            params![
                self.mood,
                self.energy,
                self.satiety,
                self.resting,
                self.paused,
                self.last_utc_ms,
                self.last_change,
            ],
        )?;
        Ok(())
    }

    pub fn summary(&self) -> RoleState {
        RoleState {
            mood: points(self.mood),
            energy: points(self.energy),
            satiety: points(self.satiety),
            resting: self.resting,
            paused: self.paused,
            last_change: self.last_change.clone(),
        }
    }

    pub fn settle(&mut self, utc_ms: i64, elapsed_ms: i64) {
        self.last_utc_ms = utc_ms;
        if self.paused || elapsed_ms == 0 {
            return;
        }
        let before = self.summary();
        self.mood = bounded(self.mood - elapsed_ms);
        self.satiety = bounded(self.satiety - 3 * elapsed_ms);
        self.energy = bounded(self.energy + if self.resting { 6 } else { -2 } * elapsed_ms);
        let after = self.summary();
        if before.energy != after.energy
            || before.satiety != after.satiety
            || before.mood != after.mood
        {
            self.last_change = if self.resting {
                "rest_elapsed"
            } else {
                "time_elapsed"
            }
            .into();
        }
    }

    pub fn apply(&mut self, action: CareAction) -> Result<()> {
        if self.paused
            && matches!(
                action,
                CareAction::Feed | CareAction::StartRest | CareAction::EndRest
            )
        {
            return Err(LocalError::StatePaused);
        }
        self.last_change = match action {
            CareAction::Feed => {
                self.satiety = bounded(self.satiety + 20 * POINT);
                self.mood = bounded(self.mood + 4 * POINT);
                "fed"
            }
            CareAction::StartRest if !self.resting => {
                self.resting = true;
                "rest_started"
            }
            CareAction::EndRest if self.resting => {
                self.resting = false;
                "rest_ended"
            }
            CareAction::Pause if !self.paused => {
                self.paused = true;
                "paused"
            }
            CareAction::Resume if self.paused => {
                self.paused = false;
                "resumed"
            }
            _ => return Ok(()),
        }
        .into();
        Ok(())
    }
}

fn points(value: i64) -> u8 {
    ((value + POINT / 2) / POINT) as u8
}

fn bounded(value: i64) -> i64 {
    value.clamp(0, MAX_SCORE)
}
