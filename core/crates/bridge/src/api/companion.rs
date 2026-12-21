use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub use anima_core::companion::{
    CareAction, CompanionSnapshot, EraMode, LocalMessage, MessagePage, RoleAvatar, RoleProfile,
    RoleState, UserProfile, WorldBlueprint,
};
use anima_core::companion::{CompanionStore, LocalError};
use flutter_rust_bridge::{for_generated::anyhow, frb};

#[frb(mirror(RoleAvatar))]
pub enum _RoleAvatar {
    Sprout,
    Moon,
    Star,
}

#[frb(mirror(RoleProfile))]
pub struct _RoleProfile {
    pub display_name: String,
    pub avatar_ref: RoleAvatar,
    pub identity: String,
    pub appearance: String,
    pub personality: String,
    pub habits: String,
    pub voice: String,
    pub boundaries: String,
    pub revision: u32,
}

#[frb(mirror(EraMode))]
pub enum _EraMode {
    Modern,
    Ancient,
    Fantasy,
    Custom,
}

#[frb(mirror(WorldBlueprint))]
pub struct _WorldBlueprint {
    pub world_name: String,
    pub era_mode: Option<EraMode>,
    pub background: String,
    pub tone: String,
    pub rules: String,
    pub scenes: String,
    pub relationships: String,
    pub revision: u32,
}

#[frb(mirror(UserProfile))]
pub struct _UserProfile {
    pub preferred_name: String,
    pub bio: String,
    pub relationship: String,
    pub communication: String,
    pub topics: String,
    pub revision: u32,
}

#[frb(mirror(CareAction))]
pub enum _CareAction {
    Feed,
    StartRest,
    EndRest,
    Pause,
    Resume,
}

#[frb(mirror(RoleState))]
pub struct _RoleState {
    pub mood: u8,
    pub energy: u8,
    pub satiety: u8,
    pub resting: bool,
    pub paused: bool,
    pub last_change: String,
}

#[frb(mirror(LocalMessage))]
pub struct _LocalMessage {
    pub seq: u32,
    pub speaker: String,
    pub text: String,
    pub status: String,
}

#[frb(mirror(MessagePage))]
pub struct _MessagePage {
    pub messages: Vec<LocalMessage>,
    pub has_older: bool,
}

#[frb(mirror(CompanionSnapshot))]
pub struct _CompanionSnapshot {
    pub setup_completed: bool,
    pub role_id: String,
    pub conversation_id: String,
    pub role: RoleProfile,
    pub world: WorldBlueprint,
    pub user: UserProfile,
    pub state: RoleState,
    pub history: MessagePage,
}

#[frb(opaque)]
pub struct LocalCompanion {
    store: Mutex<CompanionStore>,
}

pub fn open_local_companion(path: String) -> anyhow::Result<LocalCompanion> {
    let store = CompanionStore::open(Path::new(&path)).map_err(public_error)?;
    Ok(LocalCompanion {
        store: Mutex::new(store),
    })
}

impl LocalCompanion {
    #[frb(ignore)]
    fn store(&self) -> anyhow::Result<MutexGuard<'_, CompanionStore>> {
        self.store
            .lock()
            .map_err(|_| anyhow::Error::msg("storage_unavailable"))
    }

    pub fn snapshot(&self) -> anyhow::Result<CompanionSnapshot> {
        self.store()?.snapshot().map_err(public_error)
    }

    pub fn messages_before(&self, before_seq: u32) -> anyhow::Result<MessagePage> {
        self.store()?
            .messages_before(before_seq)
            .map_err(public_error)
    }

    pub fn complete_setup(&self) -> anyhow::Result<CompanionSnapshot> {
        self.store()?.complete_setup().map_err(public_error)
    }

    pub fn save_role_profile(&self, profile: RoleProfile) -> anyhow::Result<RoleProfile> {
        self.store()?
            .save_role_profile(profile)
            .map_err(public_error)
    }

    pub fn reset_role_profile(&self) -> anyhow::Result<RoleProfile> {
        self.store()?.reset_role_profile().map_err(public_error)
    }

    pub fn save_world_blueprint(&self, profile: WorldBlueprint) -> anyhow::Result<WorldBlueprint> {
        self.store()?
            .save_world_blueprint(profile)
            .map_err(public_error)
    }

    pub fn save_user_profile(&self, profile: UserProfile) -> anyhow::Result<UserProfile> {
        self.store()?
            .save_user_profile(profile)
            .map_err(public_error)
    }

    pub fn record_care(&self, event_id: String, action: CareAction) -> anyhow::Result<RoleState> {
        self.store()?
            .record_care(&event_id, action)
            .map_err(public_error)
    }
}

fn public_error(error: LocalError) -> anyhow::Error {
    anyhow::Error::msg(error.to_string())
}
