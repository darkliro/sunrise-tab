//! `sunrise-plugin-sdk` v5.0.0 host binding for the tab engine.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use sunrise_plugin_sdk::actor::MessageSink;
use sunrise_plugin_sdk::brigadier::ArgumentType;
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::component::Component;
use sunrise_plugin_sdk::error::{SdkError, SdkResult};
use sunrise_plugin_sdk::event::EventPriority;
use sunrise_plugin_sdk::events::player::{PlayerJoinEvent, PlayerQuitEvent};
use sunrise_plugin_sdk::feedback::{
    BossBar, BossBarColor as SdkBossBarColor, BossBarStyle as SdkBossBarStyle,
};
use sunrise_plugin_sdk::folia::FoliaTaskId;
use sunrise_plugin_sdk::identity::PlayerId as SdkPlayerId;
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::plugin::{ApiVersion, CommandResult as SdkCommandResult, PluginMeta};
use sunrise_plugin_sdk::scoreboard::{DisplaySlot, ObjectiveRenderType, Scoreboard};
use sunrise_plugin_sdk::server::ServerContext;
use sunrise_plugin_sdk::world_services::{GameMode, PlaceholderResolver};

use crate::commands::{
    self, CommandSender, PERMISSION_ADMIN, PERMISSION_BOSSBAR_ANNOUNCE, PERMISSION_BOSSBAR_SEND,
    PERMISSION_BOSSBAR_TOGGLE, PERMISSION_DEBUG, PERMISSION_NAMETAG_VISIBILITY, PERMISSION_PARSE,
    PERMISSION_RELOAD, PERMISSION_SCOREBOARD_ANNOUNCE, PERMISSION_SCOREBOARD_SHOW,
    PERMISSION_SCOREBOARD_TOGGLE, PERMISSION_SETCOLLISION, ParsedCommand,
};
use crate::config::{AnimationsConfig, GroupsConfig, TabConfig, TabConfigBundle, UsersConfig};
use crate::engine::{CommandResult as EngineCommandResult, TabEngine};
use crate::{
    BossBarAction, BossBarColor, BossBarStyle, PlayerId, PlayerSnapshot, RenderType,
    ScoreboardAction, TabError, TabPacket,
};

pub const PLUGIN_NAME: &str = "sunrise-tab";
pub const PAPI_SOFT_DEPENDENCY: &str = "sunrise-papi";

const CONFIG_FILE_NAMES: &[&str] = &["tab.toml", "config.toml"];
const GROUPS_FILE_NAME: &str = "groups.toml";
const USERS_FILE_NAME: &str = "users.toml";
const ANIMATIONS_FILE_NAME: &str = "animations.toml";

const REFRESH_DELAY_TICKS: u64 = 1;
const REFRESH_PERIOD_TICKS: u64 = 20;

const COMMAND_PERMISSIONS: &[&str] = &[
    PERMISSION_ADMIN,
    PERMISSION_RELOAD,
    PERMISSION_DEBUG,
    PERMISSION_PARSE,
    PERMISSION_SETCOLLISION,
    PERMISSION_NAMETAG_VISIBILITY,
    PERMISSION_SCOREBOARD_TOGGLE,
    PERMISSION_SCOREBOARD_SHOW,
    PERMISSION_SCOREBOARD_ANNOUNCE,
    PERMISSION_BOSSBAR_TOGGLE,
    PERMISSION_BOSSBAR_SEND,
    PERMISSION_BOSSBAR_ANNOUNCE,
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Snapshot handed to the plugin manager across a dev reload.
#[derive(Debug, Serialize, Deserialize)]
struct PersistedState {
    config: TabConfig,
    groups: GroupsConfig,
    users: UsersConfig,
    animations: AnimationsConfig,
    players: Vec<PlayerSnapshot>,
}

/// Loads `<data_dir>/tab.toml` (or `config.toml`); `Ok(None)` means no config file exists.
fn load_bundle_from_dir(dir: &Path) -> Result<Option<TabConfigBundle>, TabError> {
    let Some(config_path) = CONFIG_FILE_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
    else {
        return Ok(None);
    };
    let config = read_config_file(&config_path)?.unwrap_or_default();
    let groups = read_config_file(&dir.join(GROUPS_FILE_NAME))?.unwrap_or_default();
    let users = read_config_file(&dir.join(USERS_FILE_NAME))?.unwrap_or_default();
    let animations = read_config_file(&dir.join(ANIMATIONS_FILE_NAME))?.unwrap_or_default();
    Ok(Some(TabConfigBundle::from_toml(
        &config,
        &groups,
        &users,
        &animations,
    )?))
}

fn read_config_file(path: &Path) -> Result<Option<String>, TabError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(TabError::Config(format!(
            "failed to read {}: {error}",
            path.display()
        ))),
    }
}

