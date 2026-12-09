//! Dynamic bossbar manager with conditions, progress/style diffing, per-player toggle, and timed announcements.

use std::collections::{BTreeMap, BTreeSet};

use crate::animation::AnimationEngine;
use crate::config::{BossBarConfig, BossBarDefinition};
use crate::format::format_text;
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{
    BossBarAction, BossBarColor, BossBarStyle, PlayerId, PlayerSnapshot, TabError, TabPacket,
};

#[derive(Debug, Clone, PartialEq)]
struct RenderedBossBar {
    title: String,
    progress: f32,
    color: BossBarColor,
    style: BossBarStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AnnouncementState {
    started_at_ms: u64,
    expires_at_ms: u64,
}

impl AnnouncementState {
    fn is_active(&self, now_ms: u64) -> bool {
        now_ms < self.expires_at_ms
    }

    fn remaining_ratio(&self, now_ms: u64) -> f32 {
        let total = self.expires_at_ms.saturating_sub(self.started_at_ms);
        if total == 0 {
            return 0.0;
        }
        let remaining = self.expires_at_ms.saturating_sub(now_ms);
        (remaining as f32 / total as f32).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone)]
pub struct BossBarManager {
    config: BossBarConfig,
    rendered: BTreeMap<PlayerId, BTreeMap<String, RenderedBossBar>>,
    visible_choice: BTreeMap<PlayerId, bool>,
    announcements: BTreeMap<String, AnnouncementState>,
}

impl BossBarManager {
    pub fn new(config: BossBarConfig) -> Self {
        Self {
            config,
            rendered: BTreeMap::new(),
            visible_choice: BTreeMap::new(),
            announcements: BTreeMap::new(),
        }
    }

    pub fn config(&self) -> &BossBarConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: BossBarConfig) {
        self.config = config;
        self.announcements
            .retain(|name, _| self.config.bars.contains_key(name));
    }

    pub fn is_visible(&self, player_id: PlayerId) -> bool {
        self.visible_choice
            .get(&player_id)
            .copied()
            .unwrap_or(!self.config.hidden_by_default)
    }

