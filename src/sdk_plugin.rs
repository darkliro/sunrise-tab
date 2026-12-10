//! `sunrise-plugin-sdk` v3.3.0 host binding for the tab engine.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use sunrise_plugin_sdk::actor::MessageSink;
use sunrise_plugin_sdk::brigadier::ArgumentType;
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::EventPriority;
use sunrise_plugin_sdk::events::player::{PlayerJoinEvent, PlayerQuitEvent};
use sunrise_plugin_sdk::identity::PlayerId as SdkPlayerId;
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::plugin::{CommandResult as SdkCommandResult, PluginMeta};
use sunrise_plugin_sdk::server::ServerContext;
use sunrise_plugin_sdk::world_services::GameMode;

use crate::commands::{
    CommandSender, PERMISSION_ADMIN, PERMISSION_BOSSBAR_ANNOUNCE, PERMISSION_BOSSBAR_SEND,
    PERMISSION_BOSSBAR_TOGGLE, PERMISSION_DEBUG, PERMISSION_NAMETAG_VISIBILITY, PERMISSION_PARSE,
    PERMISSION_RELOAD, PERMISSION_SCOREBOARD_ANNOUNCE, PERMISSION_SCOREBOARD_SHOW,
    PERMISSION_SCOREBOARD_TOGGLE, PERMISSION_SETCOLLISION,
};
use crate::config::TabConfigBundle;
use crate::engine::{CommandResult as EngineCommandResult, TabEngine};
use crate::{PlayerId, PlayerSnapshot, TabError};

pub const PLUGIN_NAME: &str = "sunrise-tab";
pub const PAPI_SOFT_DEPENDENCY: &str = "sunrise-papi";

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

/// Shared tab engine handle exposed to other plugins through the service registry.
pub struct TabService {
    engine: Mutex<TabEngine>,
}

impl TabService {
    pub fn new() -> Result<Self, TabError> {
        Self::with_bundle(TabConfigBundle::default())
    }

    pub fn with_bundle(bundle: TabConfigBundle) -> Result<Self, TabError> {
        Ok(Self {
            engine: Mutex::new(TabEngine::new(bundle)?),
        })
    }

    fn lock(&self) -> MutexGuard<'_, TabEngine> {
        self.engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn player_count(&self) -> usize {
        self.lock().players().len()
    }

    pub fn is_empty(&self) -> bool {
        self.player_count() == 0
    }

    pub fn player_names(&self) -> Vec<String> {
        self.lock()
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
        self.lock().execute_command(sender, input, now_ms)
    }

    fn on_join(&self, player: PlayerSnapshot, now_ms: u64) {
        let _ = self.lock().on_player_join(player, now_ms);
    }

    fn on_quit(&self, player: PlayerId, now_ms: u64) {
        let _ = self.lock().on_player_quit(player, now_ms);
    }

    /// Drops every tracked player and the per-player tablist state they own.
    pub fn clear(&self) {
        let mut engine = self.lock();
        let players: Vec<PlayerId> = engine.players().keys().copied().collect();
        for player in players {
            let _ = engine.on_player_quit(player, now_ms());
        }
    }
}

/// First-party tab engine descriptor; owns the engine and registers the `/tab` command.
pub struct TabPlugin {
    meta: PluginMeta,
    service: Arc<TabService>,
}

impl TabPlugin {
    pub const NAME: &'static str = PLUGIN_NAME;

    pub fn new() -> Result<Self, TabError> {
        let mut meta = PluginMeta::new(PLUGIN_NAME, env!("CARGO_PKG_VERSION"));
        meta.soft_depends.push(PAPI_SOFT_DEPENDENCY.to_string());
        Ok(Self {
            meta,
            service: Arc::new(TabService::new()?),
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
        ctx.register_service(Arc::clone(&self.service))?;

        let join_service = Arc::clone(&self.service);
        ctx.subscribe::<PlayerJoinEvent>(EventPriority::Normal, move |event, server| {
            let snapshot = snapshot_for(server, event.player, &event.player.to_string());
            join_service.on_join(snapshot, now_ms());
        });

        let quit_service = Arc::clone(&self.service);
        ctx.subscribe::<PlayerQuitEvent>(EventPriority::Normal, move |event, _server| {
            quit_service.on_quit(PlayerId(event.player.as_u128()), now_ms());
        });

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

    fn on_disable(&mut self, _ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        self.service.clear();
        Ok(())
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
            for message in result.messages {
                sink.send_message(&message);
            }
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
