//! Playerlist (tablist) and belowname scoreboard objectives with numeric value parsing,
//! fancy number-format rendering, render types, and per-viewer diffs.

use std::collections::BTreeMap;

use crate::animation::AnimationEngine;
use crate::config::{BelownameObjectiveConfig, PlayerlistObjectiveConfig};
use crate::format::format_text;
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot, RenderType, ScoreboardAction, TabPacket};

pub const PLAYERLIST_OBJECTIVE_NAME: &str = "TAB-PlayerList";
pub const BELOWNAME_OBJECTIVE_NAME: &str = "TAB-BelowName";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectiveSlot {
    PlayerList,
    BelowName,
}

impl ObjectiveSlot {
    fn objective_name(self) -> &'static str {
        match self {
            Self::PlayerList => PLAYERLIST_OBJECTIVE_NAME,
            Self::BelowName => BELOWNAME_OBJECTIVE_NAME,
        }
    }

    fn display(self, objective: Option<String>) -> ScoreboardAction {
        match self {
            Self::PlayerList => ScoreboardAction::DisplayPlayerList { objective },
            Self::BelowName => ScoreboardAction::DisplayBelowName { objective },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedEntry {
    holder: String,
    score: i32,
    number_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedObjective {
    title: String,
    render_type: RenderType,
    entries: BTreeMap<PlayerId, RenderedEntry>,
}

/// Manages the `PLAYER_LIST` and `BELOW_NAME` objectives for every viewer.
#[derive(Debug, Clone)]
pub struct ObjectivesManager {
    playerlist: PlayerlistObjectiveConfig,
    belowname: BelownameObjectiveConfig,
    playerlist_rendered: BTreeMap<PlayerId, RenderedObjective>,
    belowname_rendered: BTreeMap<PlayerId, RenderedObjective>,
}

impl ObjectivesManager {
    pub fn new(playerlist: PlayerlistObjectiveConfig, belowname: BelownameObjectiveConfig) -> Self {
        Self {
            playerlist,
            belowname,
            playerlist_rendered: BTreeMap::new(),
            belowname_rendered: BTreeMap::new(),
        }
    }

    pub fn playerlist_config(&self) -> &PlayerlistObjectiveConfig {
        &self.playerlist
    }

    pub fn belowname_config(&self) -> &BelownameObjectiveConfig {
        &self.belowname
    }

    pub fn update_config(
        &mut self,
        playerlist: PlayerlistObjectiveConfig,
        belowname: BelownameObjectiveConfig,
    ) {
        self.playerlist = playerlist;
        self.belowname = belowname;
    }

    pub fn is_visible(&self, viewer: PlayerId) -> bool {
        self.playerlist_rendered.contains_key(&viewer)
            || self.belowname_rendered.contains_key(&viewer)
    }

    pub fn refresh_player(
        &mut self,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();

        let next_playerlist =
            self.desired_playerlist(viewer, now_ms, placeholders, animations, ctx);
        packets.extend(diff_objective(
            viewer.id,
            ObjectiveSlot::PlayerList,
            &mut self.playerlist_rendered,
            next_playerlist,
        ));

        let next_belowname = self.desired_belowname(viewer, now_ms, placeholders, animations, ctx);
        packets.extend(diff_objective(
            viewer.id,
            ObjectiveSlot::BelowName,
            &mut self.belowname_rendered,
            next_belowname,
        ));

        packets
    }

    pub fn refresh_all(
        &mut self,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<TabPacket> {
        let active: Vec<PlayerId> = ctx.players.keys().copied().collect();
        let stale: Vec<PlayerId> = self
            .playerlist_rendered
            .keys()
            .chain(self.belowname_rendered.keys())
            .copied()
            .filter(|id| !ctx.players.contains_key(id))
            .collect();

        let mut packets = Vec::new();
        for viewer in stale {
            packets.extend(self.remove_player(viewer));
        }
        for player in &active {
            if let Some(viewer) = ctx.players.get(player) {
                packets.extend(self.refresh_player(viewer, now_ms, placeholders, animations, ctx));
            }
        }
        packets
    }

    pub fn remove_player(&mut self, viewer: PlayerId) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        if self.playerlist_rendered.remove(&viewer).is_some() {
            packets.extend(hide_objective(viewer, ObjectiveSlot::PlayerList));
        }
        if self.belowname_rendered.remove(&viewer).is_some() {
            packets.extend(hide_objective(viewer, ObjectiveSlot::BelowName));
        }
        packets
    }

    fn desired_playerlist(
        &self,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<RenderedObjective> {
        let cfg = &self.playerlist;
        if !cfg.enabled || is_disabled(cfg.disable_condition.as_deref(), viewer, placeholders, ctx)
        {
            return None;
        }
        Some(render_objective(
            viewer,
            &cfg.title,
            &cfg.value,
            cfg.fancy_value.as_deref(),
            None,
            cfg.render_type,
            now_ms,
            placeholders,
            animations,
            ctx,
        ))
    }

    fn desired_belowname(
        &self,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<RenderedObjective> {
        let cfg = &self.belowname;
        if !cfg.enabled || is_disabled(cfg.disable_condition.as_deref(), viewer, placeholders, ctx)
        {
            return None;
        }
        Some(render_objective(
            viewer,
            &cfg.title,
            &cfg.value,
            cfg.fancy_value.as_deref(),
            cfg.fancy_value_default.as_deref(),
            RenderType::Integer,
            now_ms,
            placeholders,
            animations,
            ctx,
        ))
    }
}

fn is_disabled(
    condition: Option<&str>,
    viewer: &PlayerSnapshot,
    placeholders: &PlaceholderRegistry,
    ctx: &PlaceholderContext<'_>,
) -> bool {
    condition
        .is_some_and(|cond| placeholders.evaluate_condition(cond, Some(viewer), Some(viewer), ctx))
}

#[allow(clippy::too_many_arguments)]
fn render_objective(
    viewer: &PlayerSnapshot,
    title: &str,
    value: &str,
    fancy_value: Option<&str>,
    fancy_default: Option<&str>,
    render_type: RenderType,
    now_ms: u64,
    placeholders: &PlaceholderRegistry,
    animations: &AnimationEngine,
    ctx: &PlaceholderContext<'_>,
) -> RenderedObjective {
    let rendered_title = render_text(
        title,
        viewer,
        Some(viewer),
        now_ms,
        placeholders,
        animations,
        ctx,
    );
    let default_format = fancy_default
        .map(|raw| {
            render_text(
                raw,
                viewer,
                Some(viewer),
                now_ms,
                placeholders,
                animations,
                ctx,
            )
        })
        .filter(|formatted| !formatted.is_empty());

    let mut entries = BTreeMap::new();
    for target in ctx.players.values() {
        let raw_value = render_text(
            value,
            viewer,
            Some(target),
            now_ms,
            placeholders,
            animations,
            ctx,
        );
        let formatted = fancy_value
            .map(|raw| {
                render_text(
                    raw,
                    viewer,
                    Some(target),
                    now_ms,
                    placeholders,
                    animations,
                    ctx,
                )
            })
            .filter(|formatted| !formatted.is_empty());
        entries.insert(
            target.id,
            RenderedEntry {
                holder: target.name.clone(),
                score: parse_value(&raw_value),
                number_format: formatted.or_else(|| default_format.clone()),
            },
        );
    }

    RenderedObjective {
        title: rendered_title,
        render_type,
        entries,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_text(
    raw: &str,
    viewer: &PlayerSnapshot,
    target: Option<&PlayerSnapshot>,
    now_ms: u64,
    placeholders: &PlaceholderRegistry,
    animations: &AnimationEngine,
    ctx: &PlaceholderContext<'_>,
) -> String {
    let animated = animations.resolve_text(raw, now_ms);
    let resolved = placeholders.resolve_text(&animated, Some(viewer), target, ctx);
    format_text(&resolved)
}

fn parse_value(raw: &str) -> i32 {
    let trimmed = raw.trim();
    if let Ok(value) = trimmed.parse::<i32>() {
        return value;
    }
    trimmed
        .parse::<f64>()
        .map(|value| value.round() as i32)
        .unwrap_or(0)
}

fn diff_objective(
    viewer: PlayerId,
    slot: ObjectiveSlot,
    state: &mut BTreeMap<PlayerId, RenderedObjective>,
    next: Option<RenderedObjective>,
) -> Vec<TabPacket> {
    let previous = state.get(&viewer).cloned();
    match (previous, next) {
        (None, None) => Vec::new(),
        (None, Some(next)) => {
            let mut packets = vec![
                TabPacket::Scoreboard {
                    viewer,
                    action: ScoreboardAction::CreateObjective {
                        name: slot.objective_name().to_string(),
                        title: next.title.clone(),
                        render_type: next.render_type,
                    },
                },
                TabPacket::Scoreboard {
                    viewer,
                    action: slot.display(Some(slot.objective_name().to_string())),
                },
            ];
            for entry in next.entries.values() {
                packets.push(set_score(viewer, slot, entry));
            }
            state.insert(viewer, next);
            packets
        }
        (Some(_), None) => {
            state.remove(&viewer);
            hide_objective(viewer, slot)
        }
        (Some(previous), Some(next)) => {
            let mut packets = Vec::new();
            if previous.title != next.title || previous.render_type != next.render_type {
                packets.push(TabPacket::Scoreboard {
                    viewer,
                    action: ScoreboardAction::UpdateObjective {
                        name: slot.objective_name().to_string(),
                        title: next.title.clone(),
                        render_type: next.render_type,
                    },
                });
            }
            for (target, entry) in &next.entries {
                if previous.entries.get(target) != Some(entry) {
                    packets.push(set_score(viewer, slot, entry));
                }
            }
            for (target, entry) in &previous.entries {
                if !next.entries.contains_key(target) {
                    packets.push(TabPacket::Scoreboard {
                        viewer,
                        action: ScoreboardAction::ResetScore {
                            objective: slot.objective_name().to_string(),
                            holder: entry.holder.clone(),
                        },
                    });
                }
            }
            state.insert(viewer, next);
            packets
        }
    }
}

fn set_score(viewer: PlayerId, slot: ObjectiveSlot, entry: &RenderedEntry) -> TabPacket {
    TabPacket::Scoreboard {
        viewer,
        action: ScoreboardAction::SetScore {
            objective: slot.objective_name().to_string(),
            holder: entry.holder.clone(),
            score: entry.score,
            display_name: None,
            number_format: entry.number_format.clone(),
        },
    }
}

fn hide_objective(viewer: PlayerId, slot: ObjectiveSlot) -> Vec<TabPacket> {
    vec![
        TabPacket::Scoreboard {
            viewer,
            action: slot.display(None),
        },
        TabPacket::Scoreboard {
            viewer,
            action: ScoreboardAction::RemoveObjective {
                name: slot.objective_name().to_string(),
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;
    use std::collections::BTreeSet;

    fn sample_player(id: u128, name: &str, world: &str, group: &str, ping: i32) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "lobby".to_string(),
            primary_group: group.to_string(),
            permissions: BTreeSet::new(),
            ping_ms: ping,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    fn configs() -> (PlayerlistObjectiveConfig, BelownameObjectiveConfig) {
        let playerlist = PlayerlistObjectiveConfig {
            enabled: true,
            value: "%ping%".to_string(),
            title: "&bPing".to_string(),
            render_type: RenderType::Integer,
            fancy_value: Some("&e%ping%ms".to_string()),
            disable_condition: Some("%world%=disabled".to_string()),
        };
        let belowname = BelownameObjectiveConfig {
            enabled: true,
            value: "%health%".to_string(),
            title: "&cHealth".to_string(),
            fancy_value: Some("&c%health%".to_string()),
            fancy_value_default: Some("&7--".to_string()),
            disable_condition: None,
        };
        (playerlist, belowname)
    }

    #[test]
    fn playerlist_objective_renders_numeric_and_fancy_scores() {
        let (playerlist, belowname) = configs();
        let mut belowname = belowname;
        belowname.enabled = false;
        let mut mgr = ObjectivesManager::new(playerlist, belowname);

        let alice = sample_player(1, "Alice", "world", "default", 42);
        let bob = sample_player(2, "Bob", "world", "default", 7);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let packets = mgr.refresh_player(&alice, 0, &placeholders, &animations, &ctx);
        assert_eq!(
            packets[0],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::CreateObjective {
                    name: PLAYERLIST_OBJECTIVE_NAME.to_string(),
                    title: "§bPing".to_string(),
                    render_type: RenderType::Integer,
                },
            }
        );
        assert_eq!(
            packets[1],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::DisplayPlayerList {
                    objective: Some(PLAYERLIST_OBJECTIVE_NAME.to_string()),
                },
            }
        );
        assert_eq!(
            packets[2],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::SetScore {
                    objective: PLAYERLIST_OBJECTIVE_NAME.to_string(),
                    holder: "Alice".to_string(),
                    score: 42,
                    display_name: None,
                    number_format: Some("§e42ms".to_string()),
                },
            }
        );
        assert_eq!(packets.len(), 4);

        let unchanged = mgr.refresh_player(&alice, 10, &placeholders, &animations, &ctx);
        assert!(unchanged.is_empty());

        let mut updated = alice.clone();
        updated.health = 8;
        players.insert(updated.id, updated.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let diff = mgr.refresh_player(&updated, 20, &placeholders, &animations, &ctx2);
        assert!(diff.is_empty(), "{diff:?}");
        assert_eq!(
            mgr.playerlist_rendered[&alice.id].entries[&alice.id].score,
            42
        );
    }

    #[test]
    fn playerlist_objective_hearts_render_type_and_disable_condition() {
        let (mut playerlist, mut belowname) = configs();
        playerlist.render_type = RenderType::Hearts;
        playerlist.value = "%health%".to_string();
        playerlist.fancy_value = None;
        belowname.enabled = false;
        let mut mgr = ObjectivesManager::new(playerlist, belowname);

        let alice = sample_player(1, "Alice", "world", "default", 30);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();

        let ctx = PlaceholderContext::new(&server, &players);
        let packets = mgr.refresh_player(&alice, 0, &placeholders, &animations, &ctx);
        assert!(matches!(
            packets[0],
            TabPacket::Scoreboard {
                action: ScoreboardAction::CreateObjective {
                    render_type: RenderType::Hearts,
                    ..
                },
                ..
            }
        ));
        assert!(matches!(
            &packets[2],
            TabPacket::Scoreboard {
                action: ScoreboardAction::SetScore {
                    score: 20,
                    number_format: None,
                    ..
                },
                ..
            }
        ));

        let mut moved = alice.clone();
        moved.world = "disabled".to_string();
        players.insert(moved.id, moved.clone());
        let ctx2 = PlaceholderContext::new(&server, &players);
        let disabled = mgr.refresh_player(&moved, 10, &placeholders, &animations, &ctx2);
        assert_eq!(
            disabled,
            vec![
                TabPacket::Scoreboard {
                    viewer: alice.id,
                    action: ScoreboardAction::DisplayPlayerList { objective: None },
                },
                TabPacket::Scoreboard {
                    viewer: alice.id,
                    action: ScoreboardAction::RemoveObjective {
                        name: PLAYERLIST_OBJECTIVE_NAME.to_string(),
                    },
                }
            ]
        );
        assert!(!mgr.is_visible(alice.id));
    }

    #[test]
    fn belowname_objective_uses_title_and_fancy_default() {
        let (playerlist, mut belowname) = configs();
        let mut playerlist = playerlist;
        playerlist.enabled = false;
        belowname.fancy_value = None;
        let mut mgr = ObjectivesManager::new(playerlist, belowname);

        let alice = sample_player(1, "Alice", "world", "default", 10);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();
        let ctx = PlaceholderContext::new(&server, &players);

        let packets = mgr.refresh_player(&alice, 0, &placeholders, &animations, &ctx);
        assert_eq!(
            packets[0],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::CreateObjective {
                    name: BELOWNAME_OBJECTIVE_NAME.to_string(),
                    title: "§cHealth".to_string(),
                    render_type: RenderType::Integer,
                },
            }
        );
        assert_eq!(
            packets[1],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::DisplayBelowName {
                    objective: Some(BELOWNAME_OBJECTIVE_NAME.to_string()),
                },
            }
        );
        assert!(matches!(
            &packets[2],
            TabPacket::Scoreboard {
                action: ScoreboardAction::SetScore {
                    score: 20,
                    number_format: Some(format),
                    ..
                },
                ..
            } if format == "§7--"
        ));
    }

    #[test]
    fn objectives_reset_stale_scores_and_remove_on_quit() {
        let (playerlist, mut belowname) = configs();
        belowname.enabled = false;
        let mut mgr = ObjectivesManager::new(playerlist, belowname);

        let alice = sample_player(1, "Alice", "world", "default", 10);
        let bob = sample_player(2, "Bob", "world", "default", 20);
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();
        let ctx = PlaceholderContext::new(&server, &players);
        let _ = mgr.refresh_player(&alice, 0, &placeholders, &animations, &ctx);

        players.remove(&bob.id);
        let ctx2 = PlaceholderContext::new(&server, &players);
        let diff = mgr.refresh_all(10, &placeholders, &animations, &ctx2);
        assert!(diff.contains(&TabPacket::Scoreboard {
            viewer: alice.id,
            action: ScoreboardAction::ResetScore {
                objective: PLAYERLIST_OBJECTIVE_NAME.to_string(),
                holder: "Bob".to_string(),
            },
        }));

        let removed = mgr.remove_player(alice.id);
        assert_eq!(removed.len(), 2);
        assert_eq!(
            removed[0],
            TabPacket::Scoreboard {
                viewer: alice.id,
                action: ScoreboardAction::DisplayPlayerList { objective: None },
            }
        );
        assert!(matches!(
            removed[1],
            TabPacket::Scoreboard {
                action: ScoreboardAction::RemoveObjective { .. },
                ..
            }
        ));
    }
}