    pub fn active_bars(&self, player_id: PlayerId) -> Vec<&str> {
        self.rendered
            .get(&player_id)
            .map(|bars| bars.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    pub fn active_announcements(&self, now_ms: u64) -> Vec<&str> {
        self.announcements
            .iter()
            .filter(|(_, state)| state.is_active(now_ms))
            .map(|(name, _)| name.as_str())
            .collect()
    }

    pub fn announce(
        &mut self,
        bar_name: &str,
        duration_ms: u64,
        now_ms: u64,
    ) -> Result<(), TabError> {
        if !self.config.bars.contains_key(bar_name) {
            return Err(TabError::UnknownResource(bar_name.to_string()));
        }
        self.announcements.insert(
            bar_name.to_string(),
            AnnouncementState {
                started_at_ms: now_ms,
                expires_at_ms: now_ms.saturating_add(duration_ms),
            },
        );
        Ok(())
    }

    pub fn cancel_announcement(&mut self, bar_name: &str) -> bool {
        self.announcements.remove(bar_name).is_some()
    }

    pub fn on_player_join(
        &mut self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.visible_choice
            .entry(player.id)
            .or_insert(!self.config.hidden_by_default);
        self.refresh_player(player, now_ms, placeholders, animations, ctx)
    }

    pub fn on_player_quit(&mut self, player_id: PlayerId) {
        self.rendered.remove(&player_id);
        if !self.config.remember_toggle_choice {
            self.visible_choice.remove(&player_id);
        }
    }

    pub fn toggle(
        &mut self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> (bool, Vec<TabPacket>) {
        let next = !self.is_visible(player.id);
        let packets = self.set_visible(player, next, now_ms, placeholders, animations, ctx);
        (next, packets)
    }

    pub fn set_visible(
        &mut self,
        player: &PlayerSnapshot,
        visible: bool,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.visible_choice.insert(player.id, visible);
        self.refresh_player(player, now_ms, placeholders, animations, ctx)
    }

    pub fn refresh_player(
        &mut self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.prune_expired_announcements(now_ms);
        let desired = self.compute_desired_bars(player, now_ms, placeholders, animations, ctx);
        self.diff_and_commit(player.id, desired)
    }

    pub fn refresh_all(
        &mut self,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.prune_expired_announcements(now_ms);
        let active_ids: BTreeSet<PlayerId> = ctx.players.keys().copied().collect();
        let stale: Vec<PlayerId> = self
            .rendered
            .keys()
            .copied()
            .filter(|id| !active_ids.contains(id))
            .collect();
        for id in stale {
            self.on_player_quit(id);
        }
        let mut packets = Vec::new();
        for player in ctx.players.values() {
            packets.extend(self.refresh_player(player, now_ms, placeholders, animations, ctx));
        }
        packets
    }

    fn prune_expired_announcements(&mut self, now_ms: u64) {
        self.announcements
            .retain(|_, state| state.is_active(now_ms));
    }

    fn compute_desired_bars(
        &self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> BTreeMap<String, RenderedBossBar> {
        let mut desired = BTreeMap::new();
        if !self.config.enabled || !self.is_visible(player.id) {
            return desired;
        }
        for (name, def) in &self.config.bars {
            let announcement = self.announcements.get(name).copied();
            if def.announcement_bar && announcement.is_none_or(|state| !state.is_active(now_ms)) {
                continue;
            }
            if !condition_matches(def, player, placeholders, ctx) {
                continue;
            }
            let rendered = render_bar(
                def,
                announcement,
                player,
                now_ms,
                placeholders,
                animations,
                ctx,
            );
            desired.insert(name.clone(), rendered);
        }
        desired
    }

    fn diff_and_commit(
        &mut self,
        viewer: PlayerId,
        desired: BTreeMap<String, RenderedBossBar>,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        let prev_map = self.rendered.get(&viewer);

        if let Some(prev) = prev_map {
            for old_id in prev.keys() {
                if !desired.contains_key(old_id) {
                    packets.push(TabPacket::BossBar {
                        viewer,
                        action: BossBarAction::Remove { id: old_id.clone() },
                    });
                }
            }
        }

        for (id, next_bar) in &desired {
            match prev_map.and_then(|prev| prev.get(id)) {
                None => {
                    packets.push(TabPacket::BossBar {
                        viewer,
                        action: BossBarAction::Add {
                            id: id.clone(),
                            title: next_bar.title.clone(),
                            progress: next_bar.progress,
                            color: next_bar.color,
                            style: next_bar.style,
                        },
                    });
                }
                Some(prev_bar) => {
                    if prev_bar.title != next_bar.title {
                        packets.push(TabPacket::BossBar {
                            viewer,
                            action: BossBarAction::UpdateTitle {
                                id: id.clone(),
                                title: next_bar.title.clone(),
                            },
                        });
                    }
                    if (prev_bar.progress - next_bar.progress).abs() > f32::EPSILON {
                        packets.push(TabPacket::BossBar {
                            viewer,
                            action: BossBarAction::UpdateProgress {
                                id: id.clone(),
                                progress: next_bar.progress,
                            },
                        });
                    }
                    if prev_bar.color != next_bar.color || prev_bar.style != next_bar.style {
                        packets.push(TabPacket::BossBar {
                            viewer,
                            action: BossBarAction::UpdateStyle {
                                id: id.clone(),
                                color: next_bar.color,
                                style: next_bar.style,
                            },
                        });
                    }
                }
            }
        }

        if desired.is_empty() {
            self.rendered.remove(&viewer);
        } else {
            self.rendered.insert(viewer, desired);
        }
        packets
    }
}

fn condition_matches(
    def: &BossBarDefinition,
    player: &PlayerSnapshot,
    placeholders: &PlaceholderRegistry,
    ctx: &PlaceholderContext<'_>,
) -> bool {
    match &def.display_condition {
        None => true,
        Some(cond) if cond.trim().is_empty() => true,
        Some(cond) => placeholders.evaluate_condition(cond, Some(player), Some(player), ctx),
    }
}

fn render_bar(
    def: &BossBarDefinition,
    announcement: Option<AnnouncementState>,
    player: &PlayerSnapshot,
    now_ms: u64,
    placeholders: &PlaceholderRegistry,
    animations: &AnimationEngine,
    ctx: &PlaceholderContext<'_>,
) -> RenderedBossBar {
    let animated_text = animations.resolve_text(&def.text, now_ms);
    let resolved_text = placeholders.resolve_text(&animated_text, Some(player), Some(player), ctx);
    let title = format_text(&resolved_text);

    let progress = if def.progress.trim().eq_ignore_ascii_case("%countdown%") {
        announcement.map_or(1.0, |state| state.remaining_ratio(now_ms))
    } else {
        let animated_prog = animations.resolve_text(&def.progress, now_ms);
        let resolved_prog =
            placeholders.resolve_text(&animated_prog, Some(player), Some(player), ctx);
        parse_progress(&resolved_prog)
    };

    RenderedBossBar {
        title,
        progress,
        color: def.color,
        style: def.style,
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
    use crate::ServerSnapshot;
    use crate::animation::Animation;

    fn sample_player(id: u128, name: &str, world: &str, health: i32) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "lobby".to_string(),
            primary_group: "default".to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 20,
            gamemode: 0,
            health,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    fn sample_config() -> BossBarConfig {
        let mut bars = BTreeMap::new();
        bars.insert(
            "server_info".to_string(),
            BossBarDefinition {
                style: BossBarStyle::Progress,
                color: BossBarColor::Blue,
                progress: "%health%".to_string(),
                text: "&b%animation:banner% &7- &f%player%".to_string(),
                announcement_bar: false,
                display_condition: None,
            },
        );
        bars.insert(
            "nether_warn".to_string(),
            BossBarDefinition {
                style: BossBarStyle::Notched10,
                color: BossBarColor::Red,
                progress: "75".to_string(),
                text: "&cDanger in %world%".to_string(),
                announcement_bar: false,
                display_condition: Some("%world%=world_nether".to_string()),
            },
        );
        bars.insert(
            "event".to_string(),
            BossBarDefinition {
                style: BossBarStyle::Notched20,
                color: BossBarColor::Yellow,
                progress: "%countdown%".to_string(),
                text: "&eEvent starting!".to_string(),
                announcement_bar: true,
                display_condition: None,
            },
        );
        BossBarConfig {
            enabled: true,
            toggle_command: "/bossbar".to_string(),
            remember_toggle_choice: false,
            hidden_by_default: false,
            bars,
        }
    }

    #[test]
    fn adds_matching_bars_and_diffs_title_progress_and_style() {
        let mut mgr = BossBarManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let mut animations = AnimationEngine::new();
        animations.register(
            "banner",
            Animation::new(100, vec!["Welcome".to_string(), "Sunrise".to_string()]).unwrap(),
        );

        let mut alice = sample_player(1, "Alice", "world", 50);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let initial = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);
        assert_eq!(mgr.active_bars(alice.id), vec!["server_info"]);
        assert_eq!(
            initial,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Add {
                    id: "server_info".to_string(),
                    title: "§bWelcome §7- §fAlice".to_string(),
                    progress: 0.5,
                    color: BossBarColor::Blue,
                    style: BossBarStyle::Progress,
                },
            }]
        );

        let noop = mgr.refresh_player(&alice, 50, &placeholders, &animations, &ctx);
        assert!(noop.is_empty());

        alice.health = 80;
        players.insert(alice.id, alice.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let diff = mgr.refresh_player(&alice, 100, &placeholders, &animations, &ctx2);
        assert_eq!(
            diff,
            vec![
                TabPacket::BossBar {
                    viewer: alice.id,
                    action: BossBarAction::UpdateTitle {
                        id: "server_info".to_string(),
                        title: "§bSunrise §7- §fAlice".to_string(),
                    },
                },
                TabPacket::BossBar {
                    viewer: alice.id,
                    action: BossBarAction::UpdateProgress {
                        id: "server_info".to_string(),
                        progress: 0.8,
                    },
                },
            ]
        );

        let mut updated_cfg = mgr.config().clone();
        updated_cfg.bars.get_mut("server_info").unwrap().color = BossBarColor::Green;
        updated_cfg.bars.get_mut("server_info").unwrap().style = BossBarStyle::Notched6;
        mgr.update_config(updated_cfg);
        let style_diff = mgr.refresh_player(&alice, 100, &placeholders, &animations, &ctx2);
        assert_eq!(
            style_diff,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::UpdateStyle {
                    id: "server_info".to_string(),
                    color: BossBarColor::Green,
                    style: BossBarStyle::Notched6,
                },
            }]
        );
    }

    #[test]
    fn condition_adds_and_removes_bar_dynamically() {
        let mut mgr = BossBarManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let mut alice = sample_player(1, "Alice", "world", 100);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let _ = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);
        assert_eq!(mgr.active_bars(alice.id), vec!["server_info"]);

        alice.world = "world_nether".to_string();
        players.insert(alice.id, alice.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let enter_nether = mgr.refresh_player(&alice, 10, &placeholders, &animations, &ctx2);
        assert_eq!(
            mgr.active_bars(alice.id),
            vec!["nether_warn", "server_info"]
        );
        assert_eq!(
            enter_nether,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Add {
                    id: "nether_warn".to_string(),
                    title: "§cDanger in world_nether".to_string(),
                    progress: 0.75,
                    color: BossBarColor::Red,
                    style: BossBarStyle::Notched10,
                },
            }]
        );

