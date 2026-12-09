//! Flicker-free sidebar scoreboard manager with display conditions, diffing, and per-player toggle.

use std::collections::{BTreeMap, BTreeSet};

use crate::animation::AnimationEngine;
use crate::config::{ScoreboardConfig, ScoreboardDefinition};
use crate::format::format_text;
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot, RenderType, ScoreboardAction, TabError, TabPacket};

pub const SIDEBAR_OBJECTIVE_NAME: &str = "TAB-Scoreboard";

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedLine {
    holder: String,
    score: i32,
    display_name: String,
    number_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedScoreboard {
    scoreboard_name: String,
    title: String,
    lines: Vec<RenderedLine>,
}

#[derive(Debug, Clone)]
pub struct ScoreboardManager {
    config: ScoreboardConfig,
    rendered: BTreeMap<PlayerId, RenderedScoreboard>,
    visible_choice: BTreeMap<PlayerId, bool>,
    forced_scoreboard: BTreeMap<PlayerId, String>,
    joined_at_ms: BTreeMap<PlayerId, u64>,
}

impl ScoreboardManager {
    pub fn new(config: ScoreboardConfig) -> Self {
        Self {
            config,
            rendered: BTreeMap::new(),
            visible_choice: BTreeMap::new(),
            forced_scoreboard: BTreeMap::new(),
            joined_at_ms: BTreeMap::new(),
        }
    }

    pub fn config(&self) -> &ScoreboardConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: ScoreboardConfig) {
        self.config = config;
        self.forced_scoreboard
            .retain(|_, name| self.config.scoreboards.contains_key(name));
    }

    pub fn is_visible(&self, player_id: PlayerId) -> bool {
        self.visible_choice
            .get(&player_id)
            .copied()
            .unwrap_or(!self.config.hidden_by_default)
    }

    pub fn active_scoreboard(&self, player_id: PlayerId) -> Option<&str> {
        self.rendered
            .get(&player_id)
            .map(|state| state.scoreboard_name.as_str())
    }

    pub fn on_player_join(
        &mut self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.joined_at_ms.insert(player.id, now_ms);
        self.visible_choice
            .entry(player.id)
            .or_insert(!self.config.hidden_by_default);
        self.refresh_player(player, now_ms, placeholders, animations, ctx)
    }

    pub fn on_player_quit(&mut self, player_id: PlayerId) {
        self.rendered.remove(&player_id);
        self.joined_at_ms.remove(&player_id);
        self.forced_scoreboard.remove(&player_id);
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

    pub fn show_scoreboard(
        &mut self,
        player: &PlayerSnapshot,
        scoreboard_name: &str,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Result<Vec<TabPacket>, TabError> {
        if !self.config.scoreboards.contains_key(scoreboard_name) {
            return Err(TabError::UnknownResource(scoreboard_name.to_string()));
        }
        self.forced_scoreboard
            .insert(player.id, scoreboard_name.to_string());
        Ok(self.refresh_player(player, now_ms, placeholders, animations, ctx))
    }

    pub fn reset_scoreboard(
        &mut self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        self.forced_scoreboard.remove(&player.id);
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
        let selected = self.select_scoreboard(player, now_ms, placeholders, ctx);
        match selected {
            None => self.hide_player(player.id),
            Some((name, def)) => {
                let next = self.render_scoreboard(
                    name,
                    def,
                    player,
                    now_ms,
                    placeholders,
                    animations,
                    ctx,
                );
                self.diff_and_commit(player.id, next)
            }
        }
    }

    pub fn refresh_all(
        &mut self,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();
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
        for player in ctx.players.values() {
            packets.extend(self.refresh_player(player, now_ms, placeholders, animations, ctx));
        }
        packets
    }

    fn select_scoreboard<'a>(
        &'a self,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<(&'a str, &'a ScoreboardDefinition)> {
        if !self.config.enabled || !self.is_visible(player.id) {
            return None;
        }
        if let Some(&joined_ms) = self.joined_at_ms.get(&player.id)
            && now_ms.saturating_sub(joined_ms) < self.config.delay_on_join_ms
        {
            return None;
        }
        if let Some(forced_name) = self.forced_scoreboard.get(&player.id)
            && let Some((name, def)) = self.config.scoreboards.get_key_value(forced_name)
        {
            return Some((name.as_str(), def));
        }
        for (name, def) in &self.config.scoreboards {
            let matches = match &def.display_condition {
                None => true,
                Some(cond) if cond.trim().is_empty() => true,
                Some(cond) => {
                    placeholders.evaluate_condition(cond, Some(player), Some(player), ctx)
                }
            };
            if matches {
                return Some((name.as_str(), def));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn render_scoreboard(
        &self,
        name: &str,
        def: &ScoreboardDefinition,
        player: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> RenderedScoreboard {
        let title = render_text(&def.title, player, now_ms, placeholders, animations, ctx);
        let line_count = def.lines.len();
        let number_format = if self.config.use_numbers {
            None
        } else {
            Some(String::new())
        };
        let lines = def
            .lines
            .iter()
            .enumerate()
            .map(|(idx, raw)| {
                let score = if self.config.use_numbers {
                    (line_count - idx) as i32
                } else {
                    self.config.static_number
                };
                RenderedLine {
                    holder: line_holder(idx),
                    score,
                    display_name: render_text(raw, player, now_ms, placeholders, animations, ctx),
                    number_format: number_format.clone(),
                }
            })
            .collect();
        RenderedScoreboard {
            scoreboard_name: name.to_string(),
            title,
            lines,
        }
    }

    fn diff_and_commit(&mut self, viewer: PlayerId, next: RenderedScoreboard) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        match self.rendered.get(&viewer) {
            None => {
                packets.push(TabPacket::Scoreboard {
                    viewer,
                    action: ScoreboardAction::CreateObjective {
                        name: SIDEBAR_OBJECTIVE_NAME.to_string(),
                        title: next.title.clone(),
                        render_type: RenderType::Integer,
                    },
                });
                packets.push(TabPacket::Scoreboard {
                    viewer,
                    action: ScoreboardAction::DisplaySidebar {
                        objective: Some(SIDEBAR_OBJECTIVE_NAME.to_string()),
                    },
                });
                for line in &next.lines {
                    packets.push(set_score_packet(viewer, line));
                }
            }
            Some(prev) => {
                if prev.title != next.title {
                    packets.push(TabPacket::Scoreboard {
                        viewer,
                        action: ScoreboardAction::UpdateObjective {
                            name: SIDEBAR_OBJECTIVE_NAME.to_string(),
                            title: next.title.clone(),
                            render_type: RenderType::Integer,
                        },
                    });
                }
                for (idx, line) in next.lines.iter().enumerate() {
                    if prev.lines.get(idx) != Some(line) {
                        packets.push(set_score_packet(viewer, line));
                    }
                }
                if prev.lines.len() > next.lines.len() {
                    for stale_line in &prev.lines[next.lines.len()..] {
                        packets.push(TabPacket::Scoreboard {
                            viewer,
                            action: ScoreboardAction::ResetScore {
                                objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
                                holder: stale_line.holder.clone(),
                            },
                        });
                    }
                }
            }
        }
        self.rendered.insert(viewer, next);
        packets
    }

    fn hide_player(&mut self, viewer: PlayerId) -> Vec<TabPacket> {
        if self.rendered.remove(&viewer).is_none() {
            return Vec::new();
        }
        vec![
            TabPacket::Scoreboard {
                viewer,
                action: ScoreboardAction::DisplaySidebar { objective: None },
            },
            TabPacket::Scoreboard {
                viewer,
                action: ScoreboardAction::RemoveObjective {
                    name: SIDEBAR_OBJECTIVE_NAME.to_string(),
                },
            },
        ]
    }
}

fn render_text(
    raw: &str,
    player: &PlayerSnapshot,
    now_ms: u64,
    placeholders: &PlaceholderRegistry,
    animations: &AnimationEngine,
    ctx: &PlaceholderContext<'_>,
) -> String {
    let animated = animations.resolve_text(raw, now_ms);
    let resolved = placeholders.resolve_text(&animated, Some(player), Some(player), ctx);
    format_text(&resolved)
}

fn line_holder(index: usize) -> String {
    if index < 16 {
        format!("§{:x}§r", index)
    } else {
        format!("§{:x}§{:x}§r", index / 16, index % 16)
    }
}

fn set_score_packet(viewer: PlayerId, line: &RenderedLine) -> TabPacket {
    TabPacket::Scoreboard {
        viewer,
        action: ScoreboardAction::SetScore {
            objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
            holder: line.holder.clone(),
            score: line.score,
            display_name: Some(line.display_name.clone()),
            number_format: line.number_format.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;
    use crate::animation::Animation;

    fn sample_player(id: u128, name: &str, world: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "lobby".to_string(),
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

    fn sample_config() -> ScoreboardConfig {
        let mut scoreboards = BTreeMap::new();
        scoreboards.insert(
            "01_admin".to_string(),
            ScoreboardDefinition {
                title: "&cAdmin Board".to_string(),
                lines: vec![
                    "&7User: &f%player%".to_string(),
                    "&7World: &a%world%".to_string(),
                ],
                display_condition: Some("%group%=admin".to_string()),
            },
        );
        scoreboards.insert(
            "02_default".to_string(),
            ScoreboardDefinition {
                title: "&b%animation:title%".to_string(),
                lines: vec![
                    "&7Name: &f%player%".to_string(),
                    "&7Ping: &e%ping%".to_string(),
                    "&7Online: &a%online%".to_string(),
                ],
                display_condition: None,
            },
        );
        ScoreboardConfig {
            enabled: true,
            toggle_command: "/sb".to_string(),
            remember_toggle_choice: false,
            hidden_by_default: false,
            use_numbers: true,
            static_number: 0,
            delay_on_join_ms: 0,
            scoreboards,
        }
    }

    #[test]
    fn initial_render_creates_objective_displays_sidebar_and_sets_scores() {
        let mut mgr = ScoreboardManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let mut animations = AnimationEngine::new();
        animations.register(
            "title",
            Animation::new(100, vec!["Frame1".to_string(), "Frame2".to_string()]).unwrap(),
        );

        let alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let packets = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);
        assert_eq!(mgr.active_scoreboard(alice.id), Some("02_default"));
        assert_eq!(packets.len(), 5);
        assert_eq!(
            packets[0],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::CreateObjective {
                    name: SIDEBAR_OBJECTIVE_NAME.to_string(),
                    title: "§bFrame1".to_string(),
                    render_type: RenderType::Integer,
                },
            }
        );
        assert_eq!(
            packets[1],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::DisplaySidebar {
                    objective: Some(SIDEBAR_OBJECTIVE_NAME.to_string()),
                },
            }
        );
        assert_eq!(
            packets[2],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::SetScore {
                    objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
                    holder: "§0§r".to_string(),
                    score: 3,
                    display_name: Some("§7Name: §fAlice".to_string()),
                    number_format: None,
                },
            }
        );
    }

    #[test]
    fn flicker_free_diff_only_updates_changed_title_and_lines() {
        let mut mgr = ScoreboardManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let mut animations = AnimationEngine::new();
        animations.register(
            "title",
            Animation::new(100, vec!["Frame1".to_string(), "Frame2".to_string()]).unwrap(),
        );

        let mut alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let _ = mgr.on_player_join(&alice, 0, &placeholders, &animations, &ctx);

        let noop = mgr.refresh_player(&alice, 50, &placeholders, &animations, &ctx);
        assert!(noop.is_empty());

        alice.ping_ms = 42;
        players.insert(alice.id, alice.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let diff = mgr.refresh_player(&alice, 100, &placeholders, &animations, &ctx2);

        assert_eq!(diff.len(), 2);
        assert_eq!(
            diff[0],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::UpdateObjective {
                    name: SIDEBAR_OBJECTIVE_NAME.to_string(),
                    title: "§bFrame2".to_string(),
                    render_type: RenderType::Integer,
                },
            }
        );
        assert_eq!(
            diff[1],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::SetScore {
                    objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
                    holder: "§1§r".to_string(),
                    score: 2,
                    display_name: Some("§7Ping: §e42".to_string()),
                    number_format: None,
                },
            }
        );
    }

    #[test]
    fn switching_scoreboard_resets_extra_lines_without_recreating_objective() {
        let mut mgr = ScoreboardManager::new(sample_config());
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let mut player = sample_player(1, "Mod", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(player.id, player.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let _ = mgr.on_player_join(&player, 0, &placeholders, &animations, &ctx);
        assert_eq!(mgr.active_scoreboard(player.id), Some("02_default"));

        player.primary_group = "admin".to_string();
        players.insert(player.id, player.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let packets = mgr.refresh_player(&player, 10, &placeholders, &animations, &ctx2);

        assert_eq!(mgr.active_scoreboard(player.id), Some("01_admin"));
        assert!(!packets.iter().any(|p| matches!(
            p,
            TabPacket::Scoreboard {
                action: ScoreboardAction::RemoveObjective { .. }
                    | ScoreboardAction::CreateObjective { .. },
                ..
            }
        )));
        assert!(packets.contains(&TabPacket::Scoreboard {
            viewer: player.id,
            action: ScoreboardAction::ResetScore {
                objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
                holder: "§2§r".to_string(),
            },
        }));
    }

    #[test]
    fn toggle_and_remember_toggle_choice_and_delay_on_join() {
        let mut cfg = sample_config();
        cfg.remember_toggle_choice = true;
        cfg.delay_on_join_ms = 500;
        let mut mgr = ScoreboardManager::new(cfg);
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let p0 = mgr.on_player_join(&alice, 1000, &placeholders, &animations, &ctx);
        assert!(p0.is_empty());
        assert_eq!(mgr.active_scoreboard(alice.id), None);

        let p1 = mgr.refresh_player(&alice, 1500, &placeholders, &animations, &ctx);
        assert!(!p1.is_empty());
        assert_eq!(mgr.active_scoreboard(alice.id), Some("02_default"));

        let (visible, off_packets) = mgr.toggle(&alice, 1600, &placeholders, &animations, &ctx);
        assert!(!visible);
        assert_eq!(off_packets.len(), 2);
        assert_eq!(mgr.active_scoreboard(alice.id), None);

        mgr.on_player_quit(alice.id);
        let _ = mgr.on_player_join(&alice, 2000, &placeholders, &animations, &ctx);
        let after_rejoin = mgr.refresh_player(&alice, 3000, &placeholders, &animations, &ctx);
        assert!(after_rejoin.is_empty());
        assert!(!mgr.is_visible(alice.id));
    }

    #[test]
    fn static_number_and_forced_scoreboard_override() {
        let mut cfg = sample_config();
        cfg.use_numbers = false;
        cfg.static_number = 7;
        let mut mgr = ScoreboardManager::new(cfg);
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let err = mgr.show_scoreboard(&alice, "missing", 0, &placeholders, &animations, &ctx);
        assert!(matches!(err, Err(TabError::UnknownResource(_))));

        let packets = mgr
            .show_scoreboard(&alice, "01_admin", 0, &placeholders, &animations, &ctx)
            .unwrap();
        assert_eq!(mgr.active_scoreboard(alice.id), Some("01_admin"));
        assert!(packets.contains(&TabPacket::Scoreboard {
            viewer: alice.id,
            action: ScoreboardAction::SetScore {
                objective: SIDEBAR_OBJECTIVE_NAME.to_string(),
                holder: "§0§r".to_string(),
                score: 7,
                display_name: Some("§7User: §fAlice".to_string()),
                number_format: Some(String::new()),
            },
        }));

        let _ = mgr.reset_scoreboard(&alice, 10, &placeholders, &animations, &ctx);
        assert_eq!(mgr.active_scoreboard(alice.id), Some("02_default"));
    }
}