fn plugin_error(error: impl std::fmt::Display) -> SdkError {
    SdkError::PluginError(error.to_string())
}

/// Shared tab engine handle exposed to other plugins through the service registry.
pub struct TabService {
    engine: Mutex<TabEngine>,
    bossbars: Mutex<BTreeMap<PlayerId, BTreeMap<String, BossBar>>>,
    source_dir: Mutex<Option<PathBuf>>,
}

impl TabService {
    pub fn new() -> Result<Self, TabError> {
        Self::with_bundle(TabConfigBundle::default())
    }

    pub fn with_bundle(bundle: TabConfigBundle) -> Result<Self, TabError> {
        Ok(Self {
            engine: Mutex::new(TabEngine::new(bundle)?),
            bossbars: Mutex::new(BTreeMap::new()),
            source_dir: Mutex::new(None),
        })
    }

    /// Points `/tab reload` at the plugin's data directory; `None` reloads the in-memory bundle.
    pub fn set_source_dir(&self, dir: Option<PathBuf>) {
        *lock(&self.source_dir) = dir;
    }

    /// Replaces the active configuration, returning the packets needed to repaint clients.
    pub fn apply_bundle(
        &self,
        bundle: TabConfigBundle,
        now_ms: u64,
    ) -> Result<Vec<TabPacket>, TabError> {
        lock(&self.engine).reload(bundle, now_ms)
    }

    /// Captures the active configuration and tracked players for a dev reload.
    pub fn snapshot(&self) -> (TabConfigBundle, Vec<PlayerSnapshot>) {
        let engine = lock(&self.engine);
        (
            engine.bundle().clone(),
            engine.players().values().cloned().collect(),
        )
    }

    /// Re-applies a snapshot captured by [`TabService::snapshot`].
    pub fn restore(
        &self,
        bundle: TabConfigBundle,
        players: Vec<PlayerSnapshot>,
    ) -> Result<(), TabError> {
        let mut engine = lock(&self.engine);
        let tracked: Vec<PlayerId> = engine.players().keys().copied().collect();
        for player in tracked {
            let _ = engine.on_player_quit(player, now_ms());
        }
        engine.reload(bundle, now_ms())?;
        engine.sync_players(players);
        Ok(())
    }

    pub fn player_count(&self) -> usize {
        lock(&self.engine).players().len()
    }

    pub fn is_empty(&self) -> bool {
        self.player_count() == 0
    }

    pub fn player_names(&self) -> Vec<String> {
        lock(&self.engine)
            .players()
            .values()
            .map(|player| player.name.clone())
            .collect()
    }

    pub fn execute(
        &self,
        sender: &CommandSender,
        input: &str,
        now_ms: u64,
    ) -> Result<EngineCommandResult, TabError> {
        let command = commands::parse(input)?;
        commands::check_permission(sender, &command)?;
        if matches!(command, ParsedCommand::Reload)
            && let Some(dir) = lock(&self.source_dir).clone()
            && let Some(bundle) = load_bundle_from_dir(&dir)?
        {
            let packets = lock(&self.engine).reload(bundle, now_ms)?;
            return Ok(EngineCommandResult {
                messages: vec![commands::RELOAD_MESSAGE.to_string()],
                packets,
            });
        }
        lock(&self.engine).execute_command(sender, input, now_ms)
    }

