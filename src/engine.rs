//! Top-level `TabEngine` orchestrating configuration, placeholders, animations, and every
//! feature manager into deterministic per-viewer packet batches.

use std::collections::{BTreeMap, BTreeSet};

use crate::animation::AnimationEngine;
use crate::bossbar::BossBarManager;
use crate::commands::{
    self, BossBarSubcommand, CommandSender, NameTagMode, ParsedCommand, ScoreboardSubcommand,
};
use crate::config::TabConfigBundle;
use crate::format::format_text;
use crate::header_footer::HeaderFooterManager;
use crate::layout::LayoutManager;
use crate::nametag::NametagManager;
use crate::objectives::ObjectivesManager;
use crate::placeholder::{
    ConditionDefinition, ConditionType, OutputReplacementPattern, PlaceholderContext,
    PlaceholderRefreshScheduler, PlaceholderRegistry, TimeFormatConfig,
};
use crate::playerlist::PlayerListManager;
use crate::scoreboard::ScoreboardManager;
use crate::sorting::SortingEngine;
use crate::{
    BossBarAction, CollisionRule, PlayerId, PlayerSnapshot, ServerSnapshot, TabError, TabPacket,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandResult {
    pub messages: Vec<String>,
    pub packets: Vec<TabPacket>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScoreboardAnnouncement {
    scoreboard: String,
    expires_at_ms: u64,
}

/// Transport-agnostic orchestration engine for every `sunrise-tab` feature.
pub struct TabEngine {
    bundle: TabConfigBundle,
    server: ServerSnapshot,
    players: BTreeMap<PlayerId, PlayerSnapshot>,
    placeholders: PlaceholderRegistry,
    scheduler: PlaceholderRefreshScheduler,
    animations: AnimationEngine,
    sorting: SortingEngine,
    header_footer: HeaderFooterManager,
    playerlist: PlayerListManager,
    nametags: NametagManager,
    scoreboard: ScoreboardManager,
    bossbar: BossBarManager,
    objectives: ObjectivesManager,
    layout: LayoutManager,
    forced_bossbars: BTreeMap<PlayerId, BTreeSet<String>>,
    scoreboard_announcement: Option<ScoreboardAnnouncement>,
    dirty_players: BTreeSet<PlayerId>,
    team_names: BTreeMap<PlayerId, String>,
    dynamic_text: bool,
}

fn uses_dynamic_text(bundle: &TabConfigBundle) -> bool {
    fn dynamic(text: &str) -> bool {
        text.contains('%')
    }
    if !bundle.animations.animations.is_empty() {
        return true;
    }
    let cfg = &bundle.config;
    let hf = &cfg.header_footer;
    if hf.enabled {
        if hf.header.iter().any(|line| dynamic(line))
            || hf.footer.iter().any(|line| dynamic(line))
            || hf.disable_condition.as_deref().is_some_and(dynamic)
        {
            return true;
        }
        for design in [&hf.per_world, &hf.per_server, &hf.designs]
            .into_iter()
            .flat_map(|designs| designs.values())
        {
            if design.header.iter().any(|line| dynamic(line))
                || design.footer.iter().any(|line| dynamic(line))
                || design.display_condition.as_deref().is_some_and(dynamic)
            {
                return true;
            }
        }
    }
    if cfg
        .tablist_name_formatting
        .disable_condition
        .as_deref()
        .is_some_and(dynamic)
        || cfg
            .scoreboard_teams
            .disable_condition
            .as_deref()
            .is_some_and(dynamic)
        || cfg
            .scoreboard_teams
            .sorting_types
            .iter()
            .any(|item| dynamic(item))
    {
        return true;
    }
    for props in bundle
        .groups
        .groups
        .values()
        .chain(
            bundle
                .groups
                .per_world
                .values()
                .flat_map(|groups| groups.values()),
        )
        .chain(bundle.users.users.values())
        .chain(
            bundle
                .users
                .per_world
                .values()
                .flat_map(|users| users.values()),
        )
    {
        if props.values().any(|value| dynamic(value)) {
            return true;
        }
    }
    let pl = &cfg.playerlist_objective;
    if pl.enabled
        && (dynamic(&pl.title)
            || dynamic(&pl.value)
            || pl.fancy_value.as_deref().is_some_and(dynamic))
    {
        return true;
    }
    let bl = &cfg.belowname_objective;
    if bl.enabled
        && (dynamic(&bl.title)
            || dynamic(&bl.value)
            || bl.fancy_value.as_deref().is_some_and(dynamic)
            || bl.fancy_value_default.as_deref().is_some_and(dynamic))
    {
        return true;
    }
    if cfg.bossbar.enabled
        && cfg.bossbar.bars.values().any(|bar| {
            dynamic(&bar.text)
                || dynamic(&bar.progress)
                || bar.display_condition.as_deref().is_some_and(dynamic)
        })
    {
        return true;
    }
    if cfg.scoreboard.enabled
        && cfg.scoreboard.scoreboards.values().any(|board| {
            dynamic(&board.title)
                || board.lines.iter().any(|line| dynamic(line))
                || board.display_condition.as_deref().is_some_and(dynamic)
        })
    {
        return true;
    }
    if cfg.layout.enabled {
        if cfg.layout.layouts.values().any(|layout| {
            layout.condition.as_deref().is_some_and(dynamic)
                || layout.fixed_slots.iter().any(|slot| dynamic(slot))
                || layout.groups.values().any(|group| {
                    group.condition.as_deref().is_some_and(dynamic)
                        || group.slots.iter().any(|slot| dynamic(slot))
                })
        }) {
            return true;
        }
        if cfg
            .layout
            .remaining_players_text
            .replace("%s", "")
            .contains('%')
        {
            return true;
        }
    }
    if cfg.conditions.values().any(|condition| {
        condition.conditions.iter().any(|item| dynamic(item))
            || dynamic(&condition.yes)
            || dynamic(&condition.no)
    }) {
        return true;
    }
    cfg.placeholder_output_replacements
        .values()
        .flat_map(|map| map.values())
        .any(|value| dynamic(value))
}

impl TabEngine {
    pub fn new(bundle: TabConfigBundle) -> Result<Self, TabError> {
        bundle.validate()?;
        let animations = AnimationEngine::from_config(&bundle.animations)?;
        let sorting = SortingEngine::from_config(&bundle.config.scoreboard_teams)?;
        let scoreboard = ScoreboardManager::new(bundle.config.scoreboard.clone());
        let bossbar = BossBarManager::new(bundle.config.bossbar.clone());
        let objectives = ObjectivesManager::new(
            bundle.config.playerlist_objective.clone(),
            bundle.config.belowname_objective.clone(),
        );
        let layout = LayoutManager::new(bundle.config.layout.clone());

        let mut placeholders = PlaceholderRegistry::with_builtins();
        Self::configure_placeholders(&mut placeholders, &bundle);
        let dynamic_text = uses_dynamic_text(&bundle);

        Ok(Self {
            bundle,
            server: ServerSnapshot::default(),
            players: BTreeMap::new(),
            placeholders,
            scheduler: PlaceholderRefreshScheduler::new(),
            animations,
            sorting,
            header_footer: HeaderFooterManager::new(),
            playerlist: PlayerListManager::new(),
            nametags: NametagManager::new(),
            scoreboard,
            bossbar,
            objectives,
            layout,
            forced_bossbars: BTreeMap::new(),
            scoreboard_announcement: None,
            dirty_players: BTreeSet::new(),
            team_names: BTreeMap::new(),
            dynamic_text,
        })
    }

    pub fn from_toml(
        config: &str,
        groups: &str,
        users: &str,
        animations: &str,
    ) -> Result<Self, TabError> {
        Self::new(TabConfigBundle::from_toml(
            config, groups, users, animations,
        )?)
    }

    pub fn bundle(&self) -> &TabConfigBundle {
        &self.bundle
    }

    pub fn server(&self) -> &ServerSnapshot {
        &self.server
    }

    pub fn players(&self) -> &BTreeMap<PlayerId, PlayerSnapshot> {
        &self.players
    }

    pub fn set_server(&mut self, server: ServerSnapshot, now_ms: u64) -> Vec<TabPacket> {
        self.server = server;
        self.refresh_all(now_ms)
    }

    pub fn on_player_join(&mut self, player: PlayerSnapshot, now_ms: u64) -> Vec<TabPacket> {
        self.players.insert(player.id, player.clone());
        if self.dynamic_text {
            self.dirty_players.extend(self.players.keys().copied());
        } else {
            self.dirty_players.insert(player.id);
        }
        let mut packets = Vec::new();
        {
            let ctx = PlaceholderContext::new(&self.server, &self.players);
            packets.extend(self.scoreboard.on_player_join(
                &player,
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
            packets.extend(self.bossbar.on_player_join(
                &player,
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
        }
        packets.extend(self.refresh_dirty(now_ms));
        packets
    }

    pub fn on_player_quit(&mut self, player_id: PlayerId, now_ms: u64) -> Vec<TabPacket> {
        self.players.remove(&player_id);
        self.dirty_players.remove(&player_id);
        if self.dynamic_text {
            self.dirty_players.extend(self.players.keys().copied());
        }
        self.scheduler.remove_player(player_id);
        self.sorting.remove_player(player_id);
        self.forced_bossbars.remove(&player_id);

        let mut packets = self.objectives.remove_player(player_id);
        self.scoreboard.on_player_quit(player_id);
        self.bossbar.on_player_quit(player_id);
        self.header_footer.remove_player(player_id);
        self.playerlist.remove_player(player_id);
        self.layout.remove_player(player_id);
        packets.extend(self.nametags.remove_player(player_id));
        packets.extend(self.refresh_dirty(now_ms));
        packets
    }

    pub fn on_player_update(&mut self, player: PlayerSnapshot, now_ms: u64) -> Vec<TabPacket> {
        let id = player.id;
        self.players.insert(id, player);
        self.dirty_players.insert(id);
        self.refresh_dirty(now_ms)
    }

    /// Replaces the tracked snapshots without refreshing; the next `tick` renders them.
    pub fn sync_players(&mut self, players: Vec<PlayerSnapshot>) {
        for player in players {
            if self.players.get(&player.id) != Some(&player) {
                self.dirty_players.insert(player.id);
                self.players.insert(player.id, player);
            }
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> Vec<TabPacket> {
        let placeholder_dirty = {
            let ctx = PlaceholderContext::new(&self.server, &self.players);
            !self
                .scheduler
                .tick(now_ms, &self.placeholders, &ctx)
                .is_empty()
        };
        let animation_dirty = !self.animations.tick(now_ms).is_empty();
        if self.dynamic_text && (placeholder_dirty || animation_dirty) {
            self.dirty_players.extend(self.players.keys().copied());
        }
        let mut packets = self.expire_scoreboard_announcement(now_ms);
        packets.extend(self.refresh_dirty(now_ms));
        packets
    }

    pub fn refresh_all(&mut self, now_ms: u64) -> Vec<TabPacket> {
        self.dirty_players.extend(self.players.keys().copied());
        self.refresh_dirty(now_ms)
    }

    fn refresh_dirty(&mut self, now_ms: u64) -> Vec<TabPacket> {
        let team_names = {
            let players: Vec<&PlayerSnapshot> = self.players.values().collect();
            let ctx = PlaceholderContext::new(&self.server, &self.players);
            self.sorting
                .assign_team_names(&players, &self.placeholders, &ctx)
        };
        let mut dirty = std::mem::take(&mut self.dirty_players);
        for (id, name) in &team_names {
            if self.players.contains_key(id) && self.team_names.get(id) != Some(name) {
                dirty.insert(*id);
            }
        }
        let full = dirty.len() == self.players.len();
        self.team_names = team_names;

        let mut packets = Vec::new();
        let minimessage = self.bundle.config.components.minimessage_support;
        let players: Vec<&PlayerSnapshot> = self.players.values().collect();
        let ctx = PlaceholderContext::new(&self.server, &self.players);

        if !dirty.is_empty() {
            let dirty_players: Vec<&PlayerSnapshot> = if full {
                players.clone()
            } else {
                dirty.iter().filter_map(|id| self.players.get(id)).collect()
            };
            packets.extend(self.header_footer.tick(
                &dirty_players,
                &self.bundle.config.header_footer,
                &self.animations,
                &self.placeholders,
                &ctx,
                now_ms,
                minimessage,
            ));
        }
        if !dirty.is_empty() {
            if full {
                for viewer in &players {
                    for target in &players {
                        packets.extend(self.playerlist.sync_pair(
                            viewer,
                            target,
                            &self.bundle,
                            &self.animations,
                            &self.placeholders,
                            &ctx,
                            now_ms,
                        ));
                    }
                }
            } else {
                let mut pairs = BTreeSet::new();
                for id in &dirty {
                    if !self.players.contains_key(id) {
                        continue;
                    }
                    for other in self.players.keys() {
                        pairs.insert((*id, *other));
                        pairs.insert((*other, *id));
                    }
                }
                for (viewer_id, target_id) in &pairs {
                    let (Some(viewer), Some(target)) =
                        (self.players.get(viewer_id), self.players.get(target_id))
                    else {
                        continue;
                    };
                    packets.extend(self.playerlist.sync_pair(
                        viewer,
                        target,
                        &self.bundle,
                        &self.animations,
                        &self.placeholders,
                        &ctx,
                        now_ms,
                    ));
                }
            }
            if full {
                for viewer in &players {
                    for target in &players {
                        let Some(team_name) = self.team_names.get(&target.id) else {
                            continue;
                        };
                        packets.extend(self.nametags.sync_pair(
                            viewer,
                            target,
                            team_name,
                            &self.bundle,
                            &self.animations,
                            &self.placeholders,
                            &ctx,
                            now_ms,
                        ));
                    }
                }
            } else {
                let mut pairs = BTreeSet::new();
                for id in &dirty {
                    if !self.players.contains_key(id) {
                        continue;
                    }
                    for other in self.players.keys() {
                        pairs.insert((*id, *other));
                        pairs.insert((*other, *id));
                    }
                }
                for (viewer_id, target_id) in &pairs {
                    let (Some(viewer), Some(target)) =
                        (self.players.get(viewer_id), self.players.get(target_id))
                    else {
                        continue;
                    };
                    let Some(team_name) = self.team_names.get(target_id) else {
                        continue;
                    };
                    packets.extend(self.nametags.sync_pair(
                        viewer,
                        target,
                        team_name,
                        &self.bundle,
                        &self.animations,
                        &self.placeholders,
                        &ctx,
                        now_ms,
                    ));
                }
            }
        }

        let dirty_or_changed = full || !dirty.is_empty() || self.dynamic_text;
        if dirty_or_changed || self.bundle.config.scoreboard.enabled {
            packets.extend(self.scoreboard.refresh_all(
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
        }
        if dirty_or_changed || self.bundle.config.bossbar.enabled {
            packets.extend(self.bossbar.refresh_all(
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
        }
        if dirty_or_changed
            || self.bundle.config.playerlist_objective.enabled
            || self.bundle.config.belowname_objective.enabled
        {
            packets.extend(self.objectives.refresh_all(
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
        }
        if dirty_or_changed || self.bundle.config.layout.enabled {
            self.layout
                .refresh_all(now_ms, &self.placeholders, &self.animations, &ctx);
        }

        packets
    }

    pub fn reload(
        &mut self,
        bundle: TabConfigBundle,
        now_ms: u64,
    ) -> Result<Vec<TabPacket>, TabError> {
        bundle.validate()?;
        let animations = AnimationEngine::from_config(&bundle.animations)?;
        let sorting = SortingEngine::from_config(&bundle.config.scoreboard_teams)?;

        Self::configure_placeholders(&mut self.placeholders, &bundle);
        self.bundle = bundle;
        self.animations = animations;
        self.sorting = sorting;
        self.scoreboard
            .update_config(self.bundle.config.scoreboard.clone());
        self.bossbar
            .update_config(self.bundle.config.bossbar.clone());
        self.objectives.update_config(
            self.bundle.config.playerlist_objective.clone(),
            self.bundle.config.belowname_objective.clone(),
        );
        self.layout.update_config(self.bundle.config.layout.clone());
        self.header_footer.invalidate_all();
        self.playerlist.invalidate_all();
        self.scoreboard_announcement = None;
        self.dynamic_text = uses_dynamic_text(&self.bundle);

        let mut packets = Vec::new();
        for (viewer, bars) in std::mem::take(&mut self.forced_bossbars) {
            for bar in bars {
                packets.push(TabPacket::BossBar {
                    viewer,
                    action: BossBarAction::Remove { id: bar },
                });
            }
        }
        packets.extend(self.refresh_all(now_ms));
        Ok(packets)
    }

    pub fn execute_command(
        &mut self,
        sender: &CommandSender,
        input: &str,
        now_ms: u64,
    ) -> Result<CommandResult, TabError> {
        let command = commands::parse(input)?;
        commands::check_permission(sender, &command)?;
        self.dispatch(sender, command, now_ms)
    }

    fn dispatch(
        &mut self,
        sender: &CommandSender,
        command: ParsedCommand,
        now_ms: u64,
    ) -> Result<CommandResult, TabError> {
        let mut result = CommandResult::default();
        match command {
            ParsedCommand::Reload => {
                let bundle = self.bundle.clone();
                result.packets.extend(self.reload(bundle, now_ms)?);
                result.messages.push(commands::RELOAD_MESSAGE.to_string());
            }
            ParsedCommand::Debug { player } => {
                let target = self.find_player(&player)?.clone();
                result.messages = self.debug_messages(&target);
            }
            ParsedCommand::Parse { player, text } => {
                let target = self.find_player(&player)?.clone();
                let resolved = {
                    let ctx = PlaceholderContext::new(&self.server, &self.players);
                    let animated = self.animations.resolve_text(&text, now_ms);
                    self.placeholders
                        .resolve_text(&animated, Some(&target), Some(&target), &ctx)
                };
                result
                    .messages
                    .push(format!("{text} -> {}", format_text(&resolved)));
            }
            ParsedCommand::GroupProperty {
                group,
                property,
                value,
                world,
            } => {
                match value {
                    Some(value) => {
                        self.bundle
                            .set_group_property(&group, world.as_deref(), &property, &value);
                        result
                            .messages
                            .push(format!("Set {property} for group {group} to {value:?}"));
                    }
                    None => {
                        let removed =
                            self.bundle
                                .clear_group_property(&group, world.as_deref(), &property);
                        result
                            .messages
                            .push(format!("Removed {property} from group {group}: {removed}"));
                    }
                }
                self.bundle.take_dirty_targets();
                self.dynamic_text = uses_dynamic_text(&self.bundle);
                result.packets.extend(self.refresh_all(now_ms));
            }
            ParsedCommand::PlayerProperty {
                player,
                property,
                value,
                world,
            } => {
                let key = self.find_player(&player)?.id.to_string();
                match value {
                    Some(value) => {
                        self.bundle
                            .set_user_property(&key, world.as_deref(), &property, &value);
                        result
                            .messages
                            .push(format!("Set {property} for player {player} to {value:?}"));
                    }
                    None => {
                        let removed =
                            self.bundle
                                .clear_user_property(&key, world.as_deref(), &property);
                        result.messages.push(format!(
                            "Removed {property} from player {player}: {removed}"
                        ));
                    }
                }
                self.bundle.take_dirty_targets();
                self.dynamic_text = uses_dynamic_text(&self.bundle);
                result.packets.extend(self.refresh_all(now_ms));
            }
            ParsedCommand::NameTag { mode, player } => {
                let target = match player {
                    Some(name) => self.find_player(&name)?.id,
                    None => self.sender_id(sender)?,
                };
                let hidden = match mode {
                    NameTagMode::Show => {
                        self.nametags.set_nametag_hidden(target, false);
                        false
                    }
                    NameTagMode::Hide => {
                        self.nametags.set_nametag_hidden(target, true);
                        true
                    }
                    NameTagMode::Toggle => self.nametags.toggle_nametag(target),
                };
                result.messages.push(format!(
                    "Nametag {} for {target}",
                    if hidden { "hidden" } else { "shown" }
                ));
                result.packets.extend(self.refresh_all(now_ms));
            }
            ParsedCommand::SetCollision { player, collide } => {
                let target = self.find_player(&player)?.id;
                self.nametags.set_collision_override(
                    target,
                    Some(if collide {
                        CollisionRule::Always
                    } else {
                        CollisionRule::Never
                    }),
                );
                result.messages.push(format!(
                    "Collision {} for {player}",
                    if collide { "enabled" } else { "disabled" }
                ));
                result.packets.extend(self.refresh_all(now_ms));
            }
            ParsedCommand::Scoreboard(subcommand) => {
                self.dispatch_scoreboard(sender, subcommand, &mut result, now_ms)?;
            }
            ParsedCommand::BossBar(subcommand) => {
                self.dispatch_bossbar(sender, subcommand, &mut result, now_ms)?;
            }
        }
        Ok(result)
    }

    fn dispatch_scoreboard(
        &mut self,
        sender: &CommandSender,
        subcommand: ScoreboardSubcommand,
        result: &mut CommandResult,
        now_ms: u64,
    ) -> Result<(), TabError> {
        match subcommand {
            ScoreboardSubcommand::On { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                result.packets.extend(self.scoreboard.set_visible(
                    &target,
                    true,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                ));
                result
                    .messages
                    .push(format!("Scoreboard enabled for {}", target.name));
            }
            ScoreboardSubcommand::Off { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                result.packets.extend(self.scoreboard.set_visible(
                    &target,
                    false,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                ));
                result
                    .messages
                    .push(format!("Scoreboard disabled for {}", target.name));
            }
            ScoreboardSubcommand::Toggle { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                let (visible, packets) = self.scoreboard.toggle(
                    &target,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                );
                result.packets.extend(packets);
                result.messages.push(format!(
                    "Scoreboard {} for {}",
                    if visible { "enabled" } else { "disabled" },
                    target.name
                ));
            }
            ScoreboardSubcommand::Show { scoreboard, player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                result.packets.extend(self.scoreboard.show_scoreboard(
                    &target,
                    &scoreboard,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                )?);
                result.messages.push(format!(
                    "Showing scoreboard {scoreboard} for {}",
                    target.name
                ));
            }
            ScoreboardSubcommand::Announce {
                scoreboard,
                seconds,
            } => {
                result.packets.extend(self.announce_scoreboard(
                    &scoreboard,
                    seconds.saturating_mul(1000),
                    now_ms,
                )?);
                result
                    .messages
                    .push(format!("Announced scoreboard {scoreboard} for {seconds}s"));
            }
        }
        Ok(())
    }

    fn dispatch_bossbar(
        &mut self,
        sender: &CommandSender,
        subcommand: BossBarSubcommand,
        result: &mut CommandResult,
        now_ms: u64,
    ) -> Result<(), TabError> {
        match subcommand {
            BossBarSubcommand::On { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                result.packets.extend(self.bossbar.set_visible(
                    &target,
                    true,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                ));
                result
                    .messages
                    .push(format!("Bossbar enabled for {}", target.name));
            }
            BossBarSubcommand::Off { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                result.packets.extend(self.bossbar.set_visible(
                    &target,
                    false,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                ));
                result
                    .messages
                    .push(format!("Bossbar disabled for {}", target.name));
            }
            BossBarSubcommand::Toggle { player } => {
                let target = self.resolve_target(sender, player.as_deref())?.clone();
                let ctx = PlaceholderContext::new(&self.server, &self.players);
                let (visible, packets) = self.bossbar.toggle(
                    &target,
                    now_ms,
                    &self.placeholders,
                    &self.animations,
                    &ctx,
                );
                result.packets.extend(packets);
                result.messages.push(format!(
                    "Bossbar {} for {}",
                    if visible { "enabled" } else { "disabled" },
                    target.name
                ));
            }
            BossBarSubcommand::Send { bar, player } => {
                let target = self.find_player(&player)?.clone();
                result
                    .packets
                    .extend(self.send_bossbar(&bar, &target, now_ms)?);
                result
                    .messages
                    .push(format!("Sent bossbar {bar} to {}", target.name));
            }
            BossBarSubcommand::Announce { bar, seconds } => {
                self.bossbar
                    .announce(&bar, seconds.saturating_mul(1000), now_ms)?;
                result
                    .messages
                    .push(format!("Announced bossbar {bar} for {seconds}s"));
                result.packets.extend(self.refresh_all(now_ms));
            }
        }
        Ok(())
    }

    fn announce_scoreboard(
        &mut self,
        scoreboard: &str,
        duration_ms: u64,
        now_ms: u64,
    ) -> Result<Vec<TabPacket>, TabError> {
        if !self
            .bundle
            .config
            .scoreboard
            .scoreboards
            .contains_key(scoreboard)
        {
            return Err(TabError::UnknownResource(scoreboard.to_string()));
        }
        self.scoreboard_announcement = Some(ScoreboardAnnouncement {
            scoreboard: scoreboard.to_string(),
            expires_at_ms: now_ms.saturating_add(duration_ms),
        });
        let players: Vec<PlayerSnapshot> = self.players.values().cloned().collect();
        let mut packets = Vec::new();
        let ctx = PlaceholderContext::new(&self.server, &self.players);
        for player in &players {
            packets.extend(self.scoreboard.show_scoreboard(
                player,
                scoreboard,
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            )?);
        }
        Ok(packets)
    }

    fn expire_scoreboard_announcement(&mut self, now_ms: u64) -> Vec<TabPacket> {
        let Some(announcement) = self.scoreboard_announcement.clone() else {
            return Vec::new();
        };
        if now_ms < announcement.expires_at_ms {
            return Vec::new();
        }
        self.scoreboard_announcement = None;
        let active: Vec<PlayerSnapshot> = {
            let board = announcement.scoreboard.as_str();
            self.players
                .values()
                .filter(|player| self.scoreboard.active_scoreboard(player.id) == Some(board))
                .cloned()
                .collect()
        };
        let mut packets = Vec::new();
        let ctx = PlaceholderContext::new(&self.server, &self.players);
        for player in &active {
            packets.extend(self.scoreboard.reset_scoreboard(
                player,
                now_ms,
                &self.placeholders,
                &self.animations,
                &ctx,
            ));
        }
        packets
    }

    fn send_bossbar(
        &mut self,
        bar: &str,
        target: &PlayerSnapshot,
        now_ms: u64,
    ) -> Result<Vec<TabPacket>, TabError> {
        let Some(definition) = self.bundle.config.bossbar.bars.get(bar).cloned() else {
            return Err(TabError::UnknownResource(bar.to_string()));
        };
        let (title, progress) = {
            let ctx = PlaceholderContext::new(&self.server, &self.players);
            let animated_title = self.animations.resolve_text(&definition.text, now_ms);
            let title = format_text(&self.placeholders.resolve_text(
                &animated_title,
                Some(target),
                Some(target),
                &ctx,
            ));
            let animated_progress = self.animations.resolve_text(&definition.progress, now_ms);
            let progress = parse_progress(&self.placeholders.resolve_text(
                &animated_progress,
                Some(target),
                Some(target),
                &ctx,
            ));
            (title, progress)
        };
        self.forced_bossbars
            .entry(target.id)
            .or_default()
            .insert(bar.to_string());
        Ok(vec![TabPacket::BossBar {
            viewer: target.id,
            action: BossBarAction::Add {
                id: bar.to_string(),
                title,
                progress,
                color: definition.color,
                style: definition.style,
            },
        }])
    }

    fn debug_messages(&self, target: &PlayerSnapshot) -> Vec<String> {
        let mut messages = vec![
            format!("=== {} ===", target.name),
            format!("uuid: {}", target.id),
            format!("world: {}", target.world),
            format!("server: {}", target.server),
            format!("group: {}", target.primary_group),
            format!("ping: {}", target.ping_ms),
        ];
        for property in [
            "tabprefix",
            "customtabname",
            "tabsuffix",
            "tagprefix",
            "tagsuffix",
        ] {
            let value = self
                .bundle
                .resolve_property(target, property)
                .unwrap_or("<unset>");
            messages.push(format!("{property}: {value}"));
        }
        messages
    }

    fn find_player(&self, name: &str) -> Result<&PlayerSnapshot, TabError> {
        self.players
            .values()
            .find(|player| player.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| TabError::InvalidCommand(format!("unknown player: {name}")))
    }

    fn resolve_target<'a>(
        &'a self,
        sender: &CommandSender,
        name: Option<&str>,
    ) -> Result<&'a PlayerSnapshot, TabError> {
        match name {
            Some(name) => self.find_player(name),
            None => match sender {
                CommandSender::Player(player) => self
                    .players
                    .get(&player.id)
                    .ok_or(TabError::UnknownPlayer(player.id)),
                CommandSender::Console => Err(TabError::InvalidCommand(
                    "console must specify a player".to_string(),
                )),
            },
        }
    }

    fn sender_id(&self, sender: &CommandSender) -> Result<PlayerId, TabError> {
        match sender {
            CommandSender::Player(player) => Ok(player.id),
            CommandSender::Console => Err(TabError::InvalidCommand(
                "console must specify a player".to_string(),
            )),
        }
    }

    fn configure_placeholders(registry: &mut PlaceholderRegistry, bundle: &TabConfigBundle) {
        let config = &bundle.config.placeholders;
        registry.set_default_refresh_ms(config.default_refresh_interval_ms as i64);
        registry.set_time_config(TimeFormatConfig {
            time_format: config.time_format.clone(),
            date_format: config.date_format.clone(),
            time_offset_seconds: config.time_offset as i64,
        });
        for (identifier, interval) in &config.refresh_intervals {
            registry.set_refresh_interval(identifier, *interval as i64);
        }
        for (identifier, replacements) in &bundle.config.placeholder_output_replacements {
            registry.set_output_replacement(
                identifier,
                OutputReplacementPattern::from_map(replacements),
            );
        }
        for (name, definition) in &bundle.config.conditions {
            registry.register_condition(
                name.clone(),
                ConditionDefinition {
                    conditions: definition.conditions.clone(),
                    condition_type: ConditionType::And,
                    yes: definition.yes.clone(),
                    no: definition.no.clone(),
                },
            );
        }
    }
}

fn parse_progress(raw: &str) -> f32 {
    let cleaned = raw.trim().trim_end_matches('%').trim();
    match cleaned.parse::<f32>() {
        Ok(value) if value.is_finite() => (value / 100.0).clamp(0.0, 1.0),
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RenderType, ScoreboardAction, TeamAction};
    use std::collections::BTreeSet;

    const CONFIG: &str = r#"
[header-footer]
enabled = true
header = ["&a%player%"]
footer = ["&bSunrise"]

[tablist-name-formatting]
enabled = true

[scoreboard-teams]
enabled = true
sorting-types = ["GROUPS:admin,default"]

[playerlist-objective]
enabled = true
value = "%ping%"
fancy-value = "&e%ping%ms"
title = "&bPing"

[scoreboard]
enabled = true

[scoreboard.scoreboards.default]
title = "&aBoard"
lines = ["&7Name: &f%player%", "&7Ping: &e%ping%"]

[bossbar]
enabled = true

[bossbar.bars.event]
text = "&eEvent!"
progress = "100"
color = "Yellow"
style = "Progress"
announcement-bar = true
"#;

    const GROUPS: &str = r#"
[admin]
tabprefix = "&c[ADMIN] "
"#;

    fn engine() -> TabEngine {
        TabEngine::from_toml(CONFIG, GROUPS, "", "").unwrap()
    }

    fn player(id: u128, name: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: "world".to_string(),
            server: "lobby".to_string(),
            primary_group: group.to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 12,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    fn admin_sender(player: &PlayerSnapshot) -> CommandSender {
        let mut admin = player.clone();
        admin.permissions.insert("tab.admin".to_string());
        CommandSender::Player(admin)
    }

    #[test]
    fn on_player_join_emits_header_playerlist_nametag_and_objective_packets() {
        let mut engine = engine();
        let alice = player(1, "Alice", "admin");
        let packets = engine.on_player_join(alice.clone(), 0);

        assert!(packets.contains(&TabPacket::SetHeaderFooter {
            viewer: alice.id,
            header: "§aAlice".to_string(),
            footer: "§bSunrise".to_string(),
        }));
        assert!(packets.contains(&TabPacket::UpdateTabDisplayName {
            viewer: alice.id,
            target: alice.id,
            display_name: "§c[ADMIN] Alice".to_string(),
        }));
        assert!(packets.iter().any(|packet| matches!(
            packet,
            TabPacket::Team {
                viewer,
                action: TeamAction::Create { entities, .. },
            } if *viewer == alice.id && entities == &vec![alice.name.clone()]
        )));
        assert!(packets.contains(&TabPacket::Scoreboard {
            viewer: alice.id,
            action: ScoreboardAction::CreateObjective {
                name: "TAB-Scoreboard".to_string(),
                title: "§aBoard".to_string(),
                render_type: RenderType::Integer,
            },
        }));
        assert!(packets.contains(&TabPacket::Scoreboard {
            viewer: alice.id,
            action: ScoreboardAction::DisplayPlayerList {
                objective: Some("TAB-PlayerList".to_string()),
            },
        }));
        assert_eq!(engine.players().len(), 1);
    }

    #[test]
    fn tick_is_idempotent_when_nothing_changes() {
        let mut engine = engine();
        let alice = player(1, "Alice", "admin");
        engine.on_player_join(alice, 0);
        assert!(engine.tick(100).is_empty());
        assert!(engine.tick(200).is_empty());
    }

    #[test]
    fn player_update_and_reload_emit_diffed_packets() {
        let mut engine = engine();
        let alice = player(1, "Alice", "admin");
        let _ = engine.on_player_join(alice.clone(), 0);

        let mut demoted = alice.clone();
        demoted.primary_group = "default".to_string();
        let packets = engine.on_player_update(demoted.clone(), 10);
        assert!(packets.contains(&TabPacket::UpdateTabDisplayName {
            viewer: alice.id,
            target: alice.id,
            display_name: "Alice".to_string(),
        }));
        assert!(packets.iter().any(|packet| matches!(
            packet,
            TabPacket::Team {
                action: TeamAction::Remove { .. },
                ..
            }
        )));

        let reloaded = TabEngine::from_toml(
            &CONFIG.replace("header = [\"&a%player%\"]", "header = [\"&eReloaded\"]"),
            GROUPS,
            "",
            "",
        )
        .unwrap();
        let packets = engine.reload(reloaded.bundle().clone(), 20).unwrap();
        assert!(packets.contains(&TabPacket::SetHeaderFooter {
            viewer: alice.id,
            header: "§eReloaded".to_string(),
            footer: "§bSunrise".to_string(),
        }));
    }

    #[test]
    fn quit_resets_objective_scores_for_remaining_viewers() {
        let mut engine = engine();
        let alice = player(1, "Alice", "admin");
        let bob = player(2, "Bob", "default");
        let _ = engine.on_player_join(alice.clone(), 0);
        let _ = engine.on_player_join(bob.clone(), 1);

        let packets = engine.on_player_quit(bob.id, 2);
        assert!(packets.contains(&TabPacket::Scoreboard {
            viewer: alice.id,
            action: ScoreboardAction::ResetScore {
                objective: "TAB-PlayerList".to_string(),
                holder: "Bob".to_string(),
            },
        }));
        assert!(packets.iter().any(|packet| matches!(
            packet,
            TabPacket::Team {
                viewer,
                action: TeamAction::Remove { .. },
            } if *viewer == alice.id
        )));
        assert_eq!(engine.players().len(), 1);
    }

    #[test]
    fn execute_command_dispatches_with_permission_checks() {
        let mut engine = engine();
        let alice = player(1, "Alice", "admin");
        let _ = engine.on_player_join(alice.clone(), 0);
        let sender = admin_sender(&alice);

        let parsed = engine
            .execute_command(&sender, "/tab parse Alice %player%", 10)
            .unwrap();
        assert_eq!(parsed.messages, vec!["%player% -> Alice".to_string()]);

        let group = engine
            .execute_command(&sender, "/tab group admin tabprefix &a[T] ", 10)
            .unwrap();
        assert!(!group.packets.is_empty());
        assert_eq!(
            engine.bundle().resolve_property(&alice, "tabprefix"),
            Some("&a[T]")
        );

        assert!(
            engine
                .execute_command(&sender, "/tab group admin tabprefix", 10)
                .unwrap()
                .messages[0]
                .contains("Removed")
        );
        assert_eq!(engine.bundle().resolve_property(&alice, "tabprefix"), None);

        let nametag = engine
            .execute_command(&sender, "/tab nametag toggle", 10)
            .unwrap();
        assert!(!nametag.packets.is_empty());

        let sent = engine
            .execute_command(&sender, "/bossbar send event Alice", 10)
            .unwrap();
        assert!(sent.packets.iter().any(|packet| matches!(
            packet,
            TabPacket::BossBar {
                viewer,
                action: BossBarAction::Add { id, .. },
            } if *viewer == alice.id && id == "event"
        )));

        let announced = engine
            .execute_command(&sender, "/bossbar announce event 5", 10)
            .unwrap();
        assert!(announced.packets.iter().any(|packet| matches!(
            packet,
            TabPacket::BossBar {
                action: BossBarAction::Add { id, .. },
                ..
            } if id == "event"
        )));

        let plain = CommandSender::Player(alice.clone());
        assert!(matches!(
            engine.execute_command(&plain, "/tab reload", 10),
            Err(TabError::PermissionDenied(_))
        ));
        assert!(
            engine
                .execute_command(&sender, "/tab reload", 10)
                .unwrap()
                .messages[0]
                .contains("Reloaded")
        );
    }
}
