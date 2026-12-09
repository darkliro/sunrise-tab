use std::collections::{BTreeMap, BTreeSet};

use crate::TabError;
use crate::config::{AnimationDefinition, AnimationsConfig};

pub const ANIMATION_PREFIX: &str = "%animation:";
pub const DEFAULT_MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Animation {
    change_interval_ms: u64,
    frames: Vec<String>,
}

impl Animation {
    pub fn new(change_interval_ms: u64, frames: Vec<String>) -> Result<Self, TabError> {
        if change_interval_ms == 0 {
            return Err(TabError::Config(
                "animation change_interval_ms must be > 0".to_string(),
            ));
        }
        if frames.is_empty() {
            return Err(TabError::Config(
                "animation must define at least one text frame".to_string(),
            ));
        }
        Ok(Self {
            change_interval_ms,
            frames,
        })
    }

    pub fn from_definition(name: &str, def: &AnimationDefinition) -> Result<Self, TabError> {
        if def.change_interval_ms == 0 {
            return Err(TabError::Config(format!(
                "animation '{name}' change_interval_ms must be > 0"
            )));
        }
        if def.texts.is_empty() {
            return Err(TabError::Config(format!(
                "animation '{name}' must define at least one text frame"
            )));
        }
        Ok(Self {
            change_interval_ms: def.change_interval_ms,
            frames: def.texts.clone(),
        })
    }

    pub fn change_interval_ms(&self) -> u64 {
        self.change_interval_ms
    }

    pub fn frames(&self) -> &[String] {
        &self.frames
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn frame_index_at(&self, now_ms: u64) -> usize {
        ((now_ms / self.change_interval_ms) as usize) % self.frames.len()
    }

    pub fn frame_at(&self, now_ms: u64) -> &str {
        &self.frames[self.frame_index_at(now_ms)]
    }

    pub fn next_change_ms(&self, now_ms: u64) -> u64 {
        let step = now_ms / self.change_interval_ms;
        step.saturating_add(1)
            .saturating_mul(self.change_interval_ms)
    }

    pub fn changed_between(&self, prev_ms: u64, now_ms: u64) -> bool {
        self.frame_index_at(prev_ms) != self.frame_index_at(now_ms)
    }
}

#[derive(Debug, Clone)]
pub struct AnimationEngine {
    animations: BTreeMap<String, Animation>,
    last_frame_indices: BTreeMap<String, usize>,
    max_depth: usize,
}

impl Default for AnimationEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimationEngine {
    pub fn new() -> Self {
        Self {
            animations: BTreeMap::new(),
            last_frame_indices: BTreeMap::new(),
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }

    pub fn with_max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth.max(1);
        self
    }

    pub fn from_config(config: &AnimationsConfig) -> Result<Self, TabError> {
        let mut engine = Self::new();
        engine.reload(config)?;
        Ok(engine)
    }

    pub fn from_toml(input: &str) -> Result<Self, TabError> {
        let config = AnimationsConfig::from_toml(input)?;
        Self::from_config(&config)
    }

    pub fn reload(&mut self, config: &AnimationsConfig) -> Result<(), TabError> {
        let mut next = BTreeMap::new();
        for (name, def) in &config.animations {
            next.insert(name.clone(), Animation::from_definition(name, def)?);
        }
        self.animations = next;
        self.last_frame_indices.clear();
        Ok(())
    }

    pub fn register(&mut self, name: impl Into<String>, animation: Animation) {
        let name = name.into();
        self.last_frame_indices.remove(&name);
        self.animations.insert(name, animation);
    }

    pub fn remove(&mut self, name: &str) -> Option<Animation> {
        self.last_frame_indices.remove(name);
        self.animations.remove(name)
    }

    pub fn get(&self, name: &str) -> Option<&Animation> {
        self.animations.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.animations.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.animations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.animations.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.animations.keys().map(String::as_str)
    }

    pub fn current_frame(&self, name: &str, now_ms: u64) -> Option<&str> {
        self.animations.get(name).map(|anim| anim.frame_at(now_ms))
    }

    pub fn tick(&mut self, now_ms: u64) -> BTreeSet<String> {
        let mut changed = BTreeSet::new();
        for (name, anim) in &self.animations {
            let idx = anim.frame_index_at(now_ms);
            match self.last_frame_indices.get(name) {
                Some(&prev) if prev == idx => {}
                _ => {
                    self.last_frame_indices.insert(name.clone(), idx);
                    changed.insert(name.clone());
                }
            }
        }
        changed
    }

    pub fn next_change_ms(&self, now_ms: u64) -> Option<u64> {
        self.animations
            .values()
            .filter(|anim| anim.frame_count() > 1)
            .map(|anim| anim.next_change_ms(now_ms))
            .min()
    }

    pub fn resolve_animation(&self, name: &str, now_ms: u64) -> Option<String> {
        let mut noop = |_: &str| None;
        self.resolve_animation_with(name, now_ms, &mut noop)
    }