    /// Applies the packets a command produced to the live server.
    pub fn apply_result(&self, server: &mut dyn ServerContext, result: EngineCommandResult) {
        self.apply(server, result.packets);
    }

    fn handle_join(&self, server: &mut dyn ServerContext, player: SdkPlayerId, now_ms: u64) {
        let snapshot = snapshot_for(server, player, &player.to_string());
        let packets = lock(&self.engine).on_player_join(snapshot, now_ms);
        self.apply(server, packets);
    }

    fn handle_quit(&self, server: &mut dyn ServerContext, player: SdkPlayerId, now_ms: u64) {
        let packets = lock(&self.engine).on_player_quit(PlayerId(player.as_u128()), now_ms);
        self.apply(server, packets);
    }

    /// Refreshes every online player's snapshot and pushes the engine's tab output to them.
    pub fn refresh(&self, server: &mut dyn ServerContext, now_ms: u64) {
        let players = online_snapshots(server);
        let packets = {
            let mut engine = lock(&self.engine);
            engine.sync_players(players);
            engine.tick(now_ms)
        };
        self.apply(server, packets);
    }

    /// Drops every tracked player and the per-player tablist state they own.
    pub fn clear(&self) {
        let mut engine = lock(&self.engine);
        let players: Vec<PlayerId> = engine.players().keys().copied().collect();
        for player in players {
            let _ = engine.on_player_quit(player, now_ms());
        }
        drop(engine);
        lock(&self.bossbars).clear();
    }

    fn apply(&self, server: &mut dyn ServerContext, packets: Vec<TabPacket>) {
        for packet in packets {
            match packet {
                TabPacket::SetHeaderFooter {
                    viewer,
                    header,
                    footer,
                } => {
                    let header = resolve_external_placeholders(server, viewer, header);
                    let footer = resolve_external_placeholders(server, viewer, footer);
                    let header = Component::from_legacy(&header);
                    let footer = Component::from_legacy(&footer);
                    server.with_player(SdkPlayerId::new(viewer.0), &mut |player| {
                        player
                            .set_tab_list_header_footer(Some(header.clone()), Some(footer.clone()));
                    });
                }
                TabPacket::Scoreboard { action, .. } => {
                    apply_scoreboard(server.scoreboard_mut(), action);
                }
                TabPacket::BossBar { viewer, action } => {
                    self.apply_bossbar(server, viewer, action);
                }
                _ => {}
            }
        }
    }

    fn apply_bossbar(
        &self,
        server: &mut dyn ServerContext,
        viewer: PlayerId,
        action: BossBarAction,
    ) {
        let mut bossbars = lock(&self.bossbars);
        let player_bars = bossbars.entry(viewer).or_default();
        let sdk_viewer = SdkPlayerId::new(viewer.0);
        match action {
            BossBarAction::Add {
                id,
                title,
                progress,
                color,
                style,
            } => {
                let Ok(bar) = BossBar::new(
                    Component::from_legacy(&title),
                    sdk_bossbar_color(color),
                    sdk_bossbar_style(style),
                    clamp_progress(progress),
                ) else {
                    return;
                };
                player_bars.insert(id, bar.clone());
                server.feedback_mut().show_boss_bar(sdk_viewer, &bar);
            }
            BossBarAction::Remove { id } => {
                player_bars.remove(&id);
            }
            BossBarAction::UpdateTitle { id, title } => {
                if let Some(bar) = player_bars.get_mut(&id) {
                    bar.set_title(Component::from_legacy(&title));
                    server.feedback_mut().show_boss_bar(sdk_viewer, bar);
                }
            }
            BossBarAction::UpdateProgress { id, progress } => {
                if let Some(bar) = player_bars.get_mut(&id)
                    && bar.set_progress(clamp_progress(progress)).is_ok()
                {
                    server.feedback_mut().show_boss_bar(sdk_viewer, bar);
                }
            }
            BossBarAction::UpdateStyle { id, color, style } => {
                if let Some(bar) = player_bars.get_mut(&id) {
                    bar.set_color(sdk_bossbar_color(color));
                    bar.set_style(sdk_bossbar_style(style));
                    server.feedback_mut().show_boss_bar(sdk_viewer, bar);
                }
            }
        }
    }
}

