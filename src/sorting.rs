//! Sorting engine and collision-free scoreboard team name encoder.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::ScoreboardTeamsConfig;
use crate::placeholder::{PlaceholderContext, PlaceholderRegistry};
use crate::{PlayerId, PlayerSnapshot, TabError};

const NUMERIC_WIDTH: usize = 20;
const NUMERIC_SCALE: f64 = 100.0;
const NUMERIC_OFFSET: i128 = 1_000_000_000_000_000_000;
const NUMERIC_MAX_ENCODED: u128 = 99_999_999_999_999_999_999;
const MAX_STRING_KEY_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SortingType {
    Groups(Vec<String>),
    Permissions(Vec<String>),
    PlaceholderList {
        placeholder: String,
        order: Vec<String>,
    },
    PlaceholderAToZ {
        placeholder: String,
    },
    PlaceholderZToA {
        placeholder: String,
    },
    PlaceholderHighToLow {
        placeholder: String,
    },
    PlaceholderLowToHigh {
        placeholder: String,
    },
}

impl SortingType {
    pub fn parse(spec: &str) -> Result<Self, TabError> {
        let trimmed = spec.trim();
        let (kind, rest) = trimmed.split_once(':').ok_or_else(|| {
            TabError::Config(format!("invalid sorting type specification: '{spec}'"))
        })?;
        let kind_upper = kind.trim().to_ascii_uppercase();
        let rest = rest.trim();

        match kind_upper.as_str() {
            "GROUPS" => Ok(Self::Groups(split_csv(rest))),
            "PERMISSIONS" => Ok(Self::Permissions(split_csv(rest))),
            "PLACEHOLDER" => {
                let (placeholder, values) = rest.split_once(':').ok_or_else(|| {
                    TabError::Config(format!(
                        "PLACEHOLDER sorting type requires '<placeholder>:<v1,v2,...>': '{spec}'"
                    ))
                })?;
                let placeholder = placeholder.trim().to_string();
                if placeholder.is_empty() {
                    return Err(TabError::Config(format!(
                        "PLACEHOLDER sorting type has empty placeholder: '{spec}'"
                    )));
                }
                Ok(Self::PlaceholderList {
                    placeholder,
                    order: split_csv(values),
                })
            }
            "PLACEHOLDER_A_TO_Z" => {
                if rest.is_empty() {
                    return Err(TabError::Config(format!(
                        "PLACEHOLDER_A_TO_Z requires a placeholder: '{spec}'"
                    )));
                }
                Ok(Self::PlaceholderAToZ {
                    placeholder: rest.to_string(),
                })
            }
            "PLACEHOLDER_Z_TO_A" => {
                if rest.is_empty() {
                    return Err(TabError::Config(format!(
                        "PLACEHOLDER_Z_TO_A requires a placeholder: '{spec}'"
                    )));
                }
                Ok(Self::PlaceholderZToA {
                    placeholder: rest.to_string(),
                })
            }
            "PLACEHOLDER_HIGH_TO_LOW" => {
                if rest.is_empty() {
                    return Err(TabError::Config(format!(
                        "PLACEHOLDER_HIGH_TO_LOW requires a placeholder: '{spec}'"
                    )));
                }
                Ok(Self::PlaceholderHighToLow {
                    placeholder: rest.to_string(),
                })
            }
            "PLACEHOLDER_LOW_TO_HIGH" => {
                if rest.is_empty() {
                    return Err(TabError::Config(format!(
                        "PLACEHOLDER_LOW_TO_HIGH requires a placeholder: '{spec}'"
                    )));
                }
                Ok(Self::PlaceholderLowToHigh {
                    placeholder: rest.to_string(),
                })
            }
            _ => Err(TabError::Config(format!("unknown sorting type: '{kind}'"))),
        }
    }