    pub fn resolve_animation_with<F>(
        &self,
        name: &str,
        now_ms: u64,
        resolve_placeholder: &mut F,
    ) -> Option<String>
    where
        F: FnMut(&str) -> Option<String>,
    {
        let frame = self.current_frame(name, now_ms)?;
        let mut active = BTreeSet::new();
        active.insert(name.to_string());
        Some(self.expand_str(frame, now_ms, resolve_placeholder, &mut active, 1))
    }

    pub fn resolve_text(&self, input: &str, now_ms: u64) -> String {
        let mut noop = |_: &str| None;
        self.resolve_text_with(input, now_ms, &mut noop)
    }

    pub fn resolve_text_with<F>(
        &self,
        input: &str,
        now_ms: u64,
        resolve_placeholder: &mut F,
    ) -> String
    where
        F: FnMut(&str) -> Option<String>,
    {
        let mut active = BTreeSet::new();
        self.expand_str(input, now_ms, resolve_placeholder, &mut active, 0)
    }

    fn expand_str<F>(
        &self,
        input: &str,
        now_ms: u64,
        resolve_placeholder: &mut F,
        active: &mut BTreeSet<String>,
        depth: usize,
    ) -> String
    where
        F: FnMut(&str) -> Option<String>,
    {
        if depth >= self.max_depth || !input.contains('%') {
            return input.to_string();
        }

        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] != b'%' {
                let next_pct = input[i..].find('%').map_or(bytes.len(), |off| i + off);
                out.push_str(&input[i..next_pct]);
                i = next_pct;
                continue;
            }

            if input[i..].starts_with(ANIMATION_PREFIX)
                && let Some((raw_name, end_idx)) =
                    parse_animation_token(&input[i + ANIMATION_PREFIX.len()..])
            {
                let total_end = i + ANIMATION_PREFIX.len() + end_idx;
                let resolved_name = if raw_name.contains('%') {
                    self.expand_str(raw_name, now_ms, resolve_placeholder, active, depth + 1)
                } else {
                    raw_name.to_string()
                };

                if !active.contains(&resolved_name)
                    && let Some(frame) = self.current_frame(&resolved_name, now_ms)
                {
                    active.insert(resolved_name.clone());
                    let expanded =
                        self.expand_str(frame, now_ms, resolve_placeholder, active, depth + 1);
                    active.remove(&resolved_name);
                    out.push_str(&expanded);
                    i = total_end;
                    continue;
                }

                out.push_str(&input[i..total_end]);
                i = total_end;
                continue;
            }

            if let Some(close_rel) = find_simple_placeholder_end(&input[i + 1..]) {
                let token_end = i + 1 + close_rel + 1;
                let token = &input[i..token_end];
                if let Some(replacement) = resolve_placeholder(token) {
                    let expanded = if replacement.contains('%') {
                        self.expand_str(
                            &replacement,
                            now_ms,
                            resolve_placeholder,
                            active,
                            depth + 1,
                        )
                    } else {
                        replacement
                    };
                    out.push_str(&expanded);
                    i = token_end;
                    continue;
                }
                out.push_str(token);
                i = token_end;
                continue;
            }

            out.push('%');
            i += 1;
        }

        out
    }
}

pub fn has_animation_placeholder(input: &str) -> bool {
    input.contains(ANIMATION_PREFIX)
}

pub fn extract_animation_names(input: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = input;
    while let Some(pos) = rest.find(ANIMATION_PREFIX) {
        let after_prefix = &rest[pos + ANIMATION_PREFIX.len()..];
        if let Some((name, end_idx)) = parse_animation_token(after_prefix) {
            if !name.is_empty() && !names.iter().any(|existing| existing == name) {
                names.push(name.to_string());
            }
            rest = &after_prefix[end_idx..];
        } else {
            rest = after_prefix;
        }
    }
    names
}

// Parses `<name>%`, supporting a nested `%...%` placeholder as `<name>` (e.g. `%animation:%rank%%`).
fn parse_animation_token(after_prefix: &str) -> Option<(&str, usize)> {
    let bytes = after_prefix.as_bytes();
    let mut i = 0;
    let mut in_nested = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            return None;
        }
        if b == b'%' {
            if in_nested {
                in_nested = false;
                i += 1;
                continue;
            }
            if i == 0 {
                in_nested = true;
                i += 1;
                continue;
            }
            return Some((&after_prefix[..i], i + 1));
        }
        i += 1;
    }

    None
}