        alice.world = "world".to_string();
        players.insert(alice.id, alice.clone());
        let ctx3 = PlaceholderContext::new(&server, &players);
        let leave_nether = mgr.refresh_player(&alice, 20, &placeholders, &animations, &ctx3);
        assert_eq!(
            leave_nether,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Remove {
                    id: "nether_warn".to_string(),
                },
            }]
        );
    }

    #[test]
    fn announcement_bar_shows_counts_down_and_expires() {
        let mut mgr = BossBarManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let alice = sample_player(1, "Alice", "world", 100);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let _ = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);
        assert!(matches!(
            mgr.announce("missing", 1000, 0),
            Err(TabError::UnknownResource(_))
        ));

        mgr.announce("event", 1000, 100).unwrap();
        let added = mgr.refresh_player(&alice, 100, &placeholders, &animations, &ctx);
        assert_eq!(
            added,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Add {
                    id: "event".to_string(),
                    title: "§eEvent starting!".to_string(),
                    progress: 1.0,
                    color: BossBarColor::Yellow,
                    style: BossBarStyle::Notched20,
                },
            }]
        );

        let mid = mgr.refresh_player(&alice, 600, &placeholders, &animations, &ctx);
        assert_eq!(
            mid,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::UpdateProgress {
                    id: "event".to_string(),
                    progress: 0.5,
                },
            }]
        );

        let expired = mgr.refresh_player(&alice, 1100, &placeholders, &animations, &ctx);
        assert_eq!(
            expired,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Remove {
                    id: "event".to_string(),
                },
            }]
        );
        assert!(mgr.active_announcements(1100).is_empty());
    }

    #[test]
    fn toggle_and_remember_toggle_choice() {
        let mut cfg = sample_config();
        cfg.remember_toggle_choice = true;
        let mut mgr = BossBarManager::new(cfg);
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let alice = sample_player(1, "Alice", "world", 100);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let _ = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);
        let (visible, off_packets) = mgr.toggle(&alice, 10, &placeholders, &animations, &ctx);
        assert!(!visible);
        assert_eq!(
            off_packets,
            vec![TabPacket::BossBar {
                viewer: alice.id,
                action: BossBarAction::Remove {
                    id: "server_info".to_string(),
                },
            }]
        );

        mgr.on_player_quit(alice.id);
        let rejoin = mgr.on_player_join(&alice, 20, &placeholders, &animations, &ctx);
        assert!(rejoin.is_empty());
        assert!(!mgr.is_visible(alice.id));
    }
}
