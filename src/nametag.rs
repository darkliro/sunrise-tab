//! Overhead nametag scoreboard team lifecycle, collision rules, and visibility toggles.

use std::collections::{BTreeMap, BTreeSet};

use crate::animation::AnimationEngine;
use crate::config::TabConfigBundle;
use crate::format::{FormatOptions, extract_last_color, format_text_with_options};
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{CollisionRule, NameTagVisibility, PlayerId, PlayerSnapshot, TabPacket, TeamAction};

#[derive(Debug, Clone, PartialEq, Eq)]
struct TeamState {
    name: String,
    prefix: String,
    suffix: String,
    color_code: Option<char>,
    collision: CollisionRule,
    visibility: NameTagVisibility,
    friendly_invisibles: bool,
    entity: String,
}

#[derive(Debug, Default, Clone)]
pub struct NametagManager {
    active_teams: BTreeMap<(PlayerId, PlayerId), TeamState>,
    collision_overrides: BTreeMap<PlayerId, CollisionRule>,
    hidden_nametags: BTreeSet<PlayerId>,
}

impl NametagManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_collision_override(&mut self, player: PlayerId, rule: Option<CollisionRule>) {
        match rule {
            Some(r) => {
                self.collision_overrides.insert(player, r);
            }
            None => {
                self.collision_overrides.remove(&player);
            }
        }
    }

    pub fn collision_override(&self, player: PlayerId) -> Option<CollisionRule> {
        self.collision_overrides.get(&player).copied()
    }

    pub fn set_nametag_hidden(&mut self, player: PlayerId, hidden: bool) {
        if hidden {
            self.hidden_nametags.insert(player);
        } else {
            self.hidden_nametags.remove(&player);
        }
    }

    pub fn toggle_nametag(&mut self, player: PlayerId) -> bool {
        if self.hidden_nametags.contains(&player) {
            self.hidden_nametags.remove(&player);
            false
        } else {
            self.hidden_nametags.insert(player);
            true
        }
    }

    pub fn is_nametag_hidden(&self, player: PlayerId) -> bool {
        self.hidden_nametags.contains(&player)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_pair(
        &mut self,
        viewer: &PlayerSnapshot,
        target: &PlayerSnapshot,
        team_name: &str,
        bundle: &TabConfigBundle,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
    ) -> Vec<TabPacket> {
        let cfg = &bundle.config.scoreboard_teams;
        let key = (viewer.id, target.id);
        let disabled = !cfg.enabled
            || cfg.disable_condition.as_deref().is_some_and(|cond| {
                placeholders.evaluate_condition(cond, Some(viewer), Some(target), ctx)
            });

        if disabled {
            return self.remove_pair(viewer.id, target.id).into_iter().collect();
        }

        let opts = FormatOptions {
            minimessage: bundle.config.components.minimessage_support,
            ..FormatOptions::default()
        };

        let raw_prefix = bundle.resolve_property(target, "tagprefix").unwrap_or("");
        let raw_suffix = bundle.resolve_property(target, "tagsuffix").unwrap_or("");

        let prefix = format_text_with_options(
            &placeholders.resolve_text(
                &animations.resolve_text(raw_prefix, now_ms),
                Some(viewer),
                Some(target),
                ctx,
            ),
            opts,
        );
        let suffix = format_text_with_options(
            &placeholders.resolve_text(
                &animations.resolve_text(raw_suffix, now_ms),
                Some(viewer),
                Some(target),
                ctx,
            ),
            opts,
        );
        let color_code = extract_last_color(&prefix);

        let collision =
            self.collision_overrides
                .get(&target.id)
                .copied()
                .unwrap_or(if cfg.enable_collision {
                    CollisionRule::Always
                } else {
                    CollisionRule::Never
                });

        let visibility = if cfg.invisible_nametags || self.hidden_nametags.contains(&target.id) {
            NameTagVisibility::Never
        } else {
            NameTagVisibility::Always
        };

        let desired = TeamState {
            name: team_name.to_string(),
            prefix,
            suffix,
            color_code,
            collision,
            visibility,
            friendly_invisibles: cfg.can_see_friendly_invisibles,
            entity: target.name.clone(),
        };

        let mut packets = Vec::new();
        match self.active_teams.get(&key) {
            None => {
                packets.push(TabPacket::Team {
                    viewer: viewer.id,
                    action: TeamAction::Create {
                        name: desired.name.clone(),
                        prefix: desired.prefix.clone(),
                        suffix: desired.suffix.clone(),
                        color_code: desired.color_code,
                        collision: desired.collision,
                        visibility: desired.visibility,
                        friendly_invisibles: desired.friendly_invisibles,
                        entities: vec![desired.entity.clone()],
                    },
                });
                self.active_teams.insert(key, desired);
            }
            Some(prev) if prev == &desired => {}
            Some(prev) if prev.name == desired.name => {
                if prev.prefix != desired.prefix
                    || prev.suffix != desired.suffix
                    || prev.color_code != desired.color_code
                    || prev.collision != desired.collision
                    || prev.visibility != desired.visibility
                    || prev.friendly_invisibles != desired.friendly_invisibles
                {
                    packets.push(TabPacket::Team {
                        viewer: viewer.id,
                        action: TeamAction::Update {
                            name: desired.name.clone(),
                            prefix: desired.prefix.clone(),
                            suffix: desired.suffix.clone(),
                            color_code: desired.color_code,
                            collision: desired.collision,
                            visibility: desired.visibility,
                            friendly_invisibles: desired.friendly_invisibles,
                        },
                    });
                }
                if prev.entity != desired.entity {
                    packets.push(TabPacket::Team {
                        viewer: viewer.id,
                        action: TeamAction::RemoveEntities {
                            name: desired.name.clone(),
                            entities: vec![prev.entity.clone()],
                        },
                    });
                    packets.push(TabPacket::Team {
                        viewer: viewer.id,
                        action: TeamAction::AddEntities {
                            name: desired.name.clone(),
                            entities: vec![desired.entity.clone()],
                        },
                    });
                }
                self.active_teams.insert(key, desired);
            }
            Some(prev) => {
                packets.push(TabPacket::Team {
                    viewer: viewer.id,
                    action: TeamAction::Remove {
                        name: prev.name.clone(),
                    },
                });
                packets.push(TabPacket::Team {
                    viewer: viewer.id,
                    action: TeamAction::Create {
                        name: desired.name.clone(),
                        prefix: desired.prefix.clone(),
                        suffix: desired.suffix.clone(),
                        color_code: desired.color_code,
                        collision: desired.collision,
                        visibility: desired.visibility,
                        friendly_invisibles: desired.friendly_invisibles,
                        entities: vec![desired.entity.clone()],
                    },
                });
                self.active_teams.insert(key, desired);
            }
        }

        packets
    }

    pub fn remove_pair(&mut self, viewer: PlayerId, target: PlayerId) -> Option<TabPacket> {
        self.active_teams
            .remove(&(viewer, target))
            .map(|prev| TabPacket::Team {
                viewer,
                action: TeamAction::Remove { name: prev.name },
            })
    }

    pub fn remove_player(&mut self, player: PlayerId) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        let keys: Vec<(PlayerId, PlayerId)> = self
            .active_teams
            .keys()
            .copied()
            .filter(|&(v, t)| v == player || t == player)
            .collect();
        for (viewer, target) in keys {
            if let Some(prev) = self.active_teams.remove(&(viewer, target)) {
                // Only emit Remove packets to other still-connected viewers.
                if viewer != player {
                    packets.push(TabPacket::Team {
                        viewer,
                        action: TeamAction::Remove { name: prev.name },
                    });
                }
            }
        }
        self.collision_overrides.remove(&player);
        self.hidden_nametags.remove(&player);
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;

    fn make_player(id: u128, name: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: "world".to_string(),
            server: "lobby".to_string(),
            primary_group: group.to_string(),
            permissions: Default::default(),
            ping_ms: 20,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    #[test]
    fn team_lifecycle_create_update_rename_and_remove() {
        let mut bundle = TabConfigBundle::default();
        bundle.config.scoreboard_teams.enabled = true;
        bundle.set_group_property("vip", None, "tagprefix", "&a[VIP] &b");
        bundle.set_group_property("vip", None, "tagsuffix", " &7*");

        let viewer = make_player(1, "Viewer", "default");
        let target = make_player(2, "Target", "vip");
        let mut players_map = BTreeMap::new();
        players_map.insert(viewer.id, viewer.clone());
        players_map.insert(target.id, target.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();
        let anims = AnimationEngine::new();

        let mut mgr = NametagManager::new();
        let created = mgr.sync_pair(
            &viewer,
            &target,
            "01_target",
            &bundle,
            &anims,
            &reg,
            &ctx,
            0,
        );
        assert_eq!(
            created,
            vec![TabPacket::Team {
                viewer: viewer.id,
                action: TeamAction::Create {
                    name: "01_target".to_string(),
                    prefix: "§a[VIP] §b".to_string(),
                    suffix: " §7*".to_string(),
                    color_code: Some('b'),
                    collision: CollisionRule::Always,
                    visibility: NameTagVisibility::Always,
                    friendly_invisibles: false,
                    entities: vec!["Target".to_string()],
                },
            }]
        );

        // No change -> no packets.
        assert!(
            mgr.sync_pair(
                &viewer,
                &target,
                "01_target",
                &bundle,
                &anims,
                &reg,
                &ctx,
                0
            )
            .is_empty()
        );

        // Toggle nametag + collision override -> Update packet.
        mgr.toggle_nametag(target.id);
        mgr.set_collision_override(target.id, Some(CollisionRule::Never));
        let updated = mgr.sync_pair(
            &viewer,
            &target,
            "01_target",
            &bundle,
            &anims,
            &reg,
            &ctx,
            0,
        );
        assert_eq!(
            updated,
            vec![TabPacket::Team {
                viewer: viewer.id,
                action: TeamAction::Update {
                    name: "01_target".to_string(),
                    prefix: "§a[VIP] §b".to_string(),
                    suffix: " §7*".to_string(),
                    color_code: Some('b'),
                    collision: CollisionRule::Never,
                    visibility: NameTagVisibility::Never,
                    friendly_invisibles: false,
                },
            }]
        );

        // Team name change -> Remove old + Create new.
        let renamed = mgr.sync_pair(
            &viewer,
            &target,
            "00_target",
            &bundle,
            &anims,
            &reg,
            &ctx,
            0,
        );
        assert_eq!(renamed.len(), 2);
        assert!(matches!(
            &renamed[0],
            TabPacket::Team {
                action: TeamAction::Remove { name },
                ..
            } if name == "01_target"
        ));
        assert!(matches!(
            &renamed[1],
            TabPacket::Team {
                action: TeamAction::Create { name, .. },
                ..
            } if name == "00_target"
        ));

        // Player disconnect -> Remove emitted to viewer.
        let removed = mgr.remove_player(target.id);
        assert_eq!(
            removed,
            vec![TabPacket::Team {
                viewer: viewer.id,
                action: TeamAction::Remove {
                    name: "00_target".to_string(),
                },
            }]
        );
    }
}
