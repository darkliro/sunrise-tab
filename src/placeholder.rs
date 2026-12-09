use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{PlayerId, PlayerSnapshot, ServerSnapshot};

pub const DEFAULT_REFRESH_MS: i64 = 500;
pub const EVENT_ONLY_REFRESH_MS: i64 = -1;
const DEFAULT_MAX_NESTING_DEPTH: usize = 10;

pub struct PlaceholderContext<'a> {
    pub server: &'a ServerSnapshot,
    pub players: &'a BTreeMap<PlayerId, PlayerSnapshot>,
}

impl<'a> PlaceholderContext<'a> {
    pub fn new(
        server: &'a ServerSnapshot,
        players: &'a BTreeMap<PlayerId, PlayerSnapshot>,
    ) -> Self {
        Self { server, players }
    }
}

pub type ServerPlaceholderFn = Box<dyn Fn(&PlaceholderContext<'_>) -> String + Send + Sync>;
pub type PlayerPlaceholderFn =
    Box<dyn Fn(&PlayerSnapshot, &PlaceholderContext<'_>) -> String + Send + Sync>;
pub type RelationalPlaceholderFn =
    Box<dyn Fn(&PlayerSnapshot, &PlayerSnapshot, &PlaceholderContext<'_>) -> String + Send + Sync>;

pub enum PlaceholderKind {
    Server(ServerPlaceholderFn),
    Player(PlayerPlaceholderFn),
    Relational(RelationalPlaceholderFn),
}

pub struct PlaceholderEntry {
    pub identifier: String,
    pub refresh_ms: i64,
    pub kind: PlaceholderKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeFormatConfig {
    pub time_format: String,
    pub date_format: String,
    pub time_offset_seconds: i64,
}

impl Default for TimeFormatConfig {
    fn default() -> Self {
        Self {
            time_format: "HH:mm:ss".to_string(),
            date_format: "dd.MM.yyyy".to_string(),
            time_offset_seconds: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NumericRangeReplacement {
    pub min: f64,
    pub max: f64,
    pub output: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputReplacementPattern {
    pub exact: BTreeMap<String, String>,
    pub ranges: Vec<NumericRangeReplacement>,
    pub else_value: Option<String>,
}

impl OutputReplacementPattern {
    pub fn from_map(entries: &BTreeMap<String, String>) -> Self {
        let mut pattern = Self::default();
        for (key, value) in entries {
            if key == "else" {
                pattern.else_value = Some(value.clone());
            } else if let Some((a, b)) = key.split_once('~')
                && let (Ok(min), Ok(max)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
            {
                pattern.ranges.push(NumericRangeReplacement {
                    min: min.min(max),
                    max: min.max(max),
                    output: value.clone(),
                });
            } else {
                pattern.exact.insert(key.clone(), value.clone());
            }
        }
        pattern
    }

    pub fn apply(&self, raw: &str) -> String {
        if let Some(mapped) = self.exact.get(raw) {
            return mapped.replace("%value%", raw);
        }
        if let Ok(num) = raw.trim().parse::<f64>() {
            for range in &self.ranges {
                if num >= range.min && num <= range.max {
                    return range.output.replace("%value%", raw);
                }
            }
        }
        if let Some(fallback) = &self.else_value {
            return fallback.replace("%value%", raw);
        }
        raw.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConditionType {
    #[default]
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionDefinition {
    pub conditions: Vec<String>,
    pub condition_type: ConditionType,
    pub yes: String,
    pub no: String,
}

pub struct PlaceholderRegistry {
    entries: BTreeMap<String, PlaceholderEntry>,
    default_refresh_ms: i64,
    refresh_overrides: BTreeMap<String, i64>,
    replacements: BTreeMap<String, OutputReplacementPattern>,
    conditions: BTreeMap<String, ConditionDefinition>,
    time_config: TimeFormatConfig,
    max_nesting_depth: usize,
}

impl Default for PlaceholderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaceholderRegistry {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            default_refresh_ms: DEFAULT_REFRESH_MS,
            refresh_overrides: BTreeMap::new(),
            replacements: BTreeMap::new(),
            conditions: BTreeMap::new(),
            time_config: TimeFormatConfig::default(),
            max_nesting_depth: DEFAULT_MAX_NESTING_DEPTH,
        }
    }

    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register_builtins();
        reg
    }

    pub fn set_default_refresh_ms(&mut self, refresh_ms: i64) {
        self.default_refresh_ms = refresh_ms;
    }

    pub fn set_refresh_interval(&mut self, identifier: &str, refresh_ms: i64) {
        let key = normalize_identifier(identifier);
        self.refresh_overrides.insert(key, refresh_ms);
    }

    pub fn refresh_interval(&self, identifier: &str) -> i64 {
        let key = normalize_identifier(identifier);
        if let Some(&override_ms) = self.refresh_overrides.get(&key) {
            return override_ms;
        }
        self.entries
            .get(&key)
            .map(|e| e.refresh_ms)
            .unwrap_or(self.default_refresh_ms)
    }

    pub fn set_time_config(&mut self, config: TimeFormatConfig) {
        self.time_config = config;
    }

    pub fn set_output_replacement(&mut self, identifier: &str, pattern: OutputReplacementPattern) {
        let key = normalize_identifier(identifier);
        self.replacements.insert(key, pattern);
    }

    pub fn register_condition(&mut self, name: impl Into<String>, definition: ConditionDefinition) {
        self.conditions.insert(name.into(), definition);
    }

    pub fn register_server<F>(&mut self, identifier: &str, refresh_ms: i64, resolver: F)
    where
        F: Fn(&PlaceholderContext<'_>) -> String + Send + Sync + 'static,
    {
        let key = normalize_identifier(identifier);
        self.entries.insert(
            key.clone(),
            PlaceholderEntry {
                identifier: key,
                refresh_ms,
                kind: PlaceholderKind::Server(Box::new(resolver)),
            },
        );
    }

    pub fn register_player<F>(&mut self, identifier: &str, refresh_ms: i64, resolver: F)
    where
        F: Fn(&PlayerSnapshot, &PlaceholderContext<'_>) -> String + Send + Sync + 'static,
    {
        let key = normalize_identifier(identifier);
        self.entries.insert(
            key.clone(),
            PlaceholderEntry {
                identifier: key,
                refresh_ms,
                kind: PlaceholderKind::Player(Box::new(resolver)),
            },
        );
    }

    pub fn register_relational<F>(&mut self, identifier: &str, refresh_ms: i64, resolver: F)
    where
        F: Fn(&PlayerSnapshot, &PlayerSnapshot, &PlaceholderContext<'_>) -> String
            + Send
            + Sync
            + 'static,
    {
        let key = normalize_identifier(identifier);
        self.entries.insert(
            key.clone(),
            PlaceholderEntry {
                identifier: key,
                refresh_ms,
                kind: PlaceholderKind::Relational(Box::new(resolver)),
            },
        );
    }

    pub fn entries(&self) -> &BTreeMap<String, PlaceholderEntry> {
        &self.entries
    }

    pub fn register_builtins(&mut self) {
        self.register_player("%player%", EVENT_ONLY_REFRESH_MS, |p, _| p.name.clone());
        self.register_player("%uuid%", EVENT_ONLY_REFRESH_MS, |p, _| p.id.to_string());
        self.register_player("%world%", EVENT_ONLY_REFRESH_MS, |p, _| p.world.clone());
        self.register_player("%server%", EVENT_ONLY_REFRESH_MS, |p, _| p.server.clone());
        self.register_player("%group%", 500, |p, _| p.primary_group.clone());
        self.register_player("%ping%", 500, |p, _| p.ping_ms.to_string());
        self.register_player("%gamemode%", 500, |p, _| p.gamemode.to_string());
        self.register_player("%health%", 100, |p, _| p.health.to_string());
        self.register_player("%vanished%", 500, |p, _| p.vanished.to_string());
        self.register_player("%bedrock%", EVENT_ONLY_REFRESH_MS, |p, _| {
            p.bedrock.to_string()
        });
        self.register_player("%player-version%", EVENT_ONLY_REFRESH_MS, |p, _| {
            p.version_name.clone()
        });
        self.register_player("%player-version-id%", EVENT_ONLY_REFRESH_MS, |p, _| {
            p.protocol_version.to_string()
        });
        self.register_player("%worldonline%", 1000, |p, ctx| {
            ctx.players
                .values()
                .filter(|other| !other.vanished && other.world == p.world)
                .count()
                .to_string()
        });
        self.register_player("%serveronline%", 1000, |p, ctx| {
            ctx.players
                .values()
                .filter(|other| !other.vanished && other.server == p.server)
                .count()
                .to_string()
        });

        self.register_server("%online%", 1000, |ctx| {
            ctx.players
                .values()
                .filter(|p| !p.vanished)
                .count()
                .to_string()
        });
        self.register_server("%staffonline%", 2000, |ctx| {
            ctx.players
                .values()
                .filter(|p| !p.vanished && p.permissions.contains("tab.staff"))
                .count()
                .to_string()
        });
        self.register_server("%memory-used%", 200, |ctx| {
            ctx.server.memory_used_mb.to_string()
        });
        self.register_server("%memory-max%", EVENT_ONLY_REFRESH_MS, |ctx| {
            ctx.server.memory_max_mb.to_string()
        });
        self.register_server("%memory-used-gb%", 200, |ctx| {
            format!("{:.2}", ctx.server.memory_used_mb as f64 / 1024.0)
        });
        self.register_server("%memory-max-gb%", EVENT_ONLY_REFRESH_MS, |ctx| {
            format!("{:.2}", ctx.server.memory_max_mb as f64 / 1024.0)
        });
        self.register_server("%tps%", 1000, |ctx| {
            format!("{:.2}", ctx.server.tps_x100 as f64 / 100.0)
        });
    }

    pub fn resolve_text(
        &self,
        input: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
    ) -> String {
        let mut visiting = BTreeSet::new();
        self.resolve_text_inner(input, viewer, target, ctx, &mut visiting, 0)
    }

    fn resolve_text_inner(
        &self,
        input: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
        visiting: &mut BTreeSet<String>,
        depth: usize,
    ) -> String {
        if depth >= self.max_nesting_depth || !input.contains('%') {
            return input.to_string();
        }

        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] == b'%'
                && let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'%')
            {
                let end = i + 1 + rel_end;
                let token = &input[i..=end];
                if token.len() > 2
                    && !visiting.contains(token)
                    && let Some(raw_value) =
                        self.resolve_single_token(token, viewer, target, ctx, visiting, depth)
                {
                    let replaced = self
                        .replacements
                        .get(token)
                        .map(|pattern| pattern.apply(&raw_value))
                        .unwrap_or(raw_value);
                    visiting.insert(token.to_string());
                    let expanded = self.resolve_text_inner(
                        &replaced,
                        viewer,
                        target,
                        ctx,
                        visiting,
                        depth + 1,
                    );
                    visiting.remove(token);
                    out.push_str(&expanded);
                    i = end + 1;
                    continue;
                }
            }
            let Some(ch) = input[i..].chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }

        out
    }

    fn resolve_single_token(
        &self,
        token: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
        visiting: &mut BTreeSet<String>,
        depth: usize,
    ) -> Option<String> {
        let inner = &token[1..token.len() - 1];

        if inner == "time" {
            return Some(format_timestamp(
                ctx.server.timestamp_ms,
                self.time_config.time_offset_seconds,
                &self.time_config.time_format,
            ));
        }
        if inner == "date" {
            return Some(format_timestamp(
                ctx.server.timestamp_ms,
                self.time_config.time_offset_seconds,
                &self.time_config.date_format,
            ));
        }
        if let Some(cond_name) = inner.strip_prefix("condition:") {
            let def = self.conditions.get(cond_name)?;
            visiting.insert(token.to_string());
            let passed =
                self.evaluate_definition_inner(def, viewer, target, ctx, visiting, depth + 1);
            visiting.remove(token);
            return Some(if passed {
                def.yes.clone()
            } else {
                def.no.clone()
            });
        }
        if let Some(world) = inner.strip_prefix("worldonline:") {
            let count = ctx
                .players
                .values()
                .filter(|p| !p.vanished && p.world == world)
                .count();
            return Some(count.to_string());
        }
        if let Some(server) = inner.strip_prefix("serveronline:") {
            let count = ctx
                .players
                .values()
                .filter(|p| !p.vanished && p.server == server)
                .count();
            return Some(count.to_string());
        }
        if let Some(var_key) = inner.strip_prefix("server_var:") {
            return ctx.server.custom_vars.get(var_key).cloned();
        }

        let entry = self.entries.get(token)?;
        match &entry.kind {
            PlaceholderKind::Server(f) => Some(f(ctx)),
            PlaceholderKind::Player(f) => {
                let subject = target.or(viewer)?;
                Some(f(subject, ctx))
            }
            PlaceholderKind::Relational(f) => {
                let v = viewer?;
                let t = target?;
                Some(f(v, t, ctx))
            }
        }
    }

    pub fn evaluate_condition(
        &self,
        expr: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
    ) -> bool {
        let mut visiting = BTreeSet::new();
        self.evaluate_condition_inner(expr, viewer, target, ctx, &mut visiting, 0)
    }

    pub fn evaluate_condition_definition(
        &self,
        def: &ConditionDefinition,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
    ) -> bool {
        let mut visiting = BTreeSet::new();
        self.evaluate_definition_inner(def, viewer, target, ctx, &mut visiting, 0)
    }

    fn evaluate_definition_inner(
        &self,
        def: &ConditionDefinition,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
        visiting: &mut BTreeSet<String>,
        depth: usize,
    ) -> bool {
        if def.conditions.is_empty() {
            return true;
        }
        match def.condition_type {
            ConditionType::And => def
                .conditions
                .iter()
                .all(|c| self.evaluate_condition_inner(c, viewer, target, ctx, visiting, depth)),
            ConditionType::Or => def
                .conditions
                .iter()
                .any(|c| self.evaluate_condition_inner(c, viewer, target, ctx, visiting, depth)),
        }
    }

    fn evaluate_condition_inner(
        &self,
        expr: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
        visiting: &mut BTreeSet<String>,
        depth: usize,
    ) -> bool {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return true;
        }

        // OR (`|`) has lower precedence than AND (`;`), while preserving `|-` and `-|` operators.
        let or_branches = split_logical_or(trimmed);
        or_branches.into_iter().any(|branch| {
            branch.split(';').all(|clause| {
                self.evaluate_clause(clause.trim(), viewer, target, ctx, visiting, depth)
            })
        })
    }

    fn evaluate_clause(
        &self,
        clause: &str,
        viewer: Option<&PlayerSnapshot>,
        target: Option<&PlayerSnapshot>,
        ctx: &PlaceholderContext<'_>,
        visiting: &mut BTreeSet<String>,
        depth: usize,
    ) -> bool {
        if clause.is_empty() {
            return true;
        }
        let (negated, body) = match clause.strip_prefix('!') {
            Some(rest) => (true, rest.trim()),
            None => (false, clause),
        };

        let result = if let Some(perm) = body.strip_prefix("permission:") {
            let perm = perm.trim();
            target
                .or(viewer)
                .is_some_and(|p| p.permissions.contains(perm) || p.permissions.contains("*"))
        } else if let Some((op, lhs, rhs)) = split_comparison(body) {
            let left = self.resolve_text_inner(lhs.trim(), viewer, target, ctx, visiting, depth);
            let right = self.resolve_text_inner(rhs.trim(), viewer, target, ctx, visiting, depth);
            match op {
                ComparisonOp::Eq => left == right,
                ComparisonOp::Ne => left != right,
                ComparisonOp::StartsWith => left.starts_with(&right),
                ComparisonOp::EndsWith => left.ends_with(&right),
                ComparisonOp::Contains => left.contains(&right),
                ComparisonOp::Gt => parse_pair(&left, &right).is_some_and(|(a, b)| a > b),
                ComparisonOp::Ge => parse_pair(&left, &right).is_some_and(|(a, b)| a >= b),
                ComparisonOp::Lt => parse_pair(&left, &right).is_some_and(|(a, b)| a < b),
                ComparisonOp::Le => parse_pair(&left, &right).is_some_and(|(a, b)| a <= b),
            }
        } else {
            let resolved = self.resolve_text_inner(body, viewer, target, ctx, visiting, depth);
            resolved.eq_ignore_ascii_case("true") || resolved == "1"
        };

        if negated { !result } else { result }
    }
}

pub fn extract_placeholders(input: &str) -> Vec<String> {
    let bytes = input.as_bytes();
    let mut result = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'%')
        {
            let end = i + 1 + rel_end;
            if end > i + 1 {
                result.push(input[i..=end].to_string());
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DirtyPlaceholder {
    Server {
        identifier: String,
        value: String,
    },
    Player {
        identifier: String,
        player: PlayerId,
        value: String,
    },
    Relational {
        identifier: String,
        viewer: PlayerId,
        target: PlayerId,
        value: String,
    },
}

#[derive(Debug, Default)]
pub struct PlaceholderRefreshScheduler {
    last_refresh_ms: BTreeMap<String, u64>,
    server_cache: BTreeMap<String, String>,
    player_cache: BTreeMap<(String, PlayerId), String>,
    relational_cache: BTreeMap<(String, PlayerId, PlayerId), String>,
}

impl PlaceholderRefreshScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn remove_player(&mut self, player: PlayerId) {
        self.player_cache.retain(|(_, id), _| *id != player);
        self.relational_cache
            .retain(|(_, viewer, target), _| *viewer != player && *target != player);
    }

    pub fn tick(
        &mut self,
        now_ms: u64,
        registry: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<DirtyPlaceholder> {
        let mut dirty = Vec::new();
        for (id, entry) in registry.entries() {
            let interval = registry.refresh_interval(id);
            if interval < 0 {
                continue;
            }
            if let Some(&last) = self.last_refresh_ms.get(id)
                && now_ms.saturating_sub(last) < interval as u64
            {
                continue;
            }
            self.last_refresh_ms.insert(id.clone(), now_ms);
            self.refresh_entry(entry, registry, ctx, &mut dirty);
        }
        dirty
    }

    pub fn force_refresh(
        &mut self,
        identifier: &str,
        now_ms: u64,
        registry: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
    ) -> Vec<DirtyPlaceholder> {
        let key = normalize_identifier(identifier);
        let mut dirty = Vec::new();
        if let Some(entry) = registry.entries().get(&key) {
            self.last_refresh_ms.insert(key, now_ms);
            self.refresh_entry(entry, registry, ctx, &mut dirty);
        }
        dirty
    }

    fn refresh_entry(
        &mut self,
        entry: &PlaceholderEntry,
        registry: &PlaceholderRegistry,
        ctx: &PlaceholderContext<'_>,
        dirty: &mut Vec<DirtyPlaceholder>,
    ) {
        match &entry.kind {
            PlaceholderKind::Server(_) => {
                let value = registry.resolve_text(&entry.identifier, None, None, ctx);
                if self.server_cache.get(&entry.identifier) != Some(&value) {
                    self.server_cache
                        .insert(entry.identifier.clone(), value.clone());
                    dirty.push(DirtyPlaceholder::Server {
                        identifier: entry.identifier.clone(),
                        value,
                    });
                }
            }
            PlaceholderKind::Player(_) => {
                for (&player_id, player) in ctx.players {
                    let value =
                        registry.resolve_text(&entry.identifier, Some(player), Some(player), ctx);
                    let cache_key = (entry.identifier.clone(), player_id);
                    if self.player_cache.get(&cache_key) != Some(&value) {
                        self.player_cache.insert(cache_key, value.clone());
                        dirty.push(DirtyPlaceholder::Player {
                            identifier: entry.identifier.clone(),
                            player: player_id,
                            value,
                        });
                    }
                }
            }
            PlaceholderKind::Relational(_) => {
                for (&viewer_id, viewer) in ctx.players {
                    for (&target_id, target) in ctx.players {
                        let value = registry.resolve_text(
                            &entry.identifier,
                            Some(viewer),
                            Some(target),
                            ctx,
                        );
                        let cache_key = (entry.identifier.clone(), viewer_id, target_id);
                        if self.relational_cache.get(&cache_key) != Some(&value) {
                            self.relational_cache.insert(cache_key, value.clone());
                            dirty.push(DirtyPlaceholder::Relational {
                                identifier: entry.identifier.clone(),
                                viewer: viewer_id,
                                target: target_id,
                                value,
                            });
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComparisonOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    StartsWith,
    EndsWith,
    Contains,
}

fn split_comparison(input: &str) -> Option<(ComparisonOp, &str, &str)> {
    const OPS: &[(&str, ComparisonOp)] = &[
        ("!=", ComparisonOp::Ne),
        (">=", ComparisonOp::Ge),
        ("<=", ComparisonOp::Le),
        ("|-", ComparisonOp::StartsWith),
        ("-|", ComparisonOp::EndsWith),
        ("<-", ComparisonOp::Contains),
        ("=", ComparisonOp::Eq),
        (">", ComparisonOp::Gt),
        ("<", ComparisonOp::Lt),
    ];
    for &(symbol, op) in OPS {
        if let Some((lhs, rhs)) = input.split_once(symbol) {
            return Some((op, lhs, rhs));
        }
    }
    None
}

fn split_logical_or(input: &str) -> Vec<&str> {
    let bytes = input.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'|' {
            let is_starts_with = i + 1 < bytes.len() && bytes[i + 1] == b'-';
            let is_ends_with = i > 0 && bytes[i - 1] == b'-';
            if !is_starts_with && !is_ends_with {
                parts.push(&input[start..i]);
                start = i + 1;
            }
        }
        i += 1;
    }
    parts.push(&input[start..]);
    parts
}

fn parse_pair(left: &str, right: &str) -> Option<(f64, f64)> {
    Some((
        left.trim().parse::<f64>().ok()?,
        right.trim().parse::<f64>().ok()?,
    ))
}

fn normalize_identifier(identifier: &str) -> String {
    let trimmed = identifier.trim();
    if trimmed.starts_with('%') && trimmed.ends_with('%') && trimmed.len() >= 2 {
        trimmed.to_string()
    } else {
        format!("%{}%", trimmed.trim_matches('%'))
    }
}

fn format_timestamp(timestamp_ms: u64, offset_seconds: i64, format: &str) -> String {
    let total_secs = (timestamp_ms / 1000) as i64 + offset_seconds;
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    format
        .replace("yyyy", &format!("{year:04}"))
        .replace("yy", &format!("{:02}", year.rem_euclid(100)))
        .replace("MM", &format!("{month:02}"))
        .replace("dd", &format!("{day:02}"))
        .replace("HH", &format!("{hour:02}"))
        .replace("mm", &format!("{minute:02}"))
        .replace("ss", &format!("{second:02}"))
}

// Howard Hinnant's civil-from-days algorithm for proleptic Gregorian calendar.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_player(id: u128, name: &str, world: &str, group: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            name: name.to_string(),
            world: world.to_string(),
            server: "survival".to_string(),
            primary_group: group.to_string(),
            permissions: BTreeSet::new(),
            ping_ms: 42,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21.1".to_string(),
        }
    }

    #[test]
    fn resolves_server_player_and_relational_placeholders() {
        let mut reg = PlaceholderRegistry::new();
        reg.register_server("%motd%", 1000, |_| "Welcome".to_string());
        reg.register_player("%nick%", 500, |p, _| format!("~{}", p.name));
        reg.register_relational("%rel_same_world%", 500, |v, t, _| {
            if v.world == t.world {
                "yes".to_string()
            } else {
                "no".to_string()
            }
        });

        let alice = sample_player(1, "Alice", "world", "admin");
        let bob = sample_player(2, "Bob", "nether", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        let rendered = reg.resolve_text(
            "%motd% %nick% same=%rel_same_world% %unknown%",
            Some(&alice),
            Some(&bob),
            &ctx,
        );
        assert_eq!(rendered, "Welcome ~Bob same=no %unknown%");
    }

    #[test]
    fn nested_placeholders_resolve_and_guard_cycles() {
        let mut reg = PlaceholderRegistry::new();
        reg.register_server("%a%", 500, |_| "val=%b%".to_string());
        reg.register_server("%b%", 500, |_| "done".to_string());
        reg.register_server("%cycle1%", 500, |_| "%cycle2%".to_string());
        reg.register_server("%cycle2%", 500, |_| "%cycle1%".to_string());

        let players = BTreeMap::new();
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        assert_eq!(reg.resolve_text("%a%", None, None, &ctx), "val=done");
        assert_eq!(reg.resolve_text("%cycle1%", None, None, &ctx), "%cycle1%");
    }

    #[test]
    fn builtin_universal_placeholders_and_time_offset() {
        let mut reg = PlaceholderRegistry::with_builtins();
        reg.set_time_config(TimeFormatConfig {
            time_format: "HH:mm:ss".to_string(),
            date_format: "yyyy-MM-dd".to_string(),
            time_offset_seconds: 3600,
        });

        let mut alice = sample_player(1, "Alice", "world", "admin");
        alice.permissions.insert("tab.staff".to_string());
        let mut bob = sample_player(2, "Bob", "world", "default");
        bob.vanished = true;
        let carol = sample_player(3, "Carol", "nether", "default");

        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        players.insert(bob.id, bob.clone());
        players.insert(carol.id, carol.clone());

        // 2024-01-02 03:04:05 UTC = 1704164645000 ms
        let server = ServerSnapshot {
            timestamp_ms: 1_704_164_645_000,
            memory_used_mb: 512,
            memory_max_mb: 2048,
            tps_x100: 1995,
            custom_vars: BTreeMap::new(),
        };
        let ctx = PlaceholderContext::new(&server, &players);

        assert_eq!(
            reg.resolve_text("%player%", Some(&alice), None, &ctx),
            "Alice"
        );
        assert_eq!(
            reg.resolve_text("%world%", Some(&alice), None, &ctx),
            "world"
        );
        assert_eq!(
            reg.resolve_text("%group%", Some(&alice), None, &ctx),
            "admin"
        );
        assert_eq!(reg.resolve_text("%ping%", Some(&alice), None, &ctx), "42");
        assert_eq!(reg.resolve_text("%online%", Some(&alice), None, &ctx), "2");
        assert_eq!(
            reg.resolve_text("%worldonline%", Some(&alice), None, &ctx),
            "1"
        );
        assert_eq!(
            reg.resolve_text("%staffonline%", Some(&alice), None, &ctx),
            "1"
        );
        assert_eq!(
            reg.resolve_text("%memory-used%/%memory-max%", None, None, &ctx),
            "512/2048"
        );
        assert_eq!(reg.resolve_text("%tps%", None, None, &ctx), "19.95");
        assert_eq!(
            reg.resolve_text("%date% %time%", None, None, &ctx),
            "2024-01-02 04:04:05"
        );
    }

    #[test]
    fn output_replacements_exact_range_else_and_nested() {
        let mut reg = PlaceholderRegistry::with_builtins();
        let mut map = BTreeMap::new();
        map.insert("0".to_string(), "instant".to_string());
        map.insert("1~50".to_string(), "&a%value%ms (%player%)".to_string());
        map.insert("else".to_string(), "&cHigh".to_string());
        reg.set_output_replacement("%ping%", OutputReplacementPattern::from_map(&map));

        let mut alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        let server = ServerSnapshot::default();

        alice.ping_ms = 0;
        players.insert(alice.id, alice.clone());
        let ctx = PlaceholderContext::new(&server, &players);
        assert_eq!(
            reg.resolve_text("%ping%", Some(&alice), None, &ctx),
            "instant"
        );

        alice.ping_ms = 25;
        players.insert(alice.id, alice.clone());
        let ctx = PlaceholderContext::new(&server, &players);
        assert_eq!(
            reg.resolve_text("%ping%", Some(&alice), None, &ctx),
            "&a25ms (Alice)"
        );

        alice.ping_ms = 250;
        players.insert(alice.id, alice.clone());
        let ctx = PlaceholderContext::new(&server, &players);
        assert_eq!(
            reg.resolve_text("%ping%", Some(&alice), None, &ctx),
            "&cHigh"
        );
    }

    #[test]
    fn refresh_scheduler_respects_intervals_event_only_and_change_detection() {
        let mut reg = PlaceholderRegistry::new();
        reg.register_server("%fast%", 100, |ctx| ctx.server.memory_used_mb.to_string());
        reg.register_server("%event%", EVENT_ONLY_REFRESH_MS, |ctx| {
            ctx.server.memory_max_mb.to_string()
        });
        reg.register_player("%p_ping%", 200, |p, _| p.ping_ms.to_string());

        let mut alice = sample_player(1, "Alice", "world", "default");
        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let mut server = ServerSnapshot {
            memory_used_mb: 100,
            memory_max_mb: 1000,
            ..Default::default()
        };

        let mut sched = PlaceholderRefreshScheduler::new();

        let ctx = PlaceholderContext::new(&server, &players);
        let dirty = sched.tick(0, &reg, &ctx);
        assert_eq!(dirty.len(), 2);

        assert!(sched.tick(50, &reg, &ctx).is_empty());
        assert!(sched.tick(100, &reg, &ctx).is_empty());

        server.memory_used_mb = 200;
        alice.ping_ms = 99;
        players.insert(alice.id, alice.clone());
        let ctx = PlaceholderContext::new(&server, &players);
        let dirty = sched.tick(200, &reg, &ctx);
        assert_eq!(dirty.len(), 2);

        let forced = sched.force_refresh("%event%", 200, &reg, &ctx);
        assert_eq!(
            forced,
            vec![DirtyPlaceholder::Server {
                identifier: "%event%".to_string(),
                value: "1000".to_string(),
            }]
        );
    }

    #[test]
    fn condition_evaluator_supports_and_or_comparisons_permissions_and_named_conditions() {
        let mut reg = PlaceholderRegistry::with_builtins();
        reg.register_condition(
            "vip_or_low_ping",
            ConditionDefinition {
                conditions: vec!["permission:tab.vip".to_string(), "%ping%<50".to_string()],
                condition_type: ConditionType::Or,
                yes: "VIP".to_string(),
                no: "STD".to_string(),
            },
        );

        let mut alice = sample_player(1, "Alice", "world_nether", "admin");
        alice.permissions.insert("tab.vip".to_string());
        alice.ping_ms = 120;

        let mut players = BTreeMap::new();
        players.insert(alice.id, alice.clone());
        let server = ServerSnapshot::default();
        let ctx = PlaceholderContext::new(&server, &players);

        assert!(reg.evaluate_condition("%world%|-world;%ping%>=100", Some(&alice), None, &ctx));
        assert!(reg.evaluate_condition("%world%-|nether;%world%<-_ne", Some(&alice), None, &ctx));
        assert!(!reg.evaluate_condition("%world%=lobby;%ping%<50", Some(&alice), None, &ctx));
        assert!(reg.evaluate_condition(
            "%world%=lobby;%ping%<50|permission:tab.vip;%ping%>100",
            Some(&alice),
            None,
            &ctx
        ));
        assert!(!reg.evaluate_condition("!permission:tab.vip", Some(&alice), None, &ctx));
        assert_eq!(
            reg.resolve_text("%condition:vip_or_low_ping%", Some(&alice), None, &ctx),
            "VIP"
        );
    }
}
