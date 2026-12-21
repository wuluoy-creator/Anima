CREATE TABLE role_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    role_id TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    display_name TEXT NOT NULL,
    avatar_ref INTEGER NOT NULL CHECK (avatar_ref BETWEEN 0 AND 2),
    identity TEXT NOT NULL,
    appearance TEXT NOT NULL,
    personality TEXT NOT NULL,
    habits TEXT NOT NULL,
    voice TEXT NOT NULL,
    boundaries TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE world_blueprint (
    role_id INTEGER PRIMARY KEY REFERENCES role_profile(id),
    world_name TEXT NOT NULL DEFAULT '',
    era_mode INTEGER CHECK (era_mode BETWEEN 0 AND 3),
    background TEXT NOT NULL DEFAULT '',
    tone TEXT NOT NULL DEFAULT '',
    rules TEXT NOT NULL DEFAULT '',
    scenes TEXT NOT NULL DEFAULT '',
    relationships TEXT NOT NULL DEFAULT '',
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE user_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    preferred_name TEXT NOT NULL DEFAULT '',
    bio TEXT NOT NULL DEFAULT '',
    relationship TEXT NOT NULL DEFAULT '',
    communication TEXT NOT NULL DEFAULT '',
    topics TEXT NOT NULL DEFAULT '',
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE main_conversation (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    conversation_id TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    role_id INTEGER NOT NULL REFERENCES role_profile(id)
) STRICT;

CREATE TABLE message (
    id INTEGER PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES main_conversation(id),
    turn_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    speaker TEXT NOT NULL CHECK (speaker IN ('user', 'assistant')),
    source TEXT NOT NULL DEFAULT 'chat',
    text TEXT NOT NULL,
    utc_ms INTEGER NOT NULL,
    status TEXT NOT NULL,
    recall_eligibility TEXT NOT NULL DEFAULT 'excluded',
    UNIQUE (conversation_id, seq)
) STRICT;

CREATE TABLE local_setup (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1))
) STRICT;

CREATE TABLE role_state (
    role_id INTEGER PRIMARY KEY REFERENCES role_profile(id),
    mood INTEGER NOT NULL,
    energy INTEGER NOT NULL,
    satiety INTEGER NOT NULL,
    resting INTEGER NOT NULL DEFAULT 0 CHECK (resting IN (0, 1)),
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1)),
    last_utc_ms INTEGER NOT NULL,
    rule_version INTEGER NOT NULL DEFAULT 1,
    last_change TEXT NOT NULL DEFAULT 'initialized'
) STRICT;

CREATE TABLE care_event (
    event_id TEXT PRIMARY KEY,
    role_id INTEGER NOT NULL REFERENCES role_profile(id),
    action TEXT NOT NULL,
    utc_ms INTEGER NOT NULL
) STRICT;

PRAGMA user_version = 1;
