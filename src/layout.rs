//! Custom tablist layout: 80 slots, column/row direction, fixed slots, conditional
//! player groups, and overflow `remaining-players-text`.

use std::collections::BTreeMap;

use crate::animation::AnimationEngine;
use crate::config::{LayoutConfig, LayoutDefinition, LayoutDirection};
use crate::format::format_text;
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot};

pub const LAYOUT_SLOT_COUNT: usize = 80;

/// A single resolved tablist slot in a layout plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutSlot {
    pub slot: usize,
    pub text: String,
    pub skin: String,
    pub ping: i32,
    pub player: Option<PlayerId>,
}

/// The resolved layout for one viewer, ordered by display slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutPlan {
    pub layout: String,
    pub slots: Vec<LayoutSlot>,
}

pub fn translate_slot(direction: LayoutDirection, slot: usize) -> usize {
    match direction {
        LayoutDirection::Columns => slot,
        LayoutDirection::Rows => {
            if slot == 0 {
                return 0;
            }
            let within_column = (slot - 1) % 4;
            within_column * 20 + (slot - 1 - within_column) / 4 + 1
        }
    }
}

/// Resolves fixed slots and player groups into a deterministic per-viewer layout plan.
#[derive(Debug, Clone)]
pub struct LayoutManager {
    config: LayoutConfig,
    plans: BTreeMap<PlayerId, LayoutPlan>,
}

impl LayoutManager {
    pub fn new(config: LayoutConfig) -> Self {
        Self {
            config,
            plans: BTreeMap::new(),
        }
    }