/// First-party tab engine descriptor; owns the engine and registers the `/tab` command.
pub struct TabPlugin {
    meta: PluginMeta,
    service: Arc<TabService>,
    refresh_task: Option<FoliaTaskId>,
}

impl TabPlugin {
    pub const NAME: &'static str = PLUGIN_NAME;

    pub fn new() -> Result<Self, TabError> {
        Self::with_bundle(TabConfigBundle::default())
    }

    pub fn with_bundle(bundle: TabConfigBundle) -> Result<Self, TabError> {
        let mut meta = PluginMeta::new(PLUGIN_NAME, env!("CARGO_PKG_VERSION"))
            .with_api_version(ApiVersion::new(7, 0));
        meta.soft_depends.push(PAPI_SOFT_DEPENDENCY.to_string());
        Ok(Self {
            meta,
            service: Arc::new(TabService::with_bundle(bundle)?),
            refresh_task: None,
        })
    }

    pub fn service(&self) -> Arc<TabService> {
        Arc::clone(&self.service)
    }
}

impl Plugin for TabPlugin {
    fn meta(&self) -> &PluginMeta {
        &self.meta
    }

    fn on_enable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        let data_dir = ctx.data_dir();
        match load_bundle_from_dir(&data_dir) {
            Ok(Some(bundle)) => {
                if let Err(error) = self.service.apply_bundle(bundle, now_ms()) {
                    ctx.logger().warn(PLUGIN_NAME, &error.to_string());
                }
            }
            Ok(None) => {}
            Err(error) => ctx.logger().warn(PLUGIN_NAME, &error.to_string()),
        }
        self.service.set_source_dir(Some(data_dir));

        ctx.register_service(Arc::clone(&self.service))?;

        let join_service = Arc::clone(&self.service);
        ctx.subscribe::<PlayerJoinEvent>(EventPriority::Normal, move |event, server| {
            join_service.handle_join(server, event.player, now_ms());
        });

        let quit_service = Arc::clone(&self.service);
        ctx.subscribe::<PlayerQuitEvent>(EventPriority::Normal, move |event, server| {
            quit_service.handle_quit(server, event.player, now_ms());
        });

        let refresh_service = Arc::clone(&self.service);
        let owner = ctx.folia_owner();
        let task = ctx.server().global_scheduler_mut().run_at_fixed_rate(
            &owner,
            REFRESH_DELAY_TICKS,
            REFRESH_PERIOD_TICKS,
            Box::new(move |server, _handle| refresh_service.refresh(server, now_ms())),
        )?;
        self.refresh_task = Some(task);

