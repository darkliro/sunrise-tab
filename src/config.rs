use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{BossBarColor, BossBarStyle, PlayerId, PlayerSnapshot, RenderType, TabError};

pub const DEFAULT_GROUP: &str = "_DEFAULT_";

pub type PropertyMap = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ToggleConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HeaderFooterDesign {
    #[serde(alias = "display-condition")]
    pub display_condition: Option<String>,
    pub header: Vec<String>,
    pub footer: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeaderFooterConfig {
    pub enabled: bool,
    pub header: Vec<String>,
    pub footer: Vec<String>,
    #[serde(alias = "disable-condition")]
    pub disable_condition: Option<String>,
    #[serde(alias = "per-world")]
    pub per_world: BTreeMap<String, HeaderFooterDesign>,
    #[serde(alias = "per-server")]
    pub per_server: BTreeMap<String, HeaderFooterDesign>,
    pub designs: BTreeMap<String, HeaderFooterDesign>,
}

impl Default for HeaderFooterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            header: Vec::new(),
            footer: Vec::new(),
            disable_condition: None,
            per_world: BTreeMap::new(),
            per_server: BTreeMap::new(),
            designs: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TablistNameFormattingConfig {
    pub enabled: bool,
    #[serde(alias = "anti-override")]
    pub anti_override: bool,
    #[serde(alias = "disable-condition")]
    pub disable_condition: Option<String>,
}

impl Default for TablistNameFormattingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            anti_override: true,
            disable_condition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreboardTeamsConfig {
    pub enabled: bool,
    #[serde(alias = "enable-collision")]
    pub enable_collision: bool,
    #[serde(alias = "invisible-nametags")]
    pub invisible_nametags: bool,
    #[serde(alias = "anti-override")]
    pub anti_override: bool,
    #[serde(alias = "sorting-types")]
    pub sorting_types: Vec<String>,
    #[serde(alias = "case-sensitive-sorting")]
    pub case_sensitive_sorting: bool,
    #[serde(alias = "can-see-friendly-invisibles")]
    pub can_see_friendly_invisibles: bool,
    #[serde(alias = "disable-condition")]
    pub disable_condition: Option<String>,
}

impl Default for ScoreboardTeamsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            enable_collision: true,
            invisible_nametags: false,
            anti_override: true,
            sorting_types: vec!["GROUPS:owner,admin,mod,helper,builder,vip,default".to_string()],
            case_sensitive_sorting: true,
            can_see_friendly_invisibles: false,
            disable_condition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerlistObjectiveConfig {
    pub enabled: bool,
    pub value: String,
    pub title: String,
    #[serde(alias = "render-type")]
    pub render_type: RenderType,
    #[serde(alias = "fancy-value")]
    pub fancy_value: Option<String>,
    #[serde(alias = "disable-condition")]
    pub disable_condition: Option<String>,
}

impl Default for PlayerlistObjectiveConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            value: "%ping%".to_string(),
            title: "TAB".to_string(),
            render_type: RenderType::Integer,
            fancy_value: None,
            disable_condition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BelownameObjectiveConfig {
    pub enabled: bool,
    pub value: String,
    pub title: String,
    #[serde(alias = "fancy-value")]
    pub fancy_value: Option<String>,
    #[serde(alias = "fancy-value-default")]
    pub fancy_value_default: Option<String>,
    #[serde(alias = "disable-condition")]
    pub disable_condition: Option<String>,
}

impl Default for BelownameObjectiveConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            value: "%health%".to_string(),
            title: "&cHealth".to_string(),
            fancy_value: None,
            fancy_value_default: None,
            disable_condition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BossBarDefinition {
    pub style: BossBarStyle,
    pub color: BossBarColor,
    pub progress: String,
    pub text: String,
    #[serde(alias = "announcement-bar")]
    pub announcement_bar: bool,
    #[serde(alias = "display-condition")]
    pub display_condition: Option<String>,
}

impl Default for BossBarDefinition {
    fn default() -> Self {
        Self {
            style: BossBarStyle::Progress,
            color: BossBarColor::White,
            progress: "100".to_string(),
            text: String::new(),
            announcement_bar: false,
            display_condition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BossBarConfig {
    pub enabled: bool,
    #[serde(alias = "toggle-command")]
    pub toggle_command: String,
    #[serde(alias = "remember-toggle-choice")]
    pub remember_toggle_choice: bool,
    #[serde(alias = "hidden-by-default")]
    pub hidden_by_default: bool,
    pub bars: BTreeMap<String, BossBarDefinition>,
}

impl Default for BossBarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            toggle_command: "/bossbar".to_string(),
            remember_toggle_choice: false,
            hidden_by_default: false,
            bars: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreboardDefinition {
    pub title: String,
    pub lines: Vec<String>,
    #[serde(alias = "display-condition")]
    pub display_condition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreboardConfig {
    pub enabled: bool,
    #[serde(alias = "toggle-command")]
    pub toggle_command: String,
    #[serde(alias = "remember-toggle-choice")]
    pub remember_toggle_choice: bool,
    #[serde(alias = "hidden-by-default")]
    pub hidden_by_default: bool,
    #[serde(alias = "use-numbers")]
    pub use_numbers: bool,
    #[serde(alias = "static-number")]
    pub static_number: i32,
    #[serde(alias = "delay-on-join-milliseconds")]
    pub delay_on_join_ms: u64,
    pub scoreboards: BTreeMap<String, ScoreboardDefinition>,
}

impl Default for ScoreboardConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            toggle_command: "/sb".to_string(),
            remember_toggle_choice: false,
            hidden_by_default: false,
            use_numbers: true,
            static_number: 0,
            delay_on_join_ms: 0,
            scoreboards: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LayoutDirection {
    #[default]
    Columns,
    Rows,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutGroupDefinition {
    pub condition: Option<String>,
    pub slots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutDefinition {
    pub condition: Option<String>,
    #[serde(alias = "fixed-slots")]
    pub fixed_slots: Vec<String>,
    pub groups: BTreeMap<String, LayoutGroupDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutConfig {
    pub enabled: bool,
    pub direction: LayoutDirection,
    #[serde(alias = "default-skin")]
    pub default_skin: String,
    #[serde(alias = "enable-remaining-players-text")]
    pub enable_remaining_players_text: bool,
    #[serde(alias = "remaining-players-text")]
    pub remaining_players_text: String,
    #[serde(alias = "empty-slot-ping-value")]
    pub empty_slot_ping_value: i32,
    pub layouts: BTreeMap<String, LayoutDefinition>,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            direction: LayoutDirection::Columns,
            default_skin: "mineskin:1753261242".to_string(),
            enable_remaining_players_text: true,
            remaining_players_text: "... and %s more".to_string(),
            empty_slot_ping_value: 1000,
            layouts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PingSpoofConfig {
    pub enabled: bool,
    pub value: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PerWorldPlayerlistConfig {
    pub enabled: bool,
    #[serde(alias = "allow-bypass-permission")]
    pub allow_bypass_permission: bool,
    #[serde(alias = "ignore-effect-in-worlds")]
    pub ignore_effect_in_worlds: Vec<String>,
    #[serde(alias = "shared-playerlist-world-groups")]
    pub shared_playerlist_world_groups: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaceholdersConfig {
    #[serde(alias = "date-format")]
    pub date_format: String,
    #[serde(alias = "time-format")]
    pub time_format: String,
    #[serde(alias = "time-offset")]
    pub time_offset: i32,
    #[serde(alias = "register-tab-expansion")]
    pub register_tab_expansion: bool,
    #[serde(alias = "refresh-intervals")]
    pub refresh_intervals: BTreeMap<String, u64>,
    #[serde(alias = "default-refresh-interval-ms")]
    pub default_refresh_interval_ms: u64,
}

impl Default for PlaceholdersConfig {
    fn default() -> Self {
        Self {
            date_format: "dd.MM.yyyy".to_string(),
            time_format: "[HH:mm:ss / h:mm a]".to_string(),
            time_offset: 0,
            register_tab_expansion: false,
            refresh_intervals: BTreeMap::new(),
            default_refresh_interval_ms: 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConditionDefinition {
    pub conditions: Vec<String>,
    pub yes: String,
    pub no: String,
}

impl Default for ConditionDefinition {
    fn default() -> Self {
        Self {
            conditions: Vec::new(),
            yes: "true".to_string(),
            no: "false".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComponentsConfig {
    #[serde(alias = "minimessage-support")]
    pub minimessage_support: bool,
    #[serde(alias = "disable-shadow-for-heads")]
    pub disable_shadow_for_heads: bool,
}

impl Default for ComponentsConfig {
    fn default() -> Self {
        Self {
            minimessage_support: true,
            disable_shadow_for_heads: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabConfig {
    #[serde(alias = "header-footer")]
    pub header_footer: HeaderFooterConfig,
    #[serde(alias = "tablist-name-formatting")]
    pub tablist_name_formatting: TablistNameFormattingConfig,
    #[serde(alias = "scoreboard-teams")]
    pub scoreboard_teams: ScoreboardTeamsConfig,
    #[serde(alias = "playerlist-objective")]
    pub playerlist_objective: PlayerlistObjectiveConfig,
    #[serde(alias = "belowname-objective")]
    pub belowname_objective: BelownameObjectiveConfig,
    #[serde(alias = "prevent-spectator-effect")]
    pub prevent_spectator_effect: ToggleConfig,
    pub bossbar: BossBarConfig,
    pub scoreboard: ScoreboardConfig,
    pub layout: LayoutConfig,
    #[serde(alias = "ping-spoof")]
    pub ping_spoof: PingSpoofConfig,
    #[serde(alias = "per-world-playerlist")]
    pub per_world_playerlist: PerWorldPlayerlistConfig,
    pub placeholders: PlaceholdersConfig,
    #[serde(alias = "placeholder-output-replacements")]
    pub placeholder_output_replacements: BTreeMap<String, BTreeMap<String, String>>,
    pub conditions: BTreeMap<String, ConditionDefinition>,
    #[serde(alias = "assign-groups-by-permissions")]
    pub assign_groups_by_permissions: bool,
    #[serde(alias = "primary-group-finding-list")]
    pub primary_group_finding_list: Vec<String>,
    pub components: ComponentsConfig,
    pub debug: bool,
}

impl Default for TabConfig {
    fn default() -> Self {
        Self {
            header_footer: HeaderFooterConfig::default(),
            tablist_name_formatting: TablistNameFormattingConfig::default(),
            scoreboard_teams: ScoreboardTeamsConfig::default(),
            playerlist_objective: PlayerlistObjectiveConfig::default(),
            belowname_objective: BelownameObjectiveConfig::default(),
            prevent_spectator_effect: ToggleConfig::default(),
            bossbar: BossBarConfig::default(),
            scoreboard: ScoreboardConfig::default(),
            layout: LayoutConfig::default(),
            ping_spoof: PingSpoofConfig::default(),
            per_world_playerlist: PerWorldPlayerlistConfig::default(),
            placeholders: PlaceholdersConfig::default(),
            placeholder_output_replacements: BTreeMap::new(),
            conditions: BTreeMap::new(),
            assign_groups_by_permissions: false,
            primary_group_finding_list: vec![
                "Owner".to_string(),
                "Admin".to_string(),
                "Mod".to_string(),
                "Helper".to_string(),
                "default".to_string(),
            ],
            components: ComponentsConfig::default(),
            debug: false,
        }
    }
}

impl TabConfig {
    pub fn from_toml(input: &str) -> Result<Self, TabError> {
        let cfg: Self = toml::from_str(input).map_err(|e| TabError::Config(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), TabError> {
        if self.placeholders.default_refresh_interval_ms == 0 {
            return Err(TabError::Config(
                "placeholders.default_refresh_interval_ms must be > 0".to_string(),
            ));
        }
        for (key, interval) in &self.placeholders.refresh_intervals {
            if *interval == 0 {
                return Err(TabError::Config(format!(
                    "placeholders.refresh_intervals[{key}] must be > 0"
                )));
            }
        }
        if self.ping_spoof.enabled && self.ping_spoof.value < 0 {
            return Err(TabError::Config(
                "ping_spoof.value must be >= 0".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupsConfig {
    #[serde(alias = "per-world")]
    pub per_world: BTreeMap<String, BTreeMap<String, PropertyMap>>,
    #[serde(flatten)]
    pub groups: BTreeMap<String, PropertyMap>,
}

impl GroupsConfig {
    pub fn from_toml(input: &str) -> Result<Self, TabError> {
        toml::from_str(input).map_err(|e| TabError::Config(e.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsersConfig {
    #[serde(alias = "per-world")]
    pub per_world: BTreeMap<String, BTreeMap<String, PropertyMap>>,
    #[serde(flatten)]
    pub users: BTreeMap<String, PropertyMap>,
}

impl UsersConfig {
    pub fn from_toml(input: &str) -> Result<Self, TabError> {
        toml::from_str(input).map_err(|e| TabError::Config(e.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationDefinition {
    #[serde(alias = "change-interval")]
    pub change_interval_ms: u64,
    pub texts: Vec<String>,
}

impl Default for AnimationDefinition {
    fn default() -> Self {
        Self {
            change_interval_ms: 500,
            texts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationsConfig {
    #[serde(flatten)]
    pub animations: BTreeMap<String, AnimationDefinition>,
}

impl AnimationsConfig {
    pub fn from_toml(input: &str) -> Result<Self, TabError> {
        let cfg: Self = toml::from_str(input).map_err(|e| TabError::Config(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), TabError> {
        for (name, anim) in &self.animations {
            if anim.change_interval_ms == 0 {
                return Err(TabError::Config(format!(
                    "animation '{name}' change_interval_ms must be > 0"
                )));
            }
            if anim.texts.is_empty() {
                return Err(TabError::Config(format!(
                    "animation '{name}' must define at least one text frame"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PropertyTier {
    UserWorldUuid,
    UserWorldName,
    UserUuid,
    UserName,
    GroupWorld,
    Group,
    DefaultWorld,
    Default,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedProperty<'a> {
    pub value: &'a str,
    pub tier: PropertyTier,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DirtyTarget {
    All,
    World(String),
    Group {
        group: String,
        world: Option<String>,
    },
    User {
        user_key: String,
        world: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabConfigBundle {
    pub config: TabConfig,
    pub groups: GroupsConfig,
    pub users: UsersConfig,
    pub animations: AnimationsConfig,
    dirty_version: u64,
    dirty_targets: BTreeSet<DirtyTarget>,
}

impl TabConfigBundle {
    pub fn from_toml(
        config_toml: &str,
        groups_toml: &str,
        users_toml: &str,
        animations_toml: &str,
    ) -> Result<Self, TabError> {
        let config = TabConfig::from_toml(config_toml)?;
        let groups = GroupsConfig::from_toml(groups_toml)?;
        let users = UsersConfig::from_toml(users_toml)?;
        let animations = AnimationsConfig::from_toml(animations_toml)?;
        Ok(Self::from_parts(config, groups, users, animations))
    }

    /// Builds a bundle from already-parsed sections without re-parsing TOML.
    pub fn from_parts(
        config: TabConfig,
        groups: GroupsConfig,
        users: UsersConfig,
        animations: AnimationsConfig,
    ) -> Self {
        Self {
            config,
            groups,
            users,
            animations,
            dirty_version: 0,
            dirty_targets: BTreeSet::new(),
        }
    }

    pub fn validate(&self) -> Result<(), TabError> {
        self.config.validate()?;
        self.animations.validate()?;
        Ok(())
    }

    pub fn resolve_property(&self, player: &PlayerSnapshot, property: &str) -> Option<&str> {
        self.resolve_property_with_tier(player, property)
            .map(|r| r.value)
    }

    pub fn resolve_property_with_tier(
        &self,
        player: &PlayerSnapshot,
        property: &str,
    ) -> Option<ResolvedProperty<'_>> {
        let uuid = player.id.to_string();

        if let Some(world_users) = self.users.per_world.get(&player.world) {
            if let Some(val) = lookup_prop(world_users, &uuid, property) {
                return Some(ResolvedProperty {
                    value: val,
                    tier: PropertyTier::UserWorldUuid,
                });
            }
            if let Some(val) = lookup_prop(world_users, &player.name, property) {
                return Some(ResolvedProperty {
                    value: val,
                    tier: PropertyTier::UserWorldName,
                });
            }
        }

        if let Some(val) = lookup_prop(&self.users.users, &uuid, property) {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::UserUuid,
            });
        }
        if let Some(val) = lookup_prop(&self.users.users, &player.name, property) {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::UserName,
            });
        }

        if let Some(world_groups) = self.groups.per_world.get(&player.world)
            && let Some(val) = lookup_prop(world_groups, &player.primary_group, property)
        {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::GroupWorld,
            });
        }

        if let Some(val) = lookup_prop(&self.groups.groups, &player.primary_group, property) {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::Group,
            });
        }

        if let Some(world_groups) = self.groups.per_world.get(&player.world)
            && let Some(val) = lookup_prop(world_groups, DEFAULT_GROUP, property)
        {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::DefaultWorld,
            });
        }

        if let Some(val) = lookup_prop(&self.groups.groups, DEFAULT_GROUP, property) {
            return Some(ResolvedProperty {
                value: val,
                tier: PropertyTier::Default,
            });
        }

        None
    }

    pub fn set_group_property(
        &mut self,
        group: &str,
        world: Option<&str>,
        property: &str,
        value: impl Into<String>,
    ) {
        let map = match world {
            Some(w) => self
                .groups
                .per_world
                .entry(w.to_string())
                .or_default()
                .entry(group.to_string())
                .or_default(),
            None => self.groups.groups.entry(group.to_string()).or_default(),
        };
        map.insert(property.to_string(), value.into());
        self.mark_group_dirty(group, world);
    }

    pub fn clear_group_property(
        &mut self,
        group: &str,
        world: Option<&str>,
        property: &str,
    ) -> bool {
        let removed = match world {
            Some(w) => self
                .groups
                .per_world
                .get_mut(w)
                .and_then(|groups| groups.get_mut(group))
                .and_then(|props| props.remove(property))
                .is_some(),
            None => self
                .groups
                .groups
                .get_mut(group)
                .and_then(|props| props.remove(property))
                .is_some(),
        };
        if removed {
            self.mark_group_dirty(group, world);
        }
        removed
    }

    pub fn set_user_property(
        &mut self,
        user_key: &str,
        world: Option<&str>,
        property: &str,
        value: impl Into<String>,
    ) {
        let map = match world {
            Some(w) => self
                .users
                .per_world
                .entry(w.to_string())
                .or_default()
                .entry(user_key.to_string())
                .or_default(),
            None => self.users.users.entry(user_key.to_string()).or_default(),
        };
        map.insert(property.to_string(), value.into());
        self.dirty_version += 1;
        self.dirty_targets.insert(DirtyTarget::User {
            user_key: user_key.to_string(),
            world: world.map(str::to_string),
        });
    }

    pub fn clear_user_property(
        &mut self,
        user_key: &str,
        world: Option<&str>,
        property: &str,
    ) -> bool {
        let removed = match world {
            Some(w) => self
                .users
                .per_world
                .get_mut(w)
                .and_then(|users| users.get_mut(user_key))
                .and_then(|props| props.remove(property))
                .is_some(),
            None => self
                .users
                .users
                .get_mut(user_key)
                .and_then(|props| props.remove(property))
                .is_some(),
        };
        if removed {
            self.dirty_version += 1;
            self.dirty_targets.insert(DirtyTarget::User {
                user_key: user_key.to_string(),
                world: world.map(str::to_string),
            });
        }
        removed
    }

    pub fn dirty_version(&self) -> u64 {
        self.dirty_version
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty_targets.is_empty()
    }

    pub fn take_dirty_targets(&mut self) -> Vec<DirtyTarget> {
        std::mem::take(&mut self.dirty_targets)
            .into_iter()
            .collect()
    }

    pub fn is_player_affected(player: &PlayerSnapshot, target: &DirtyTarget) -> bool {
        match target {
            DirtyTarget::All => true,
            DirtyTarget::World(w) => player.world == *w,
            DirtyTarget::Group { group, world } => {
                let world_matches = world.as_deref().is_none_or(|w| player.world == w);
                world_matches && (group == DEFAULT_GROUP || player.primary_group == *group)
            }
            DirtyTarget::User { user_key, world } => {
                let world_matches = world.as_deref().is_none_or(|w| player.world == w);
                world_matches && (player.name == *user_key || player.id.to_string() == *user_key)
            }
        }
    }

    pub fn affected_players(&self, players: &[PlayerSnapshot]) -> Vec<PlayerId> {
        players
            .iter()
            .filter(|p| {
                self.dirty_targets
                    .iter()
                    .any(|t| Self::is_player_affected(p, t))
            })
            .map(|p| p.id)
            .collect()
    }

    fn mark_group_dirty(&mut self, group: &str, world: Option<&str>) {
        self.dirty_version += 1;
        if group == DEFAULT_GROUP {
            match world {
                Some(w) => {
                    self.dirty_targets.insert(DirtyTarget::World(w.to_string()));
                }
                None => {
                    self.dirty_targets.insert(DirtyTarget::All);
                }
            }
        } else {
            self.dirty_targets.insert(DirtyTarget::Group {
                group: group.to_string(),
                world: world.map(str::to_string),
            });
        }
    }
}

fn lookup_prop<'a>(
    table: &'a BTreeMap<String, PropertyMap>,
    entity: &str,
    property: &str,
) -> Option<&'a str> {
    table
        .get(entity)
        .and_then(|props| props.get(property))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_player(id: u128, name: &str, world: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "survival".to_string(),
            primary_group: group.to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 25,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    #[test]
    fn loads_defaults_from_empty_toml() {
        let bundle = TabConfigBundle::from_toml("", "", "", "").expect("empty configs load");
        assert!(bundle.config.header_footer.enabled);
        assert!(bundle.config.tablist_name_formatting.enabled);
        assert!(bundle.config.scoreboard_teams.enabled);
        assert!(!bundle.config.bossbar.enabled);
        assert!(!bundle.config.scoreboard.enabled);
        assert!(!bundle.config.layout.enabled);
        assert_eq!(bundle.config.placeholders.default_refresh_interval_ms, 500);
        assert!(!bundle.is_dirty());
    }

    #[test]
    fn deserializes_full_config_and_yaml_style_aliases() {
        let config_toml = r#"
debug = true
assign-groups-by-permissions = true
primary-group-finding-list = ["owner", "admin", "default"]

[header-footer]
enabled = true
header = ["&6Welcome", "&7Line 2"]
footer = ["&aOnline: %online%"]

[scoreboard-teams]
enabled = true
enable-collision = false
sorting-types = ["GROUPS:owner,admin,default", "PLACEHOLDER_A_TO_Z:%player%"]

[bossbar]
enabled = true
toggle-command = "/bar"
hidden-by-default = true

[bossbar.bars.welcome]
style = "Notched10"
color = "Blue"
progress = "75"
text = "&bHello"

[scoreboard]
enabled = true
toggle-command = "/sb"
use-numbers = false

[scoreboard.scoreboards.main]
title = "&eMain"
lines = ["&7Line 1", "&7Line 2"]

[placeholders]
default-refresh-interval-ms = 250
[placeholders.refresh-intervals]
"%ping%" = 1000

[conditions.is_vip]
conditions = ["%group%=vip"]
yes = "&6VIP"
no = ""
"#;

        let animations_toml = r#"
[logo]
change-interval = 200
texts = ["&aS", "&bU", "&cN"]
"#;

        let bundle =
            TabConfigBundle::from_toml(config_toml, "", "", animations_toml).expect("valid config");
        assert!(bundle.config.debug);
        assert!(bundle.config.assign_groups_by_permissions);
        assert_eq!(bundle.config.header_footer.header.len(), 2);
        assert!(!bundle.config.scoreboard_teams.enable_collision);
        assert!(bundle.config.bossbar.enabled);
        assert_eq!(
            bundle.config.bossbar.bars["welcome"].color,
            BossBarColor::Blue
        );
        assert_eq!(
            bundle.config.bossbar.bars["welcome"].style,
            BossBarStyle::Notched10
        );
        assert!(bundle.config.scoreboard.enabled);
        assert_eq!(bundle.config.scoreboard.scoreboards["main"].lines.len(), 2);
        assert_eq!(bundle.config.placeholders.refresh_intervals["%ping%"], 1000);
        assert_eq!(bundle.config.conditions["is_vip"].yes, "&6VIP");
        assert_eq!(bundle.animations.animations["logo"].change_interval_ms, 200);
        assert_eq!(bundle.animations.animations["logo"].texts.len(), 3);
    }

    #[test]
    fn validates_invalid_intervals_and_animations() {
        let bad_cfg = "[placeholders]\ndefault_refresh_interval_ms = 0\n";
        assert!(matches!(
            TabConfig::from_toml(bad_cfg),
            Err(TabError::Config(_))
        ));

        let bad_ping = "[ping_spoof]\nenabled = true\nvalue = -5\n";
        assert!(matches!(
            TabConfig::from_toml(bad_ping),
            Err(TabError::Config(_))
        ));

        let bad_anim_interval = "[a]\nchange_interval_ms = 0\ntexts = [\"x\"]\n";
        assert!(matches!(
            AnimationsConfig::from_toml(bad_anim_interval),
            Err(TabError::Config(_))
        ));

        let bad_anim_empty = "[a]\nchange_interval_ms = 100\ntexts = []\n";
        assert!(matches!(
            AnimationsConfig::from_toml(bad_anim_empty),
            Err(TabError::Config(_))
        ));
    }

    #[test]
    fn resolves_six_tier_property_precedence() {
        let player = sample_player(1, "Alice", "world_nether", "admin");
        let uuid = player.id.to_string();

        let groups_toml = r#"
[_DEFAULT_]
tabprefix = "tier6_default"

[admin]
tabprefix = "tier4_group"

[per-world.world_nether._DEFAULT_]
tabprefix = "tier5_default_world"

[per-world.world_nether.admin]
tabprefix = "tier3_group_world"
"#;

        let users_toml = format!(
            r#"
[Alice]
tabprefix = "tier2_user_name"

["{uuid}"]
tabprefix = "tier2_user_uuid"

[per-world.world_nether.Alice]
tabprefix = "tier1_user_world_name"

[per-world.world_nether."{uuid}"]
tabprefix = "tier1_user_world_uuid"
"#
        );

        let mut bundle = TabConfigBundle::from_toml("", groups_toml, &users_toml, "")
            .expect("precedence config loads");

        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier1_user_world_uuid");
        assert_eq!(r.tier, PropertyTier::UserWorldUuid);

        bundle.clear_user_property(&uuid, Some("world_nether"), "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier1_user_world_name");
        assert_eq!(r.tier, PropertyTier::UserWorldName);

        bundle.clear_user_property("Alice", Some("world_nether"), "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier2_user_uuid");
        assert_eq!(r.tier, PropertyTier::UserUuid);

        bundle.clear_user_property(&uuid, None, "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier2_user_name");
        assert_eq!(r.tier, PropertyTier::UserName);

        bundle.clear_user_property("Alice", None, "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier3_group_world");
        assert_eq!(r.tier, PropertyTier::GroupWorld);

        bundle.clear_group_property("admin", Some("world_nether"), "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier4_group");
        assert_eq!(r.tier, PropertyTier::Group);

        bundle.clear_group_property("admin", None, "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier5_default_world");
        assert_eq!(r.tier, PropertyTier::DefaultWorld);

        bundle.clear_group_property(DEFAULT_GROUP, Some("world_nether"), "tabprefix");
        let r = bundle
            .resolve_property_with_tier(&player, "tabprefix")
            .unwrap();
        assert_eq!(r.value, "tier6_default");
        assert_eq!(r.tier, PropertyTier::Default);

        bundle.clear_group_property(DEFAULT_GROUP, None, "tabprefix");
        assert_eq!(bundle.resolve_property(&player, "tabprefix"), None);
    }

    #[test]
    fn runtime_mutation_tracks_dirty_targets_and_affected_players() {
        let mut bundle = TabConfigBundle::default();
        let alice = sample_player(1, "Alice", "world", "admin");
        let bob = sample_player(2, "Bob", "world_nether", "vip");
        let carol = sample_player(3, "Carol", "world", "vip");
        let players = vec![alice.clone(), bob.clone(), carol.clone()];

        bundle.set_group_property("admin", None, "tabprefix", "&c[Admin] ");
        assert_eq!(bundle.dirty_version(), 1);
        assert_eq!(bundle.affected_players(&players), vec![alice.id]);
        assert_eq!(
            bundle.resolve_property(&alice, "tabprefix"),
            Some("&c[Admin] ")
        );
        assert_eq!(bundle.take_dirty_targets().len(), 1);
        assert!(!bundle.is_dirty());

        bundle.set_user_property("Bob", Some("world_nether"), "tabsuffix", " &e*");
        assert_eq!(bundle.dirty_version(), 2);
        assert_eq!(bundle.affected_players(&players), vec![bob.id]);
        assert!(!bundle.clear_user_property("Bob", Some("world"), "tabsuffix"));
        assert_eq!(bundle.dirty_version(), 2);
        bundle.take_dirty_targets();

        bundle.set_group_property(DEFAULT_GROUP, Some("world"), "tagprefix", "&7");
        assert_eq!(bundle.affected_players(&players), vec![alice.id, carol.id]);
        bundle.take_dirty_targets();

        bundle.set_group_property(DEFAULT_GROUP, None, "tagprefix", "&f");
        assert_eq!(
            bundle.affected_players(&players),
            vec![alice.id, bob.id, carol.id]
        );
    }
}
