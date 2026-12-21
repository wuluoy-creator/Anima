use rusqlite::{params, Connection};

use super::{LocalError, Result};

const NAME_LIMIT: usize = 60;
const TEXT_LIMIT: usize = 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoleAvatar {
    Sprout,
    Moon,
    Star,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleProfile {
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

impl Default for RoleProfile {
    fn default() -> Self {
        Self {
            display_name: "Anima".into(),
            avatar_ref: RoleAvatar::Sprout,
            identity: "住在虚构日常里的陪伴伙伴。".into(),
            appearance: String::new(),
            personality: "温和、好奇，尊重彼此的空间。".into(),
            habits: String::new(),
            voice: "自然、简洁，倾诉时先倾听。".into(),
            boundaries: "不把虚构经历当作现实，也不替用户作决定。".into(),
            revision: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EraMode {
    Modern,
    Ancient,
    Fantasy,
    Custom,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorldBlueprint {
    pub world_name: String,
    pub era_mode: Option<EraMode>,
    pub background: String,
    pub tone: String,
    pub rules: String,
    pub scenes: String,
    pub relationships: String,
    pub revision: u32,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UserProfile {
    pub preferred_name: String,
    pub bio: String,
    pub relationship: String,
    pub communication: String,
    pub topics: String,
    pub revision: u32,
}

pub(super) fn insert_default_role(db: &Connection) -> rusqlite::Result<()> {
    let profile = RoleProfile::default();
    db.execute(
        "INSERT INTO role_profile
         (id, display_name, avatar_ref, identity, appearance, personality, habits, voice, boundaries)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            profile.display_name,
            profile.avatar_ref as u8,
            profile.identity,
            profile.appearance,
            profile.personality,
            profile.habits,
            profile.voice,
            profile.boundaries,
        ],
    )?;
    Ok(())
}

pub(super) fn read_role(db: &Connection) -> rusqlite::Result<RoleProfile> {
    db.query_row(
        "SELECT display_name, avatar_ref, identity, appearance, personality, habits, voice,
                boundaries, revision FROM role_profile WHERE id = 1",
        [],
        |row| {
            let avatar_ref = match row.get::<_, u8>(1)? {
                0 => RoleAvatar::Sprout,
                1 => RoleAvatar::Moon,
                2 => RoleAvatar::Star,
                value => return Err(rusqlite::Error::IntegralValueOutOfRange(1, value.into())),
            };
            Ok(RoleProfile {
                display_name: row.get(0)?,
                avatar_ref,
                identity: row.get(2)?,
                appearance: row.get(3)?,
                personality: row.get(4)?,
                habits: row.get(5)?,
                voice: row.get(6)?,
                boundaries: row.get(7)?,
                revision: row.get(8)?,
            })
        },
    )
}

pub(super) fn read_world(db: &Connection) -> rusqlite::Result<WorldBlueprint> {
    db.query_row(
        "SELECT world_name, era_mode, background, tone, rules, scenes, relationships, revision
         FROM world_blueprint WHERE role_id = 1",
        [],
        |row| {
            let era_mode = match row.get::<_, Option<u8>>(1)? {
                None => None,
                Some(0) => Some(EraMode::Modern),
                Some(1) => Some(EraMode::Ancient),
                Some(2) => Some(EraMode::Fantasy),
                Some(3) => Some(EraMode::Custom),
                Some(value) => {
                    return Err(rusqlite::Error::IntegralValueOutOfRange(1, value.into()));
                }
            };
            Ok(WorldBlueprint {
                world_name: row.get(0)?,
                era_mode,
                background: row.get(2)?,
                tone: row.get(3)?,
                rules: row.get(4)?,
                scenes: row.get(5)?,
                relationships: row.get(6)?,
                revision: row.get(7)?,
            })
        },
    )
}

pub(super) fn read_user(db: &Connection) -> rusqlite::Result<UserProfile> {
    db.query_row(
        "SELECT preferred_name, bio, relationship, communication, topics, revision
         FROM user_profile WHERE id = 1",
        [],
        |row| {
            Ok(UserProfile {
                preferred_name: row.get(0)?,
                bio: row.get(1)?,
                relationship: row.get(2)?,
                communication: row.get(3)?,
                topics: row.get(4)?,
                revision: row.get(5)?,
            })
        },
    )
}

pub(super) fn save_role(db: &Connection, mut profile: RoleProfile) -> Result<RoleProfile> {
    profile.display_name = profile.display_name.trim().into();
    if profile.display_name.is_empty() {
        return Err(LocalError::Field("display_name"));
    }
    check("display_name", &profile.display_name, NAME_LIMIT)?;
    check_long_fields([
        ("identity", &profile.identity),
        ("appearance", &profile.appearance),
        ("personality", &profile.personality),
        ("habits", &profile.habits),
        ("voice", &profile.voice),
        ("boundaries", &profile.boundaries),
    ])?;
    profile.revision = db.query_row(
        "UPDATE role_profile SET display_name = ?1, avatar_ref = ?2, identity = ?3,
         appearance = ?4, personality = ?5, habits = ?6, voice = ?7, boundaries = ?8,
         revision = revision + 1 WHERE id = 1 RETURNING revision",
        params![
            profile.display_name,
            profile.avatar_ref as u8,
            profile.identity,
            profile.appearance,
            profile.personality,
            profile.habits,
            profile.voice,
            profile.boundaries,
        ],
        |row| row.get(0),
    )?;
    Ok(profile)
}

pub(super) fn save_world(db: &Connection, mut profile: WorldBlueprint) -> Result<WorldBlueprint> {
    check("world_name", &profile.world_name, NAME_LIMIT)?;
    check_long_fields([
        ("background", &profile.background),
        ("tone", &profile.tone),
        ("rules", &profile.rules),
        ("scenes", &profile.scenes),
        ("relationships", &profile.relationships),
    ])?;
    profile.revision = db.query_row(
        "UPDATE world_blueprint SET world_name = ?1, era_mode = ?2, background = ?3, tone = ?4,
         rules = ?5, scenes = ?6, relationships = ?7, revision = revision + 1 WHERE role_id = 1
         RETURNING revision",
        params![
            profile.world_name,
            profile.era_mode.map(|mode| mode as u8),
            profile.background,
            profile.tone,
            profile.rules,
            profile.scenes,
            profile.relationships,
        ],
        |row| row.get(0),
    )?;
    Ok(profile)
}

pub(super) fn save_user(db: &Connection, mut profile: UserProfile) -> Result<UserProfile> {
    check("preferred_name", &profile.preferred_name, NAME_LIMIT)?;
    check_long_fields([
        ("bio", &profile.bio),
        ("relationship", &profile.relationship),
        ("communication", &profile.communication),
        ("topics", &profile.topics),
    ])?;
    profile.revision = db.query_row(
        "UPDATE user_profile SET preferred_name = ?1, bio = ?2, relationship = ?3,
         communication = ?4, topics = ?5, revision = revision + 1 WHERE id = 1 RETURNING revision",
        params![
            profile.preferred_name,
            profile.bio,
            profile.relationship,
            profile.communication,
            profile.topics,
        ],
        |row| row.get(0),
    )?;
    Ok(profile)
}

fn check_long_fields<'a>(
    fields: impl IntoIterator<Item = (&'static str, &'a String)>,
) -> Result<()> {
    for (field, value) in fields {
        check(field, value, TEXT_LIMIT)?;
    }
    Ok(())
}

fn check(field: &'static str, value: &str, limit: usize) -> Result<()> {
    if value.contains('\0') || value.chars().take(limit + 1).count() > limit {
        Err(LocalError::Field(field))
    } else {
        Ok(())
    }
}
