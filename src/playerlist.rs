//! Tablist player name formatting, per-world visibility filtering, and ping spoofing.

use std::collections::BTreeMap;

use crate::animation::AnimationEngine;
use crate::config::{PerWorldPlayerlistConfig, PingSpoofConfig, TabConfigBundle};
use crate::format::{FormatOptions, format_text_with_options};
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot, TabPacket};

pub const BYPASS_PERMISSION: &str = "tab.bypass";
pub const PER_WORLD_BYPASS_PERMISSION: &str = "tab.perworldplayerlist.bypass";

#[derive(Debug, Default, Clone)]
pub struct PlayerListManager {
    last_display_names: BTreeMap<(PlayerId, PlayerId), String>,
    last_visibility: BTreeMap<(PlayerId, PlayerId), bool>,
    last_latency: BTreeMap<(PlayerId, PlayerId), i32>,
}

impl PlayerListManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn format_display_name(
        viewer: &PlayerSnapshot,
        target: &PlayerSnapshot,
        bundle: &TabConfigBundle,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
    ) -> String {
        let cfg = &bundle.config.tablist_name_formatting;
        let disabled = !cfg.enabled
            || cfg.disable_condition.as_deref().is_some_and(|cond| {
                placeholders.evaluate_condition(cond, Some(viewer), Some(target), ctx)
            });

        if disabled {
            return target.name.clone();
        }

        let prefix = bundle.resolve_property(target, "tabprefix").unwrap_or("");
        let custom_name = bundle
            .resolve_property(target, "customtabname")
            .filter(|s| !s.is_empty())
            .unwrap_or(&target.name);
        let suffix = bundle.resolve_property(target, "tabsuffix").unwrap_or("");

        let raw = format!("{prefix}{custom_name}{suffix}");
        let animated = animations.resolve_text(&raw, now_ms);
        let resolved = placeholders.resolve_text(&animated, Some(viewer), Some(target), ctx);
        let opts = FormatOptions {
            minimessage: bundle.config.components.minimessage_support,
            ..FormatOptions::default()
        };
        format_text_with_options(&resolved, opts)
    }

    pub fn can_see(
        viewer: &PlayerSnapshot,
        target: &PlayerSnapshot,
        config: &PerWorldPlayerlistConfig,
    ) -> bool {
        if viewer.id == target.id || !config.enabled {
            return true;
        }
        if config
            .ignore_effect_in_worlds
            .iter()
            .any(|w| w.eq_ignore_ascii_case(&viewer.world))
        {
            return true;
        }
        if config.allow_bypass_permission
            && (viewer.permissions.contains(BYPASS_PERMISSION)
                || viewer.permissions.contains(PER_WORLD_BYPASS_PERMISSION))
        {
            return true;
        }
        if viewer.world.eq_ignore_ascii_case(&target.world) {
            return true;
        }
        config.shared_playerlist_world_groups.values().any(|group| {
            let has_viewer = group.iter().any(|w| w.eq_ignore_ascii_case(&viewer.world));
            let has_target = group.iter().any(|w| w.eq_ignore_ascii_case(&target.world));
            has_viewer && has_target
        })
    }

    pub fn effective_ping(target: &PlayerSnapshot, ping_spoof: &PingSpoofConfig) -> i32 {
        if ping_spoof.enabled {
            ping_spoof.value
        } else {
            target.ping_ms
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_pair(
        &mut self,
        viewer: &PlayerSnapshot,
        target: &PlayerSnapshot,
        bundle: &TabConfigBundle,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        let key = (viewer.id, target.id);

        let visible = Self::can_see(viewer, target, &bundle.config.per_world_playerlist);
        if self.last_visibility.get(&key).copied() != Some(visible) {
            self.last_visibility.insert(key, visible);
            packets.push(TabPacket::SetTabVisibility {
                viewer: viewer.id,
                target: target.id,
                visible,
            });
        }

        let display_name = Self::format_display_name(
            viewer,
            target,
            bundle,
            animations,
            placeholders,
            ctx,
            now_ms,
        );
        if self.last_display_names.get(&key) != Some(&display_name) {
            self.last_display_names.insert(key, display_name.clone());
            packets.push(TabPacket::UpdateTabDisplayName {
                viewer: viewer.id,
                target: target.id,
                display_name,
            });
        }

        let ping_ms = Self::effective_ping(target, &bundle.config.ping_spoof);
        if self.last_latency.get(&key).copied() != Some(ping_ms) {
            self.last_latency.insert(key, ping_ms);
            packets.push(TabPacket::UpdateTabLatency {
                viewer: viewer.id,
                target: target.id,
                ping_ms,
            });
        }

        packets
    }

    pub fn tick(
        &mut self,
        players: &[&PlayerSnapshot],
        bundle: &TabConfigBundle,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        for viewer in players {
            for target in players {
                packets.extend(self.sync_pair(
                    viewer,
                    target,
                    bundle,
                    animations,
                    placeholders,
                    ctx,
                    now_ms,
                ));
            }
        }
        packets
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.last_display_names
            .retain(|&(v, t), _| v != player && t != player);
        self.last_visibility
            .retain(|&(v, t), _| v != player && t != player);
        self.last_latency
            .retain(|&(v, t), _| v != player && t != player);
    }

    pub fn invalidate_all(&mut self) {
        self.last_display_names.clear();
        self.last_visibility.clear();
        self.last_latency.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;

    fn make_player(id: u128, name: &str, world: &str, group: &str, ping_ms: i32) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "survival".to_string(),
            primary_group: group.to_string(),
            permissions: Default::default(),
            ping_ms,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    #[test]
    fn formats_display_name_with_properties_and_deduplicates() {
        let mut bundle = TabConfigBundle::default();
        bundle.config.tablist_name_formatting.enabled = true;
        bundle.set_group_property("admin", None, "tabprefix", "&c[Admin] ");
        bundle.set_group_property("admin", None, "tabsuffix", " &7(%ping%ms)");

        let p1 = make_player(1, "Alice", "world", "admin", 42);
        let mut players_map = BTreeMap::new();
        players_map.insert(p1.id, p1.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();
        let anims = AnimationEngine::new();

        let mut mgr = PlayerListManager::new();
        let first = mgr.sync_pair(&p1, &p1, &bundle, &anims, &reg, &ctx, 0);
        assert!(first.contains(&TabPacket::UpdateTabDisplayName {
            viewer: p1.id,
            target: p1.id,
            display_name: "§c[Admin] Alice §7(42ms)".to_string(),
        }));

        // No change on second sync -> empty diff.
        let second = mgr.sync_pair(&p1, &p1, &bundle, &anims, &reg, &ctx, 0);
        assert!(second.is_empty());
    }

    #[test]
    fn per_world_visibility_shared_groups_and_bypass() {
        let mut cfg = PerWorldPlayerlistConfig {
            enabled: true,
            allow_bypass_permission: true,
            ignore_effect_in_worlds: vec!["hub".to_string()],
            shared_playerlist_world_groups: BTreeMap::new(),
        };
        cfg.shared_playerlist_world_groups.insert(
            "survival".to_string(),
            vec!["world".to_string(), "world_nether".to_string()],
        );

        let p_world = make_player(1, "A", "world", "default", 10);
        let p_nether = make_player(2, "B", "world_nether", "default", 10);
        let p_creative = make_player(3, "C", "creative", "default", 10);
        let mut p_staff = make_player(4, "Staff", "creative", "admin", 10);
        p_staff.permissions.insert(BYPASS_PERMISSION.to_string());

        assert!(PlayerListManager::can_see(&p_world, &p_nether, &cfg));
        assert!(!PlayerListManager::can_see(&p_world, &p_creative, &cfg));
        assert!(PlayerListManager::can_see(&p_staff, &p_world, &cfg));
    }

    #[test]
    fn ping_spoof_overrides_reported_latency() {
        let mut bundle = TabConfigBundle::default();
        bundle.config.ping_spoof = PingSpoofConfig {
            enabled: true,
            value: 0,
        };

        let p1 = make_player(1, "Alice", "world", "default", 123);
        let mut players_map = BTreeMap::new();
        players_map.insert(p1.id, p1.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();
        let anims = AnimationEngine::new();

        let mut mgr = PlayerListManager::new();
        let pkts = mgr.sync_pair(&p1, &p1, &bundle, &anims, &reg, &ctx, 0);
        assert!(pkts.contains(&TabPacket::UpdateTabLatency {
            viewer: p1.id,
            target: p1.id,
            ping_ms: 0,
        }));

        bundle.config.ping_spoof.enabled = false;
        let pkts2 = mgr.sync_pair(&p1, &p1, &bundle, &anims, &reg, &ctx, 0);
        assert!(pkts2.contains(&TabPacket::UpdateTabLatency {
            viewer: p1.id,
            target: p1.id,
            ping_ms: 123,
        }));
    }
}
