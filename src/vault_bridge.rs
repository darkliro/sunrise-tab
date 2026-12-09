use std::collections::{BTreeMap, BTreeSet};

use crate::config::{DEFAULT_GROUP, TabConfig};
use crate::{PlayerId, PlayerSnapshot};

pub const DEFAULT_PERMISSION_REFRESH_INTERVAL_MS: u64 = 1000;
pub const GROUP_PERMISSION_PREFIX: &str = "tab.group.";

pub trait PermissionGroupProvider {
    fn primary_group(&self, player: PlayerId) -> Option<String>;

    fn groups(&self, player: PlayerId) -> Vec<String> {
        self.primary_group(player).into_iter().collect()
    }

    fn has_permission(&self, player: PlayerId, permission: &str) -> bool;

    fn prefix(&self, _player: PlayerId) -> Option<String> {
        None
    }

    fn suffix(&self, _player: PlayerId) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Default)]
pub struct NoopPermissionProvider;

impl PermissionGroupProvider for NoopPermissionProvider {
    fn primary_group(&self, _player: PlayerId) -> Option<String> {
        None
    }

    fn has_permission(&self, _player: PlayerId, _permission: &str) -> bool {
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerPermissionRecord {
    pub primary_group: Option<String>,
    pub groups: Vec<String>,
    pub permissions: BTreeSet<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct InMemoryPermissionProvider {
    players: BTreeMap<PlayerId, PlayerPermissionRecord>,
}

impl InMemoryPermissionProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_player(&mut self, player: PlayerId, record: PlayerPermissionRecord) {
        self.players.insert(player, record);
    }

    pub fn update_from_snapshot(&mut self, snapshot: &PlayerSnapshot) {
        let primary_group = non_empty(&snapshot.primary_group).map(str::to_string);
        let groups = primary_group.iter().cloned().collect();
        self.players.insert(
            snapshot.id,
            PlayerPermissionRecord {
                primary_group,
                groups,
                permissions: snapshot.permissions.clone(),
                prefix: None,
                suffix: None,
            },
        );
    }

    pub fn set_primary_group(&mut self, player: PlayerId, group: Option<String>) {
        self.players.entry(player).or_default().primary_group = group;
    }

    pub fn set_groups(&mut self, player: PlayerId, groups: Vec<String>) {
        self.players.entry(player).or_default().groups = groups;
    }

    pub fn grant_permission(&mut self, player: PlayerId, permission: impl Into<String>) {
        self.players
            .entry(player)
            .or_default()
            .permissions
            .insert(permission.into());
    }

    pub fn revoke_permission(&mut self, player: PlayerId, permission: &str) {
        if let Some(record) = self.players.get_mut(&player) {
            record.permissions.remove(permission);
        }
    }

    pub fn set_prefix(&mut self, player: PlayerId, prefix: Option<String>) {
        self.players.entry(player).or_default().prefix = prefix;
    }

    pub fn set_suffix(&mut self, player: PlayerId, suffix: Option<String>) {
        self.players.entry(player).or_default().suffix = suffix;
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }
}

impl PermissionGroupProvider for InMemoryPermissionProvider {
    fn primary_group(&self, player: PlayerId) -> Option<String> {
        self.players
            .get(&player)
            .and_then(|record| record.primary_group.clone())
    }

    fn groups(&self, player: PlayerId) -> Vec<String> {
        let Some(record) = self.players.get(&player) else {
            return Vec::new();
        };
        if !record.groups.is_empty() {
            return record.groups.clone();
        }
        record.primary_group.iter().cloned().collect()
    }

    fn has_permission(&self, player: PlayerId, permission: &str) -> bool {
        let Some(record) = self.players.get(&player) else {
            return false;
        };
        record.permissions.contains(permission) || record.permissions.contains("*")
    }

    fn prefix(&self, player: PlayerId) -> Option<String> {
        self.players
            .get(&player)
            .and_then(|record| record.prefix.clone())
    }

    fn suffix(&self, player: PlayerId) -> Option<String> {
        self.players
            .get(&player)
            .and_then(|record| record.suffix.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultBridgeConfig {
    pub assign_groups_by_permissions: bool,
    pub primary_group_finding_list: Vec<String>,
    pub permission_refresh_interval_ms: u64,
    pub default_group: String,
}

impl Default for VaultBridgeConfig {
    fn default() -> Self {
        Self {
            assign_groups_by_permissions: false,
            primary_group_finding_list: vec![
                "Owner".to_string(),
                "Admin".to_string(),
                "Mod".to_string(),
                "Helper".to_string(),
                "default".to_string(),
            ],
            permission_refresh_interval_ms: DEFAULT_PERMISSION_REFRESH_INTERVAL_MS,
            default_group: DEFAULT_GROUP.to_string(),
        }
    }
}

impl VaultBridgeConfig {
    pub fn from_tab_config(config: &TabConfig, permission_refresh_interval_ms: u64) -> Self {
        Self {
            assign_groups_by_permissions: config.assign_groups_by_permissions,
            primary_group_finding_list: config.primary_group_finding_list.clone(),
            permission_refresh_interval_ms,
            default_group: DEFAULT_GROUP.to_string(),
        }
    }
}

impl From<&TabConfig> for VaultBridgeConfig {
    fn from(config: &TabConfig) -> Self {
        Self::from_tab_config(config, DEFAULT_PERMISSION_REFRESH_INTERVAL_MS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultPlayerState {
    pub primary_group: String,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRefreshDelta {
    pub state: VaultPlayerState,
    pub group_changed: bool,
    pub prefix_changed: bool,
    pub suffix_changed: bool,
}

impl VaultRefreshDelta {
    pub fn any_changed(&self) -> bool {
        self.group_changed || self.prefix_changed || self.suffix_changed
    }
}

#[derive(Debug, Clone)]
struct CachedPermission {
    granted: bool,
    refreshed_at_ms: u64,
}

#[derive(Debug, Clone)]
struct CachedPlayerEntry {
    state: VaultPlayerState,
    refreshed_at_ms: u64,
    permissions: BTreeMap<String, CachedPermission>,
}

#[derive(Debug)]
pub struct VaultBridge<P: PermissionGroupProvider> {
    provider: P,
    config: VaultBridgeConfig,
    cache: BTreeMap<PlayerId, CachedPlayerEntry>,
}

impl<P: PermissionGroupProvider> VaultBridge<P> {
    pub fn new(provider: P, config: VaultBridgeConfig) -> Self {
        Self {
            provider,
            config,
            cache: BTreeMap::new(),
        }
    }

    pub fn provider(&self) -> &P {
        &self.provider
    }

    pub fn provider_mut(&mut self) -> &mut P {
        &mut self.provider
    }

    pub fn config(&self) -> &VaultBridgeConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: VaultBridgeConfig) {
        self.config = config;
        self.invalidate_all();
    }

    pub fn invalidate_player(&mut self, player: PlayerId) {
        self.cache.remove(&player);
    }

    pub fn invalidate_all(&mut self) {
        self.cache.clear();
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.cache.remove(&player);
    }

    pub fn cached_state(&self, player: PlayerId) -> Option<&VaultPlayerState> {
        self.cache.get(&player).map(|entry| &entry.state)
    }

    pub fn resolve_state(&mut self, player: PlayerId, now_ms: u64) -> VaultRefreshDelta {
        if let Some(entry) = self.cache.get(&player)
            && self.is_fresh(entry.refreshed_at_ms, now_ms)
        {
            return VaultRefreshDelta {
                state: entry.state.clone(),
                group_changed: false,
                prefix_changed: false,
                suffix_changed: false,
            };
        }

        let next_state = VaultPlayerState {
            primary_group: self.compute_primary_group(player),
            prefix: self.provider.prefix(player),
            suffix: self.provider.suffix(player),
        };

        match self.cache.get_mut(&player) {
            Some(entry) => {
                let group_changed = entry.state.primary_group != next_state.primary_group;
                let prefix_changed = entry.state.prefix != next_state.prefix;
                let suffix_changed = entry.state.suffix != next_state.suffix;
                entry.state = next_state.clone();
                entry.refreshed_at_ms = now_ms;
                VaultRefreshDelta {
                    state: next_state,
                    group_changed,
                    prefix_changed,
                    suffix_changed,
                }
            }
            None => {
                self.cache.insert(
                    player,
                    CachedPlayerEntry {
                        state: next_state.clone(),
                        refreshed_at_ms: now_ms,
                        permissions: BTreeMap::new(),
                    },
                );
                VaultRefreshDelta {
                    state: next_state,
                    group_changed: true,
                    prefix_changed: true,
                    suffix_changed: true,
                }
            }
        }
    }

    pub fn resolve_primary_group(&mut self, player: PlayerId, now_ms: u64) -> String {
        self.resolve_state(player, now_ms).state.primary_group
    }

    pub fn resolve_prefix(&mut self, player: PlayerId, now_ms: u64) -> Option<String> {
        self.resolve_state(player, now_ms).state.prefix
    }

    pub fn resolve_suffix(&mut self, player: PlayerId, now_ms: u64) -> Option<String> {
        self.resolve_state(player, now_ms).state.suffix
    }

    pub fn has_permission(&mut self, player: PlayerId, permission: &str, now_ms: u64) -> bool {
        if let Some(entry) = self.cache.get(&player)
            && let Some(cached) = entry.permissions.get(permission)
            && self.is_fresh(cached.refreshed_at_ms, now_ms)
        {
            return cached.granted;
        }

        let granted = self.provider.has_permission(player, permission);
        if let Some(entry) = self.cache.get_mut(&player) {
            entry.permissions.insert(
                permission.to_string(),
                CachedPermission {
                    granted,
                    refreshed_at_ms: now_ms,
                },
            );
        } else {
            let state = VaultPlayerState {
                primary_group: self.compute_primary_group(player),
                prefix: self.provider.prefix(player),
                suffix: self.provider.suffix(player),
            };
            let mut permissions = BTreeMap::new();
            permissions.insert(
                permission.to_string(),
                CachedPermission {
                    granted,
                    refreshed_at_ms: now_ms,
                },
            );
            self.cache.insert(
                player,
                CachedPlayerEntry {
                    state,
                    refreshed_at_ms: now_ms,
                    permissions,
                },
            );
        }
        granted
    }

    pub fn refresh_due_players(
        &mut self,
        players: &[PlayerId],
        now_ms: u64,
    ) -> Vec<(PlayerId, VaultRefreshDelta)> {
        let mut updates = Vec::new();
        for &player in players {
            let delta = self.resolve_state(player, now_ms);
            if delta.any_changed() {
                updates.push((player, delta));
            }
        }
        updates
    }

    pub fn apply_to_snapshot(&mut self, snapshot: &mut PlayerSnapshot, now_ms: u64) -> bool {
        let resolved = self.resolve_primary_group(snapshot.id, now_ms);
        if snapshot.primary_group != resolved {
            snapshot.primary_group = resolved;
            true
        } else {
            false
        }
    }

    fn is_fresh(&self, refreshed_at_ms: u64, now_ms: u64) -> bool {
        let interval = self.config.permission_refresh_interval_ms;
        interval > 0 && now_ms.saturating_sub(refreshed_at_ms) < interval
    }

    fn compute_primary_group(&self, player: PlayerId) -> String {
        if self.config.assign_groups_by_permissions {
            return self
                .find_group_by_permission(player)
                .unwrap_or_else(|| self.config.default_group.clone());
        }

        if let Some(primary) = self
            .provider
            .primary_group(player)
            .and_then(|g| non_empty(&g).map(str::to_string))
        {
            return primary;
        }

        if let Some(matched) = self.find_group_in_provider_groups(player) {
            return matched;
        }

        self.find_group_by_permission(player)
            .unwrap_or_else(|| self.config.default_group.clone())
    }

    fn find_group_in_provider_groups(&self, player: PlayerId) -> Option<String> {
        let groups = self.provider.groups(player);
        if groups.is_empty() {
            return None;
        }
        for candidate in &self.config.primary_group_finding_list {
            if let Some(actual) = groups.iter().find(|g| g.eq_ignore_ascii_case(candidate))
                && let Some(trimmed) = non_empty(actual)
            {
                return Some(trimmed.to_string());
            }
        }
        None
    }

    fn find_group_by_permission(&self, player: PlayerId) -> Option<String> {
        for group in &self.config.primary_group_finding_list {
            let exact = format!("{GROUP_PERMISSION_PREFIX}{group}");
            if self.provider.has_permission(player, &exact) {
                return Some(group.clone());
            }
            // Match lowercase permission nodes when group names in config are capitalized.
            let lower = format!("{GROUP_PERMISSION_PREFIX}{}", group.to_ascii_lowercase());
            if lower != exact && self.provider.has_permission(player, &lower) {
                return Some(group.clone());
            }
        }
        None
    }
}

fn non_empty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct CountingProvider {
        inner: InMemoryPermissionProvider,
        primary_calls: Cell<usize>,
        permission_calls: Cell<usize>,
        prefix_calls: Cell<usize>,
    }

    impl CountingProvider {
        fn new(inner: InMemoryPermissionProvider) -> Self {
            Self {
                inner,
                primary_calls: Cell::new(0),
                permission_calls: Cell::new(0),
                prefix_calls: Cell::new(0),
            }
        }
    }

    impl PermissionGroupProvider for CountingProvider {
        fn primary_group(&self, player: PlayerId) -> Option<String> {
            self.primary_calls.set(self.primary_calls.get() + 1);
            self.inner.primary_group(player)
        }

        fn groups(&self, player: PlayerId) -> Vec<String> {
            self.inner.groups(player)
        }

        fn has_permission(&self, player: PlayerId, permission: &str) -> bool {
            self.permission_calls.set(self.permission_calls.get() + 1);
            self.inner.has_permission(player, permission)
        }

        fn prefix(&self, player: PlayerId) -> Option<String> {
            self.prefix_calls.set(self.prefix_calls.get() + 1);
            self.inner.prefix(player)
        }

        fn suffix(&self, player: PlayerId) -> Option<String> {
            self.inner.suffix(player)
        }
    }

    #[test]
    fn uses_provider_primary_group_when_assign_by_permissions_is_false() {
        let p1 = PlayerId(1);
        let mut provider = InMemoryPermissionProvider::new();
        provider.set_primary_group(p1, Some("vip".to_string()));
        provider.grant_permission(p1, "tab.group.Owner");
        provider.set_prefix(p1, Some("&a[VIP] ".to_string()));
        provider.set_suffix(p1, Some(" &7★".to_string()));

        let mut bridge = VaultBridge::new(provider, VaultBridgeConfig::default());
        let delta = bridge.resolve_state(p1, 100);
        assert_eq!(delta.state.primary_group, "vip");
        assert_eq!(delta.state.prefix.as_deref(), Some("&a[VIP] "));
        assert_eq!(delta.state.suffix.as_deref(), Some(" &7★"));
        assert!(delta.group_changed);
        assert!(delta.prefix_changed);
        assert!(delta.suffix_changed);
    }

    #[test]
    fn assign_groups_by_permissions_follows_finding_list_order() {
        let p1 = PlayerId(1);
        let p2 = PlayerId(2);
        let p3 = PlayerId(3);
        let mut provider = InMemoryPermissionProvider::new();
        provider.set_primary_group(p1, Some("ignored_vault_group".to_string()));
        provider.grant_permission(p1, "tab.group.Helper");
        provider.grant_permission(p1, "tab.group.admin");
        provider.grant_permission(p2, "tab.group.default");

        let config = VaultBridgeConfig {
            assign_groups_by_permissions: true,
            primary_group_finding_list: vec![
                "Owner".to_string(),
                "Admin".to_string(),
                "Helper".to_string(),
                "default".to_string(),
            ],
            permission_refresh_interval_ms: 1000,
            default_group: DEFAULT_GROUP.to_string(),
        };
        let mut bridge = VaultBridge::new(provider, config);

        assert_eq!(bridge.resolve_primary_group(p1, 0), "Admin");
        assert_eq!(bridge.resolve_primary_group(p2, 0), "default");
        assert_eq!(bridge.resolve_primary_group(p3, 0), DEFAULT_GROUP);
    }

    #[test]
    fn falls_back_to_primary_group_finding_list_when_primary_missing() {
        let p1 = PlayerId(1);
        let p2 = PlayerId(2);
        let p3 = PlayerId(3);
        let mut provider = InMemoryPermissionProvider::new();
        provider.set_primary_group(p1, Some("   ".to_string()));
        provider.set_groups(p1, vec!["default".to_string(), "mod".to_string()]);
        provider.grant_permission(p2, "tab.group.Helper");

        let mut bridge = VaultBridge::new(provider, VaultBridgeConfig::default());
        assert_eq!(bridge.resolve_primary_group(p1, 0), "mod");
        assert_eq!(bridge.resolve_primary_group(p2, 0), "Helper");
        assert_eq!(bridge.resolve_primary_group(p3, 0), DEFAULT_GROUP);
    }

    #[test]
    fn caches_state_and_permissions_for_refresh_interval() {
        let p1 = PlayerId(1);
        let mut inner = InMemoryPermissionProvider::new();
        inner.set_primary_group(p1, Some("default".to_string()));
        inner.set_prefix(p1, Some("&7".to_string()));
        inner.grant_permission(p1, "tab.admin");

        let mut bridge = VaultBridge::new(
            CountingProvider::new(inner),
            VaultBridgeConfig {
                permission_refresh_interval_ms: 1000,
                ..VaultBridgeConfig::default()
            },
        );

        let first = bridge.resolve_state(p1, 1000);
        assert_eq!(first.state.primary_group, "default");
        assert!(first.any_changed());
        assert_eq!(bridge.provider().primary_calls.get(), 1);
        assert_eq!(bridge.provider().prefix_calls.get(), 1);

        bridge
            .provider_mut()
            .inner
            .set_primary_group(p1, Some("admin".to_string()));
        let cached = bridge.resolve_state(p1, 1500);
        assert_eq!(cached.state.primary_group, "default");
        assert!(!cached.any_changed());
        assert_eq!(bridge.provider().primary_calls.get(), 1);

        let refreshed = bridge.resolve_state(p1, 2000);
        assert_eq!(refreshed.state.primary_group, "admin");
        assert!(refreshed.group_changed);
        assert!(!refreshed.prefix_changed);
        assert_eq!(bridge.provider().primary_calls.get(), 2);

        assert!(bridge.has_permission(p1, "tab.admin", 2000));
        assert_eq!(bridge.provider().permission_calls.get(), 1);
        bridge
            .provider_mut()
            .inner
            .revoke_permission(p1, "tab.admin");
        assert!(bridge.has_permission(p1, "tab.admin", 2500));
        assert_eq!(bridge.provider().permission_calls.get(), 1);
        assert!(!bridge.has_permission(p1, "tab.admin", 3000));
        assert_eq!(bridge.provider().permission_calls.get(), 2);
    }

    #[test]
    fn refresh_due_players_and_apply_to_snapshot() {
        let p1 = PlayerId(1);
        let p2 = PlayerId(2);
        let mut provider = InMemoryPermissionProvider::new();
        provider.set_primary_group(p1, Some("vip".to_string()));
        provider.set_primary_group(p2, Some("default".to_string()));

        let mut bridge = VaultBridge::new(
            provider,
            VaultBridgeConfig {
                permission_refresh_interval_ms: 500,
                ..VaultBridgeConfig::default()
            },
        );

        let initial = bridge.refresh_due_players(&[p1, p2], 0);
        assert_eq!(initial.len(), 2);

        let none_due = bridge.refresh_due_players(&[p1, p2], 250);
        assert!(none_due.is_empty());

        bridge
            .provider_mut()
            .set_primary_group(p2, Some("admin".to_string()));
        let updated = bridge.refresh_due_players(&[p1, p2], 500);
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].0, p2);
        assert_eq!(updated[0].1.state.primary_group, "admin");
        assert!(updated[0].1.group_changed);

        let mut snapshot = PlayerSnapshot {
            id: p2,
            name: "Alex".to_string(),
            world: "world".to_string(),
            server: "lobby".to_string(),
            primary_group: "default".to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 20,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 769,
            version_name: "1.21.4".to_string(),
        };
        assert!(bridge.apply_to_snapshot(&mut snapshot, 600));
        assert_eq!(snapshot.primary_group, "admin");
        assert!(!bridge.apply_to_snapshot(&mut snapshot, 700));
    }

    #[test]
    fn config_conversion_and_invalidation() {
        let tab_cfg = TabConfig::from_toml(
            r#"
assign-groups-by-permissions = true
primary-group-finding-list = ["owner", "vip"]
"#,
        )
        .unwrap();
        let vault_cfg = VaultBridgeConfig::from(&tab_cfg);
        assert!(vault_cfg.assign_groups_by_permissions);
        assert_eq!(vault_cfg.primary_group_finding_list, vec!["owner", "vip"]);
        assert_eq!(
            vault_cfg.permission_refresh_interval_ms,
            DEFAULT_PERMISSION_REFRESH_INTERVAL_MS
        );

        let p1 = PlayerId(9);
        let mut provider = InMemoryPermissionProvider::new();
        provider.grant_permission(p1, "tab.group.vip");
        let mut bridge = VaultBridge::new(provider, vault_cfg);
        assert_eq!(bridge.resolve_primary_group(p1, 0), "vip");
        assert!(bridge.cached_state(p1).is_some());

        bridge
            .provider_mut()
            .grant_permission(p1, "tab.group.owner");
        bridge.invalidate_player(p1);
        assert_eq!(bridge.resolve_primary_group(p1, 10), "owner");
    }
}