        let command_service = Arc::clone(&self.service);
        ctx.register_command(
            CommandSpec::new("tab")
                .description("Manage the Sunrise tablist, scoreboard, and bossbars")
                .usage("/tab <reload|debug|parse|group|player|nametag|setcollision|scoreboard|bossbar>")
                .arg(ArgSpec::optional("arguments").with_type(ArgumentType::GreedyString)),
            Box::new(move |context, server, sink| {
                run_command(&command_service, context, server, sink)
            }),
        )
    }

    fn on_disable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        if let Some(task) = self.refresh_task.take() {
            let owner = ctx.folia_owner();
            let _ = ctx.server().global_scheduler_mut().cancel(&owner, task);
        }
        self.service.clear();
        Ok(())
    }

    fn save_state(&self) -> SdkResult<Option<Vec<u8>>> {
        let (bundle, players) = self.service.snapshot();
        let state = PersistedState {
            config: bundle.config,
            groups: bundle.groups,
            users: bundle.users,
            animations: bundle.animations,
            players,
        };
        let encoded = toml::to_string(&state).map_err(plugin_error)?;
        Ok(Some(encoded.into_bytes()))
    }

    fn restore_state(&mut self, state: &[u8]) -> SdkResult<()> {
        let text = std::str::from_utf8(state).map_err(plugin_error)?;
        let saved: PersistedState = toml::from_str(text).map_err(plugin_error)?;
        let bundle =
            TabConfigBundle::from_parts(saved.config, saved.groups, saved.users, saved.animations);
        self.service
            .restore(bundle, saved.players)
            .map_err(plugin_error)
    }
}

fn run_command(
    service: &TabService,
    context: &CommandContext<'_>,
    server: &mut dyn ServerContext,
    sink: &mut dyn MessageSink,
) -> SdkCommandResult {
    let sender = sender_for(context, server);
    let input = if context.args.is_empty() {
        format!("/{}", context.label)
    } else {
        format!("/{} {}", context.label, context.args.join(" "))
    };
    match service.execute(&sender, &input, now_ms()) {
        Ok(result) => {
            for message in &result.messages {
                sink.send_message(message);
            }
            service.apply_result(server, result);
            SdkCommandResult::Ok(None)
        }
        Err(error) => error_result(error),
    }
}

fn sender_for(context: &CommandContext<'_>, server: &mut dyn ServerContext) -> CommandSender {
    let actor = context.actor;
    let Some(player_id) = actor.player_id() else {
        return CommandSender::Console;
    };
    let granted: BTreeSet<String> = {
        let permissions = server.permissions();
        COMMAND_PERMISSIONS
            .iter()
            .filter(|node| actor.has_permission(permissions, node))
            .map(|node| (*node).to_string())
            .collect()
    };
    let mut snapshot = snapshot_for(server, player_id, actor.name());
    snapshot.permissions = granted;
    CommandSender::Player(snapshot)
}

fn online_snapshots(server: &mut dyn ServerContext) -> Vec<PlayerSnapshot> {
    let players = server.online_players();
    players
        .into_iter()
        .map(|player| snapshot_for(server, player.id, &player.name))
        .collect()
}

fn snapshot_for(
    server: &mut dyn ServerContext,
    player: SdkPlayerId,
    fallback_name: &str,
) -> PlayerSnapshot {
    let mut snapshot = PlayerSnapshot {
        id: PlayerId(player.as_u128()),
        name: fallback_name.to_string(),
        world: String::new(),
        server: String::new(),
        primary_group: String::new(),
        permissions: BTreeSet::new(),
        ping_ms: 0,
        gamemode: 0,
        health: 20,
        vanished: false,
        bedrock: false,
        protocol_version: 0,
        version_name: String::new(),
    };
    server.with_player(player, &mut |view| {
        snapshot.name = view.name().to_string();
        let location = view.location();
        snapshot.world = location.world.to_string();
        snapshot.gamemode = game_mode_code(view.game_mode());
        snapshot.health = view.health().round() as i32;
        snapshot.ping_ms = i32::try_from(view.ping_ms()).unwrap_or(i32::MAX);
    });
    snapshot
}

fn game_mode_code(mode: GameMode) -> u8 {
    match mode {
        GameMode::Survival => 0,
        GameMode::Creative => 1,
        GameMode::Adventure => 2,
        GameMode::Spectator => 3,
        // `GameMode` is `#[non_exhaustive]`: a mode this build does not know must not read as
        // survival in `%gamemode%`, so it gets a value no real mode uses.
        _ => u8::MAX,
    }
}