fn find_simple_placeholder_end(after_open: &str) -> Option<usize> {
    for (idx, ch) in after_open.char_indices() {
        if ch.is_whitespace() {
            return None;
        }
        if ch == '%' {
            return (idx > 0).then_some(idx);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_engine() -> AnimationEngine {
        let toml = r#"
[logo]
change-interval = 200
texts = ["&aS", "&bU", "&cN"]

[fast]
change-interval = 50
texts = ["1", "2"]

[static_anim]
change-interval = 1000
texts = ["ONLY"]
"#;
        AnimationEngine::from_toml(toml).expect("valid animations toml")
    }

    #[test]
    fn cycles_frames_by_change_interval_and_wraps_around() {
        let engine = sample_engine();
        assert_eq!(engine.current_frame("logo", 0), Some("&aS"));
        assert_eq!(engine.current_frame("logo", 199), Some("&aS"));
        assert_eq!(engine.current_frame("logo", 200), Some("&bU"));
        assert_eq!(engine.current_frame("logo", 400), Some("&cN"));
        assert_eq!(engine.current_frame("logo", 600), Some("&aS"));
        assert_eq!(engine.current_frame("logo", 1_000), Some("&cN"));
        assert_eq!(engine.current_frame("missing", 0), None);
    }

    #[test]
    fn validates_zero_interval_and_empty_frames() {
        assert!(matches!(
            Animation::new(0, vec!["x".to_string()]),
            Err(TabError::Config(_))
        ));
        assert!(matches!(
            Animation::new(100, vec![]),
            Err(TabError::Config(_))
        ));
    }

    #[test]
    fn tick_reports_only_changed_animations_and_next_change_ms() {
        let mut engine = sample_engine();

        let initial = engine.tick(0);
        assert_eq!(initial.len(), 3);
        assert_eq!(engine.next_change_ms(0), Some(50));

        assert!(engine.tick(25).is_empty());

        let at_50 = engine.tick(50);
        assert_eq!(at_50, BTreeSet::from(["fast".to_string()]));
        assert_eq!(engine.next_change_ms(50), Some(100));

        let at_200 = engine.tick(200);
        assert_eq!(
            at_200,
            BTreeSet::from(["fast".to_string(), "logo".to_string()])
        );
    }

    #[test]
    fn resolves_animation_placeholders_and_preserves_unknowns_and_literals() {
        let engine = sample_engine();
        assert_eq!(
            engine.resolve_text("100% %animation:logo% / %animation:missing%", 200),
            "100% &bU / %animation:missing%"
        );
    }

    #[test]
    fn resolves_nested_animations_and_external_placeholders() {
        let mut engine = sample_engine();
        engine.register(
            "banner",
            Animation::new(
                100,
                vec![
                    "[%animation:logo%] Hi %player%".to_string(),
                    "[%animation:fast%] %rank_badge%".to_string(),
                ],
            )
            .unwrap(),
        );

        let mut resolver = |token: &str| match token {
            "%player%" => Some("Steve".to_string()),
            "%rank_badge%" => Some("VIP-%animation:logo%".to_string()),
            _ => None,
        };

        assert_eq!(
            engine.resolve_text_with("%animation:banner%", 0, &mut resolver),
            "[&aS] Hi Steve"
        );
        assert_eq!(
            engine.resolve_text_with("%animation:banner%", 100, &mut resolver),
            "[1] VIP-&aS"
        );
        assert_eq!(
            engine.resolve_text_with("%animation:banner%", 250, &mut resolver),
            "[&bU] Hi Steve"
        );
    }

    #[test]
    fn resolves_adjacent_and_dynamic_nested_animation_names() {
        let engine = sample_engine();
        let mut resolver = |token: &str| match token {
            "%anim_name%" => Some("logo".to_string()),
            _ => None,
        };

        assert_eq!(
            engine.resolve_text("%animation:logo%%animation:fast%", 200),
            "&bU1"
        );
        assert_eq!(
            engine.resolve_text_with("Dyn: %animation:%anim_name%%!", 400, &mut resolver),
            "Dyn: &cN!"
        );
    }

    #[test]
    fn breaks_direct_and_mutual_animation_cycles_safely() {
        let mut engine = AnimationEngine::new();
        engine.register(
            "self_loop",
            Animation::new(100, vec!["[%animation:self_loop%]".to_string()]).unwrap(),
        );
        engine.register(
            "ping",
            Animation::new(100, vec!["P(%animation:pong%)".to_string()]).unwrap(),
        );
        engine.register(
            "pong",
            Animation::new(100, vec!["Q(%animation:ping%)".to_string()]).unwrap(),
        );

        assert_eq!(
            engine.resolve_text("%animation:self_loop%", 0),
            "[%animation:self_loop%]"
        );
        assert_eq!(
            engine.resolve_text("%animation:ping%", 0),
            "P(Q(%animation:ping%))"
        );
    }

    #[test]
    fn extracts_unique_animation_names() {
        assert!(has_animation_placeholder("a %animation:logo% b"));
        assert!(!has_animation_placeholder("no animations here"));
        assert_eq!(
            extract_animation_names("%animation:logo% %animation:fast% %animation:logo%"),
            vec!["logo".to_string(), "fast".to_string()]
        );
    }
}