    pub fn encode(
        &self,
        player: &PlayerSnapshot,
        case_sensitive: bool,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> String {
        match self {
            Self::Groups(order) => {
                let idx = find_index(order, &player.primary_group, case_sensitive);
                encode_index(idx, order.len())
            }
            Self::Permissions(order) => {
                let idx = order
                    .iter()
                    .position(|perm| has_permission(player, perm, case_sensitive))
                    .unwrap_or(order.len());
                encode_index(idx, order.len())
            }
            Self::PlaceholderList { placeholder, order } => {
                let resolved =
                    placeholders.resolve_text(placeholder, Some(player), Some(player), ctx);
                let idx = find_index(order, &resolved, case_sensitive);
                encode_index(idx, order.len())
            }
            Self::PlaceholderAToZ { placeholder } => {
                let resolved =
                    placeholders.resolve_text(placeholder, Some(player), Some(player), ctx);
                encode_text_ascending(&resolved, case_sensitive)
            }
            Self::PlaceholderZToA { placeholder } => {
                let resolved =
                    placeholders.resolve_text(placeholder, Some(player), Some(player), ctx);
                encode_text_descending(&resolved, case_sensitive)
            }
            Self::PlaceholderHighToLow { placeholder } => {
                let resolved =
                    placeholders.resolve_text(placeholder, Some(player), Some(player), ctx);
                encode_number(&resolved, true)
            }
            Self::PlaceholderLowToHigh { placeholder } => {
                let resolved =
                    placeholders.resolve_text(placeholder, Some(player), Some(player), ctx);
                encode_number(&resolved, false)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SortingEngine {
    types: Vec<SortingType>,
    case_sensitive: bool,
    assigned_teams: BTreeMap<PlayerId, String>,
}

impl SortingEngine {
    pub fn new(types: Vec<SortingType>, case_sensitive: bool) -> Self {
        Self {
            types,
            case_sensitive,
            assigned_teams: BTreeMap::new(),
        }
    }

    pub fn from_config(config: &ScoreboardTeamsConfig) -> Result<Self, TabError> {
        let mut types = Vec::with_capacity(config.sorting_types.len());
        for spec in &config.sorting_types {
            types.push(SortingType::parse(spec)?);
        }
        Ok(Self::new(types, config.case_sensitive_sorting))
    }

    pub fn sorting_types(&self) -> &[SortingType] {
        &self.types
    }

    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub fn compute_base_key(
        &self,
        player: &PlayerSnapshot,
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> String {
        let mut key = String::new();
        for sorting_type in &self.types {
            key.push_str(&sorting_type.encode(player, self.case_sensitive, placeholders, ctx));
        }
        key
    }

    pub fn assign_team_names(
        &mut self,
        players: &[&PlayerSnapshot],
        placeholders: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> BTreeMap<PlayerId, String> {
        // Sort deterministically by (base_key, normalized_name, player_id) so tie-breaking is stable.
        let mut entries: Vec<(String, String, PlayerId)> = players
            .iter()
            .map(|p| {
                let base = self.compute_base_key(p, placeholders, ctx);
                let tie = if self.case_sensitive {
                    p.name.clone()
                } else {
                    p.name.to_ascii_lowercase()
                };
                (base, tie, p.id)
            })
            .collect();
        entries.sort();

        let mut used = BTreeSet::new();
        let mut result = BTreeMap::new();

        for (base, _tie, id) in entries {
            let mut candidate = base.clone();
            let mut suffix_idx: u32 = 0;
            while used.contains(&candidate) || candidate.is_empty() {
                candidate = format!("{base}_{suffix_idx:04x}");
                suffix_idx = suffix_idx.wrapping_add(1);
            }
            used.insert(candidate.clone());
            result.insert(id, candidate);
        }

        self.assigned_teams = result.clone();
        result
    }

    pub fn team_name(&self, player: PlayerId) -> Option<&str> {
        self.assigned_teams.get(&player).map(String::as_str)
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.assigned_teams.remove(&player);
    }
}

fn split_csv(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn find_index(list: &[String], value: &str, case_sensitive: bool) -> usize {
    list.iter()
        .position(|item| {
            if case_sensitive {
                item == value
            } else {
                item.eq_ignore_ascii_case(value)
            }
        })
        .unwrap_or(list.len())
}

fn has_permission(player: &PlayerSnapshot, perm: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        player.permissions.contains(perm)
    } else {
        player
            .permissions
            .iter()
            .any(|p| p.eq_ignore_ascii_case(perm))
    }
}

fn encode_index(index: usize, max_entries: usize) -> String {
    let digits = (max_entries + 1).to_string().len().max(2);
    format!("{index:0digits$}")
}

fn normalize_ascii_key(input: &str, case_sensitive: bool) -> String {
    let mut out = String::with_capacity(MAX_STRING_KEY_LEN);
    for ch in input.chars().take(MAX_STRING_KEY_LEN) {
        let c = if case_sensitive {
            ch
        } else {
            ch.to_ascii_lowercase()
        };
        let clamped = if c.is_ascii() && (c as u8) >= 0x20 && (c as u8) <= 0x7e {
            c
        } else {
            '~'
        };
        out.push(clamped);
    }
    while out.len() < MAX_STRING_KEY_LEN {
        out.push(' ');
    }
    out
}

fn encode_text_ascending(input: &str, case_sensitive: bool) -> String {
    normalize_ascii_key(input, case_sensitive)
}

fn encode_text_descending(input: &str, case_sensitive: bool) -> String {
    let normalized = normalize_ascii_key(input, case_sensitive);
    normalized
        .bytes()
        .map(|b| (0x20 + (0x7e - b)) as char)
        .collect()
}

fn encode_number(raw: &str, high_to_low: bool) -> String {
    let cleaned = raw.trim().replace(',', "");
    let parsed = cleaned.parse::<f64>().unwrap_or(0.0);
    let scaled = if parsed.is_finite() {
        (parsed * NUMERIC_SCALE).round() as i128
    } else {
        0
    };
    let shifted = scaled
        .saturating_add(NUMERIC_OFFSET)
        .clamp(0, NUMERIC_MAX_ENCODED as i128) as u128;
    let encoded = if high_to_low {
        NUMERIC_MAX_ENCODED - shifted
    } else {
        shifted
    };
    format!("{encoded:0NUMERIC_WIDTH$}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerSnapshot;

    fn make_player(id: u128, name: &str, group: &str, perms: &[&str]) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: "world".to_string(),
            server: "lobby".to_string(),
            primary_group: group.to_string(),
            permissions: perms.iter().map(|s| s.to_string()).collect(),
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
    fn groups_and_permissions_sorting_respects_priority_and_case() {
        let p_owner = make_player(1, "Alice", "Owner", &["tab.sort.vip"]);
        let p_admin = make_player(2, "Bob", "admin", &["tab.sort.staff"]);
        let p_guest = make_player(3, "Charlie", "guest", &[]);

        let mut players_map = BTreeMap::new();
        players_map.insert(p_owner.id, p_owner.clone());
        players_map.insert(p_admin.id, p_admin.clone());
        players_map.insert(p_guest.id, p_guest.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();

        let mut engine = SortingEngine::new(
            vec![SortingType::parse("GROUPS:owner,admin,default").unwrap()],
            false,
        );
        let teams = engine.assign_team_names(&[&p_guest, &p_admin, &p_owner], &reg, &ctx);
        assert!(teams[&p_owner.id] < teams[&p_admin.id]);
        assert!(teams[&p_admin.id] < teams[&p_guest.id]);

        let mut cs_engine = SortingEngine::new(
            vec![SortingType::parse("GROUPS:owner,admin").unwrap()],
            true,
        );
        let cs_teams = cs_engine.assign_team_names(&[&p_owner, &p_admin], &reg, &ctx);
        assert!(cs_teams[&p_admin.id] < cs_teams[&p_owner.id]);

        let mut perm_engine = SortingEngine::new(
            vec![SortingType::parse("PERMISSIONS:tab.sort.staff,tab.sort.vip").unwrap()],
            false,
        );
        let perm_teams = perm_engine.assign_team_names(&[&p_guest, &p_owner, &p_admin], &reg, &ctx);
        assert!(perm_teams[&p_admin.id] < perm_teams[&p_owner.id]);
        assert!(perm_teams[&p_owner.id] < perm_teams[&p_guest.id]);
    }

    #[test]
    fn placeholder_sorting_types_all_five_modes() {
        let mut p1 = make_player(1, "Zara", "default", &[]);
        p1.health = 5;
        let mut p2 = make_player(2, "Aaron", "default", &[]);
        p2.health = 20;
        let mut p3 = make_player(3, "Mike", "default", &[]);
        p3.health = -10;

        let mut players_map = BTreeMap::new();
        players_map.insert(p1.id, p1.clone());
        players_map.insert(p2.id, p2.clone());
        players_map.insert(p3.id, p3.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();

        let mut az = SortingEngine::new(
            vec![SortingType::parse("PLACEHOLDER_A_TO_Z:%player%").unwrap()],
            false,
        );
        let t_az = az.assign_team_names(&[&p1, &p2, &p3], &reg, &ctx);
        assert!(t_az[&p2.id] < t_az[&p3.id]);
        assert!(t_az[&p3.id] < t_az[&p1.id]);

        let mut za = SortingEngine::new(
            vec![SortingType::parse("PLACEHOLDER_Z_TO_A:%player%").unwrap()],
            false,
        );
        let t_za = za.assign_team_names(&[&p1, &p2, &p3], &reg, &ctx);
        assert!(t_za[&p1.id] < t_za[&p3.id]);
        assert!(t_za[&p3.id] < t_za[&p2.id]);

        let mut hl = SortingEngine::new(
            vec![SortingType::parse("PLACEHOLDER_HIGH_TO_LOW:%health%").unwrap()],
            false,
        );
        let t_hl = hl.assign_team_names(&[&p1, &p2, &p3], &reg, &ctx);
        assert!(t_hl[&p2.id] < t_hl[&p1.id]);
        assert!(t_hl[&p1.id] < t_hl[&p3.id]);

        let mut lh = SortingEngine::new(
            vec![SortingType::parse("PLACEHOLDER_LOW_TO_HIGH:%health%").unwrap()],
            false,
        );
        let t_lh = lh.assign_team_names(&[&p1, &p2, &p3], &reg, &ctx);
        assert!(t_lh[&p3.id] < t_lh[&p1.id]);
        assert!(t_lh[&p1.id] < t_lh[&p2.id]);

        let mut list = SortingEngine::new(
            vec![SortingType::parse("PLACEHOLDER:%player%:Mike,Zara,Aaron").unwrap()],
            false,
        );
        let t_list = list.assign_team_names(&[&p1, &p2, &p3], &reg, &ctx);
        assert!(t_list[&p3.id] < t_list[&p1.id]);
        assert!(t_list[&p1.id] < t_list[&p2.id]);
    }

    #[test]
    fn anti_collision_suffix_and_deterministic_recompute() {
        let p1 = make_player(1, "Alpha", "vip", &[]);
        let p2 = make_player(2, "Beta", "vip", &[]);
        let mut players_map = BTreeMap::new();
        players_map.insert(p1.id, p1.clone());
        players_map.insert(p2.id, p2.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players_map);
        let reg = PlaceholderRegistry::with_builtins();

        let mut engine = SortingEngine::new(vec![SortingType::parse("GROUPS:vip").unwrap()], false);
        let first = engine.assign_team_names(&[&p2, &p1], &reg, &ctx);
        let second = engine.assign_team_names(&[&p1, &p2], &reg, &ctx);

        assert_ne!(first[&p1.id], first[&p2.id]);
        assert_eq!(first, second);
        assert!(first[&p1.id] < first[&p2.id]);
    }
}
