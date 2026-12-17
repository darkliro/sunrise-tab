#![forbid(unsafe_code)]

//! `sunrise-tab`: Transport-agnostic NEZNAMY/TAB-parity engine for Sunrise servers.
//!
//! Shared domain types live here so wave workers can implement feature modules in parallel
//! without modifying `src/lib.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

pub mod animation;
pub mod bossbar;
pub mod commands;
pub mod config;
pub mod engine;
pub mod format;
pub mod header_footer;
pub mod layout;
pub mod nametag;
pub mod objectives;
pub mod placeholder;
pub mod playerlist;
pub mod scoreboard;
pub mod sdk_plugin;
pub mod sorting;
pub mod vault_bridge;

pub use sdk_plugin::{TabPlugin, TabService};

/// Stable 128-bit player identifier (matches Minecraft UUID).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PlayerId(pub u128);

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            (self.0 >> 96) as u32,
            ((self.0 >> 80) & 0xffff) as u16,
            ((self.0 >> 64) & 0xffff) as u16,
            ((self.0 >> 48) & 0xffff) as u16,
            self.0 & 0xffff_ffff_ffff
        )
    }
}

/// Snapshot of a connected player used by placeholders, sorting, and feature managers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub id: PlayerId,
    pub name: String,
    pub world: String,
    pub server: String,
    pub primary_group: String,
    pub permissions: BTreeSet<String>,
    pub ping_ms: i32,
    pub gamemode: u8,
    pub health: i32,
    pub vanished: bool,
    pub bedrock: bool,
    pub protocol_version: i32,
    pub version_name: String,
}

/// Snapshot of server-wide metrics used by universal placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSnapshot {
    pub timestamp_ms: u64,
    pub memory_used_mb: u64,
    pub memory_max_mb: u64,
    pub tps_x100: u32,
    pub custom_vars: BTreeMap<String, String>,
}

impl Default for ServerSnapshot {
    fn default() -> Self {
        Self {
            timestamp_ms: 0,
            memory_used_mb: 0,
            memory_max_mb: 0,
            tps_x100: 2000,
            custom_vars: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CollisionRule {
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NameTagVisibility {
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RenderType {
    Integer,
    Hearts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BossBarColor {
    Pink,
    Blue,
    Red,
    Green,
    Yellow,
    Purple,
    White,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BossBarStyle {
    Progress,
    Notched6,
    Notched10,
    Notched12,
    Notched20,
}

/// Outbound protocol-agnostic packet/action emitted to a specific viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TabPacket {
    SetHeaderFooter {
        viewer: PlayerId,
        header: String,
        footer: String,
    },
    UpdateTabDisplayName {
        viewer: PlayerId,
        target: PlayerId,
        display_name: String,
    },
    UpdateTabLatency {
        viewer: PlayerId,
        target: PlayerId,
        ping_ms: i32,
    },
    SetTabVisibility {
        viewer: PlayerId,
        target: PlayerId,
        visible: bool,
    },
    Team {
        viewer: PlayerId,
        action: TeamAction,
    },
    Scoreboard {
        viewer: PlayerId,
        action: ScoreboardAction,
    },
    BossBar {
        viewer: PlayerId,
        action: BossBarAction,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeamAction {
    Create {
        name: String,
        prefix: String,
        suffix: String,
        color_code: Option<char>,
        collision: CollisionRule,
        visibility: NameTagVisibility,
        friendly_invisibles: bool,
        entities: Vec<String>,
    },
    Update {
        name: String,
        prefix: String,
        suffix: String,
        color_code: Option<char>,
        collision: CollisionRule,
        visibility: NameTagVisibility,
        friendly_invisibles: bool,
    },
    Remove {
        name: String,
    },
    AddEntities {
        name: String,
        entities: Vec<String>,
    },
    RemoveEntities {
        name: String,
        entities: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScoreboardAction {
    CreateObjective {
        name: String,
        title: String,
        render_type: RenderType,
    },
    UpdateObjective {
        name: String,
        title: String,
        render_type: RenderType,
    },
    RemoveObjective {
        name: String,
    },
    DisplaySidebar {
        objective: Option<String>,
    },
    DisplayPlayerList {
        objective: Option<String>,
    },
    DisplayBelowName {
        objective: Option<String>,
    },
    SetScore {
        objective: String,
        holder: String,
        score: i32,
        display_name: Option<String>,
        number_format: Option<String>,
    },
    ResetScore {
        objective: String,
        holder: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BossBarAction {
    Add {
        id: String,
        title: String,
        progress: f32,
        color: BossBarColor,
        style: BossBarStyle,
    },
    Remove {
        id: String,
    },
    UpdateTitle {
        id: String,
        title: String,
    },
    UpdateProgress {
        id: String,
        progress: f32,
    },
    UpdateStyle {
        id: String,
        color: BossBarColor,
        style: BossBarStyle,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabError {
    Config(String),
    UnknownPlayer(PlayerId),
    UnknownResource(String),
    PermissionDenied(String),
    InvalidCommand(String),
}

impl fmt::Display for TabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "config error: {msg}"),
            Self::UnknownPlayer(id) => write!(f, "unknown player: {id}"),
            Self::UnknownResource(name) => write!(f, "unknown resource: {name}"),
            Self::PermissionDenied(perm) => write!(f, "permission denied: {perm}"),
            Self::InvalidCommand(msg) => write!(f, "invalid command: {msg}"),
        }
    }
}

impl std::error::Error for TabError {}