    pub fn config(&self) -> &LayoutConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: LayoutConfig) {
        self.config = config;
        self.plans
            .retain(|_, plan| self.config.layouts.contains_key(&plan.layout));
    }

    pub fn plan(&self, viewer: PlayerId) -> Option<&LayoutPlan> {
        self.plans.get(&viewer)
    }

    pub fn select_layout<'a>(
        &'a self,
        viewer: &PlayerSnapshot,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<(&'a str, &'a LayoutDefinition)> {
        if !self.config.enabled {
            return None;
        }
        self.config.layouts.iter().find_map(|(name, def)| {
            let matches = match &def.condition {
                None => true,
                Some(cond) if cond.trim().is_empty() => true,
                Some(cond) => {
                    placeholders.evaluate_condition(cond, Some(viewer), Some(viewer), ctx)
                }
            };
            matches.then_some((name.as_str(), def))
        })
    }

    pub fn build_plan(
        &self,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<LayoutPlan> {
        let (name, def) = self.select_layout(viewer, placeholders, ctx)?;
        let mut slots: BTreeMap<usize, LayoutSlot> = BTreeMap::new();

        for raw in &def.fixed_slots {
            if let Some(slot) =
                self.parse_fixed_slot(raw, viewer, now_ms, placeholders, animations, ctx)
            {
                slots.entry(slot.slot).or_insert(slot);
            }
        }

        let mut remaining: Vec<&PlayerSnapshot> = ctx
            .players
            .values()
            .filter(|player| !player.vanished)
            .collect();
        remaining.sort_by(|a, b| a.name.cmp(&b.name));

        // Unconditional groups must run last so conditional groups get first pick.
        let mut groups: Vec<&crate::config::LayoutGroupDefinition> = def.groups.values().collect();
        groups.sort_by_key(|group| {
            group
                .condition
                .as_deref()
                .is_none_or(|condition| condition.trim().is_empty())
        });

        for group in groups {
            let group_slots = expand_slot_ranges(&group.slots);
            if group_slots.is_empty() {
                continue;
            }
            let eligible: Vec<&PlayerSnapshot> = remaining
                .iter()
                .copied()
                .filter(|player| {
                    group_matches(
                        group.condition.as_deref(),
                        viewer,
                        player,
                        placeholders,
                        ctx,
                    )
                })
                .collect();
            remaining.retain(|player| !eligible.iter().any(|matched| matched.id == player.id));

            for (index, configured) in group_slots.iter().enumerate() {
                let position = translate_slot(self.config.direction, *configured);
                if slots.contains_key(&position) {
                    continue;
                }
                let is_last = index + 1 == group_slots.len();
                let overflow = self.config.enable_remaining_players_text
                    && is_last
                    && eligible.len() > group_slots.len();
                let slot = if overflow {
                    LayoutSlot {
                        slot: position,
                        text: self
                            .config
                            .remaining_players_text
                            .replace("%s", &(eligible.len() - group_slots.len() + 1).to_string()),
                        skin: self.config.default_skin.clone(),
                        ping: self.config.empty_slot_ping_value,
                        player: None,
                    }
                } else if let Some(player) = eligible.get(index) {
                    LayoutSlot {
                        slot: position,
                        text: player.name.clone(),
                        skin: self.config.default_skin.clone(),
                        ping: player.ping_ms,
                        player: Some(player.id),
                    }
                } else {
                    LayoutSlot {
                        slot: position,
                        text: String::new(),
                        skin: self.config.default_skin.clone(),
                        ping: self.config.empty_slot_ping_value,
                        player: None,
                    }
                };
                slots.insert(position, slot);
                if overflow {
                    break;
                }
            }
        }

        Some(LayoutPlan {
            layout: name.to_string(),
            slots: slots.into_values().collect(),
        })
    }

    pub fn refresh_player(
        &mut self,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<LayoutPlan> {
        let next = self.build_plan(viewer, now_ms, placeholders, animations, ctx);
        let previous = self.plans.get(&viewer.id).cloned();
        match (previous, next) {
            (None, None) => None,
            (Some(prev), Some(next)) if prev == next => None,
            (_, Some(next)) => {
                self.plans.insert(viewer.id, next.clone());
                Some(next)
            }
            (Some(_), None) => {
                self.plans.remove(&viewer.id);
                None
            }
        }
    }

    pub fn refresh_all(
        &mut self,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<(PlayerId, LayoutPlan)> {
        let active: Vec<PlayerId> = ctx.players.keys().copied().collect();
        self.plans.retain(|id, _| ctx.players.contains_key(id));

        let mut changed = Vec::new();
        for player in &active {
            if let Some(viewer) = ctx.players.get(player)
                && let Some(plan) =
                    self.refresh_player(viewer, now_ms, placeholders, animations, ctx)
            {
                changed.push((viewer.id, plan));
            }
        }
        changed
    }

    pub fn remove_player(&mut self, viewer: PlayerId) {
        self.plans.remove(&viewer);
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_fixed_slot(
        &self,
        raw: &str,
        viewer: &PlayerSnapshot,
        now_ms: u64,
        placeholders: &PlaceholderRegistry,
        animations: &AnimationEngine,
        ctx: &PlaceholderContext<'_>,
    ) -> Option<LayoutSlot> {
        let parts: Vec<&str> = raw.split('|').collect();
        if parts.len() < 2 {
            return None;
        }
        let configured: usize = parts[0].trim().parse().ok()?;
        if !(1..=LAYOUT_SLOT_COUNT).contains(&configured) {
            return None;
        }
        let text = render_text(parts[1], viewer, now_ms, placeholders, animations, ctx);
        let skin = parts
            .get(2)
            .map(|skin| skin.trim())
            .filter(|skin| !skin.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.config.default_skin.clone());
        let ping = parts
            .get(3)
            .map(|ping| ping.trim())
            .filter(|ping| !ping.is_empty())
            .map(|ping| {
                let resolved = render_text(ping, viewer, now_ms, placeholders, animations, ctx);
                resolved
                    .trim()
                    .parse::<i32>()
                    .unwrap_or(self.config.empty_slot_ping_value)
            })
            .unwrap_or(self.config.empty_slot_ping_value);
        Some(LayoutSlot {
            slot: translate_slot(self.config.direction, configured),
            text,
            skin,
            ping,
            player: None,
        })
    }
}

fn group_matches(
    condition: Option<&str>,
    viewer: &PlayerSnapshot,
    player: &PlayerSnapshot,
    placeholders: &PlaceholderRegistry,
    ctx: &PlaceholderContext<'_>,
) -> bool {
    match condition {
        None => true,
        Some(cond) if cond.trim().is_empty() => true,
        Some(cond) => placeholders.evaluate_condition(cond, Some(viewer), Some(player), ctx),
    }
}

fn expand_slot_ranges(entries: &[String]) -> Vec<usize> {
    let mut slots = Vec::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        match entry.split_once('-') {
            Some((from, to)) => {
                if let (Ok(from), Ok(to)) = (from.trim().parse(), to.trim().parse()) {
                    for slot in from..=to {
                        push_slot(&mut slots, slot);
                    }
                }
            }
            None => {
                if let Ok(slot) = entry.parse() {
                    push_slot(&mut slots, slot);
                }
            }
        }
    }
    slots
}

fn push_slot(slots: &mut Vec<usize>, slot: usize) {
    if (1..=LAYOUT_SLOT_COUNT).contains(&slot) && !slots.contains(&slot) {
        slots.push(slot);
    }
}

fn render_text(
    raw: &str,
    viewer: &PlayerSnapshot,
    now_ms: u64,
    placeholders: &PlaceholderRegistry,
    animations: &AnimationEngine,
    ctx: &PlaceholderContext<'_>,
) -> String {
    let animated = animations.resolve_text(raw, now_ms);
    let resolved = placeholders.resolve_text(&animated, Some(viewer), Some(viewer), ctx);
    format_text(&resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;
    use crate::config::LayoutGroupDefinition;
    use std::collections::BTreeSet;

    fn sample_player(id: u128, name: &str, world: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "lobby".to_string(),
            primary_group: group.to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 20 + id as i32,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    fn config() -> LayoutConfig {
        let mut groups = BTreeMap::new();
        groups.insert(
            "staff".to_string(),
            LayoutGroupDefinition {
                condition: Some("%group%=admin".to_string()),
                slots: vec!["2-4".to_string()],
            },
        );
        groups.insert(
            "players".to_string(),
            LayoutGroupDefinition {
                condition: None,
                slots: vec!["5-6".to_string()],
            },
        );
        let mut layouts = BTreeMap::new();
        layouts.insert(
            "default".to_string(),
            LayoutDefinition {
                condition: None,
                fixed_slots: vec![
                    "1|&bSunrise|mineskin:1|1000".to_string(),
                    "8|&7Store|mineskin:2|42".to_string(),
                ],
                groups,
            },
        );
        LayoutConfig {
            enabled: true,
            direction: LayoutDirection::Columns,
            default_skin: "mineskin:default".to_string(),
            enable_remaining_players_text: true,
            remaining_players_text: "... and %s more".to_string(),
            empty_slot_ping_value: 1000,
            layouts,
        }
    }

    #[test]
    fn columns_and_rows_direction_translate_slots() {
        assert_eq!(translate_slot(LayoutDirection::Columns, 1), 1);
        assert_eq!(translate_slot(LayoutDirection::Columns, 80), 80);
        assert_eq!(translate_slot(LayoutDirection::Rows, 1), 1);
        assert_eq!(translate_slot(LayoutDirection::Rows, 2), 21);
        assert_eq!(translate_slot(LayoutDirection::Rows, 3), 41);
        assert_eq!(translate_slot(LayoutDirection::Rows, 4), 61);
        assert_eq!(translate_slot(LayoutDirection::Rows, 5), 2);
        assert_eq!(translate_slot(LayoutDirection::Rows, 77), 20);
        assert_eq!(translate_slot(LayoutDirection::Rows, 80), 80);
        assert_eq!(translate_slot(LayoutDirection::Rows, 0), 0);
    }

    #[test]
    fn fixed_slots_and_group_ranges_build_slot_plan() {
        let mgr = LayoutManager::new(config());
        let alice = sample_player(1, "Alice", "world", "admin");
        let bob = sample_player(2, "Bob", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();
        let ctx = PlaceholderContext::new(&server, &players);

        let plan = mgr
            .build_plan(&alice, 0, &placeholders, &animations, &ctx)
            .expect("layout should match");
        assert_eq!(plan.layout, "default");

        let slot = |position: usize| plan.slots.iter().find(|s| s.slot == position).unwrap();
        assert_eq!(slot(1).text, "§bSunrise");
        assert_eq!(slot(1).skin, "mineskin:1");
        assert_eq!(slot(1).ping, 1000);
        assert_eq!(slot(2).player, Some(alice.id));
        assert_eq!(slot(2).text, "Alice");
        assert_eq!(slot(8).text, "§7Store");
        assert_eq!(slot(8).ping, 42);
        assert_eq!(slot(5).player, Some(bob.id));
        assert_eq!(slot(6).text, "");
        assert_eq!(plan.slots.len(), 7);
    }

    #[test]
    fn remaining_players_text_uses_last_group_slot() {
        let mut cfg = config();
        cfg.layouts.get_mut("default").unwrap().groups.insert(
            "players".to_string(),
            LayoutGroupDefinition {
                condition: None,
                slots: vec!["5-6".to_string()],
            },
        );
        let mgr = LayoutManager::new(cfg);
        let alice = sample_player(1, "Alice", "world", "admin");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        for id in 2..=6 {
            let player = sample_player(id, &format!("Player{id}"), "world", "default");
            players.insert(player.id, player);
        }
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();
        let ctx = PlaceholderContext::new(&server, &players);

        let plan = mgr
            .build_plan(&alice, 0, &placeholders, &animations, &ctx)
            .unwrap();
        let slot = |position: usize| plan.slots.iter().find(|s| s.slot == position).unwrap();
        assert_eq!(slot(5).text, "Player2");
        assert_eq!(slot(6).text, "... and 4 more");
        assert_eq!(slot(6).player, None);
    }

    #[test]
    fn layout_display_condition_and_disabled_config() {
        let mut cfg = config();
        cfg.layouts.insert(
            "admin".to_string(),
            LayoutDefinition {
                condition: Some("%group%=admin".to_string()),
                fixed_slots: vec!["1|&cAdmin".to_string()],
                groups: BTreeMap::new(),
            },
        );
        let mut mgr = LayoutManager::new(cfg);
        let alice = sample_player(1, "Alice", "world", "admin");
        let bob = sample_player(2, "Bob", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        let server = ServerSnapshot::default();
        let placeholders = PlaceholderRegistry::with_builtins();
        let animations = AnimationEngine::new();
        let ctx = PlaceholderContext::new(&server, &players);

        let admin_plan = mgr
            .build_plan(&alice, 0, &placeholders, &animations, &ctx)
            .unwrap();
        assert_eq!(admin_plan.layout, "admin");
        let default_plan = mgr
            .build_plan(&bob, 0, &placeholders, &animations, &ctx)
            .unwrap();
        assert_eq!(default_plan.layout, "default");

        let changed = mgr.refresh_all(0, &placeholders, &animations, &ctx);
        assert_eq!(changed.len(), 2);
        let repeat = mgr.refresh_all(10, &placeholders, &animations, &ctx);
        assert!(repeat.is_empty());

        let mut disabled = mgr.config().clone();
        disabled.enabled = false;
        mgr.update_config(disabled);
        assert!(
            mgr.build_plan(&alice, 0, &placeholders, &animations, &ctx)
                .is_none()
        );
    }
}
