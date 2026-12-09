//! Tablist header & footer design selection, animation resolution, and diffed packet emission.

use std::collections::BTreeMap;

use crate::animation::AnimationEngine;
use crate::config::{HeaderFooterConfig, HeaderFooterDesign};
use crate::format::{FormatOptions, format_text_with_options};
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot, TabPacket};

#[derive(Debug, Default, Clone)]
pub struct HeaderFooterManager {
    last_sent: BTreeMap<PlayerId, (String, String)>,
}

impl HeaderFooterManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select_design<'a>(
        viewer: &PlayerSnapshot,
        config: &'a HeaderFooterConfig,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> (&'a [String], &'a [String]) {
        for design in config.designs.values() {
            if design_matches(design, viewer, placeholders, ctx) {
                return (&design.header, &design.footer);
            }
        }
        if let Some(design) = config.per_server.get(&viewer.server)
            && design_matches(design, viewer, placeholders, ctx)
        {
            return (&design.header, &design.footer);
        }
        if let Some(design) = config.per_world.get(&viewer.world)
            && design_matches(design, viewer, placeholders, ctx)
        {
            return (&design.header, &design.footer);
        }
        (&config.header, &config.footer)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_for_player(
        &mut self,
        viewer: &PlayerSnapshot,
        config: &HeaderFooterConfig,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
        minimessage_support: bool,
    ) -> Option<TabPacket> {
        let disabled = !config.enabled
            || config.disable_condition.as_deref().is_some_and(|cond| {
                placeholders.evaluate_condition(cond, Some(viewer), Some(viewer), ctx)
            });

        let (header, footer) = if disabled {
            if !self.last_sent.contains_key(&viewer.id) {
                return None;
            }
            (String::new(), String::new())
        } else {
            let (raw_header, raw_footer) = Self::select_design(viewer, config, placeholders, ctx);
            let opts = FormatOptions {
                minimessage: minimessage_support,
                ..FormatOptions::default()
            };
            let header = render_lines(
                raw_header,
                viewer,
                animations,
                placeholders,
                ctx,
                now_ms,
                opts,
            );
            let footer = render_lines(
                raw_footer,
                viewer,
                animations,
                placeholders,
                ctx,
                now_ms,
                opts,
            );
            (header, footer)
        };

        if let Some(prev) = self.last_sent.get(&viewer.id)
            && prev.0 == header
            && prev.1 == footer
        {
            return None;
        }

        if disabled {
            self.last_sent.remove(&viewer.id);
        } else {
            self.last_sent
                .insert(viewer.id, (header.clone(), footer.clone()));
        }

        Some(TabPacket::SetHeaderFooter {
            viewer: viewer.id,
            header,
            footer,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        players: &[&PlayerSnapshot],
        config: &HeaderFooterConfig,
        animations: &AnimationEngine,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        now_ms: u64,
        minimessage_support: bool,
    ) -> Vec<TabPacket> {
        let mut packets = Vec::new();
        for player in players {
            if let Some(pkt) = self.render_for_player(
                player,
                config,
                animations,
                placeholders,
                ctx,
                now_ms,
                minimessage_support,
            ) {
                packets.push(pkt);
            }
        }
        packets
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.last_sent.remove(&player);
    }

    pub fn invalidate_all(&mut self) {
        self.last_sent.clear();
    }
}

fn design_matches(
    design: &HeaderFooterDesign,
    viewer: &PlayerSnapshot,
    placeholders: &PlaceholderRegistry,
    ctx: &PlaceholderContext<'_>,
) -> bool {
    match design.display_condition.as_deref() {
        Some(cond) => placeholders.evaluate_condition(cond, Some(viewer), Some(viewer), ctx),
        None => true,
    }
}

fn render_lines(
    lines: &[String],
    viewer: &PlayerSnapshot,
    animations: &AnimationEngine,
    placeholders: &PlaceholderRegistry,
    ctx: &PlaceholderContext<'_>,
    now_ms: u64,
    opts: FormatOptions,
) -> String {
    let joined = lines.join("\n");
    let animated = animations.resolve_text(&joined, now_ms);
    let resolved = placeholders.resolve_text(&animated, Some(viewer), Some(viewer), ctx);
    format_text_with_options(&resolved, opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;
    use crate::animation::Animation;

    fn make_player(id: u128, name: &str, world: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "lobby".to_string(),
            primary_group: "default".to_string(),
            permissions: Default::default(),
            ping_ms: 15,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        }
    }

    #[test]
    fn selects_ordered_design_or_falls_back_to_default() {
        let p_nether = make_player(1, "Alex", "world_nether");
        let p_overworld = make_player(2, "Steve", "world");
        let mut players_map = BTreeMap::new();
        players_map.insert(p_nether.id, p_nether.clone());
        players_map.insert(p_overworld.id, p_overworld.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();
        let anims = AnimationEngine::new();

        let mut config = HeaderFooterConfig {
            enabled: true,
            header: vec!["Default Top".to_string(), "Line 2".to_string()],
            footer: vec!["Default Bottom".to_string()],
            disable_condition: None,
            per_world: BTreeMap::new(),
            per_server: BTreeMap::new(),
            designs: BTreeMap::new(),
        };
        config.designs.insert(
            "01_nether".to_string(),
            HeaderFooterDesign {
                display_condition: Some("%world%=world_nether".to_string()),
                header: vec!["&cNether".to_string()],
                footer: vec!["Hot".to_string()],
            },
        );

        let mut mgr = HeaderFooterManager::new();
        let pkt_nether = mgr
            .render_for_player(&p_nether, &config, &anims, &reg, &ctx, 0, true)
            .unwrap();
        assert_eq!(
            pkt_nether,
            TabPacket::SetHeaderFooter {
                viewer: p_nether.id,
                header: "§cNether".to_string(),
                footer: "Hot".to_string(),
            }
        );

        let pkt_overworld = mgr
            .render_for_player(&p_overworld, &config, &anims, &reg, &ctx, 0, true)
            .unwrap();
        assert_eq!(
            pkt_overworld,
            TabPacket::SetHeaderFooter {
                viewer: p_overworld.id,
                header: "Default Top\nLine 2".to_string(),
                footer: "Default Bottom".to_string(),
            }
        );
    }

    #[test]
    fn animation_tick_emits_packet_only_on_diff() {
        let player = make_player(1, "Alex", "world");
        let mut players_map = BTreeMap::new();
        players_map.insert(player.id, player.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();

        let mut anims = AnimationEngine::new();
        anims.register(
            "title",
            Animation::new(100, vec!["FrameA".to_string(), "FrameB".to_string()]).unwrap(),
        );

        let config = HeaderFooterConfig {
            enabled: true,
            header: vec!["%animation:title% - %player%".to_string()],
            footer: vec!["Online: %online%".to_string()],
            disable_condition: None,
            per_world: BTreeMap::new(),
            per_server: BTreeMap::new(),
            designs: BTreeMap::new(),
        };

        let mut mgr = HeaderFooterManager::new();
        let p0 = mgr.render_for_player(&player, &config, &anims, &reg, &ctx, 0, false);
        assert!(p0.is_some());

        // Same frame at 50ms -> deduplicated (no packet).
        let p50 = mgr.render_for_player(&player, &config, &anims, &reg, &ctx, 50, false);
        assert!(p50.is_none());

        // Next frame at 100ms -> emits updated packet.
        let p100 = mgr
            .render_for_player(&player, &config, &anims, &reg, &ctx, 100, false)
            .unwrap();
        assert_eq!(
            p100,
            TabPacket::SetHeaderFooter {
                viewer: player.id,
                header: "FrameB - Alex".to_string(),
                footer: "Online: 1".to_string(),
            }
        );
    }
}