fn apply_scoreboard(board: &mut Scoreboard, action: ScoreboardAction) {
    match action {
        ScoreboardAction::CreateObjective {
            name,
            title,
            render_type,
        }
        | ScoreboardAction::UpdateObjective {
            name,
            title,
            render_type,
        } => {
            let title = Component::from_legacy(&title);
            let render_type = objective_render_type(render_type);
            match board.get_objective_mut(&name) {
                Some(existing) => {
                    existing.display_name = title;
                    existing.render_type = render_type;
                }
                None => {
                    let objective = board.register_objective(name, "dummy", title);
                    objective.render_type = render_type;
                }
            }
        }
        ScoreboardAction::RemoveObjective { name } => {
            board.unregister_objective(&name);
        }
        ScoreboardAction::DisplaySidebar { objective } => {
            set_display_slot(board, DisplaySlot::Sidebar, objective.as_deref());
        }
        ScoreboardAction::DisplayPlayerList { objective } => {
            set_display_slot(board, DisplaySlot::PlayerList, objective.as_deref());
        }
        ScoreboardAction::DisplayBelowName { objective } => {
            set_display_slot(board, DisplaySlot::BelowName, objective.as_deref());
        }
        ScoreboardAction::SetScore {
            objective,
            holder,
            score,
            ..
        } => {
            if let Some(target) = board.get_objective_mut(&objective) {
                target.set_score(holder, score);
            }
        }
        ScoreboardAction::ResetScore { objective, holder } => {
            if let Some(target) = board.get_objective_mut(&objective) {
                target.reset_score(&holder);
            }
        }
    }
}

fn resolve_external_placeholders(
    server: &dyn ServerContext,
    viewer: PlayerId,
    text: String,
) -> String {
    let Some(resolver) = server.services().get::<Arc<dyn PlaceholderResolver>>() else {
        return text;
    };
    resolver.resolve(Some(SdkPlayerId::new(viewer.0)), &text)
}

fn set_display_slot(board: &mut Scoreboard, slot: DisplaySlot, objective: Option<&str>) {
    for existing in board.objectives.values_mut() {
        if existing.display_slot == Some(slot) {
            existing.display_slot = None;
        }
    }
    if let Some(name) = objective
        && let Some(target) = board.get_objective_mut(name)
    {
        target.display_slot = Some(slot);
    }
}

fn objective_render_type(render_type: RenderType) -> ObjectiveRenderType {
    match render_type {
        RenderType::Integer => ObjectiveRenderType::Integer,
        RenderType::Hearts => ObjectiveRenderType::Hearts,
    }
}

fn sdk_bossbar_color(color: BossBarColor) -> SdkBossBarColor {
    match color {
        BossBarColor::Pink => SdkBossBarColor::Pink,
        BossBarColor::Blue => SdkBossBarColor::Blue,
        BossBarColor::Red => SdkBossBarColor::Red,
        BossBarColor::Green => SdkBossBarColor::Green,
        BossBarColor::Yellow => SdkBossBarColor::Yellow,
        BossBarColor::Purple => SdkBossBarColor::Purple,
        BossBarColor::White => SdkBossBarColor::White,
    }
}

fn sdk_bossbar_style(style: BossBarStyle) -> SdkBossBarStyle {
    match style {
        BossBarStyle::Progress => SdkBossBarStyle::Progress,
        BossBarStyle::Notched6 => SdkBossBarStyle::Notched6,
        BossBarStyle::Notched10 => SdkBossBarStyle::Notched10,
        BossBarStyle::Notched12 => SdkBossBarStyle::Notched12,
        BossBarStyle::Notched20 => SdkBossBarStyle::Notched20,
    }
}

fn clamp_progress(progress: f32) -> f32 {
    if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn error_result(error: TabError) -> SdkCommandResult {
    match &error {
        TabError::PermissionDenied(node) => {
            SdkCommandResult::Denied(format!("missing permission: {node}"))
        }
        TabError::InvalidCommand(_) => SdkCommandResult::Usage(error.to_string()),
        _ => SdkCommandResult::Error(error.to_string()),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
