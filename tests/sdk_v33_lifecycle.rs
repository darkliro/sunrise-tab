use std::sync::Arc;

use sunrise_plugin_sdk::actor::VecMessageSink;
use sunrise_plugin_sdk::events::player::{PlayerJoinEvent, PlayerQuitEvent};
use sunrise_plugin_sdk::prelude::{
    CommandActor, CommandResult, Component, LiveServerHost, Location, MockPlayer, MockWorld,
    PlayerId, PluginManager, PluginState, SdkResult, Server, WorldId, dispatch_event,
};
use sunrise_tab::config::TabConfigBundle;
use sunrise_tab::sdk_plugin::{TabPlugin, TabService};

fn ok_text(result: CommandResult, sink: &VecMessageSink) -> String {
    match result {
        CommandResult::Ok(_) => sink.messages().join("\n"),
        other => panic!("expected command success, got {other:?}"),
    }
}

fn plugin_error(error: impl std::fmt::Display) -> sunrise_plugin_sdk::error::SdkError {
    sunrise_plugin_sdk::error::SdkError::PluginError(error.to_string())
}

fn header_text(host: &mut LiveServerHost, player: PlayerId) -> Option<String> {
    let mut header = None;
    <LiveServerHost as Server>::with_player(host, player, &mut |view| {
        header = view.tab_list_header().map(Component::to_plain_text);
    });
    header
}

fn footer_text(host: &mut LiveServerHost, player: PlayerId) -> Option<String> {
    let mut footer = None;
    <LiveServerHost as Server>::with_player(host, player, &mut |view| {
        footer = view.tab_list_footer().map(Component::to_plain_text);
    });
    footer
}

#[test]
fn tab_plugin_boots_and_tears_down_in_live_host() -> SdkResult<()> {
    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    let world = WorldId::new("overworld")?;
    host.server_mut().add_world(MockWorld::new(world.clone()));
    let player_id = PlayerId::new(42);
    host.server_mut().add_player(MockPlayer::new(
        player_id,
        "Steve",
        Location::at(world, 1.0, 64.0, 1.0),
    ));

    assert_eq!(
        manager.enable_all(&mut host)?,
        vec![TabPlugin::NAME.to_string()]
    );
    assert_eq!(manager.state(TabPlugin::NAME), Some(&PluginState::Enabled));

    let registered = host.services().require::<TabService>()?;
    assert!(Arc::ptr_eq(&registered, &service));
    assert!(service.is_empty());
    assert_eq!(service.player_count(), 0);

    let mut join = PlayerJoinEvent {
        player: player_id,
        join_message: None,
    };
    dispatch_event(&mut host, &mut join)?;
    assert_eq!(service.player_count(), 1);
    assert_eq!(service.player_names(), vec!["Steve".to_string()]);

    let actor = CommandActor::console();
    let mut target = LiveServerHost::new();
    let mut debug_sink = VecMessageSink::new();
    let debug = ok_text(
        host.commands()
            .dispatch(&actor, &mut target, "/tab debug Steve", &mut debug_sink)?,
        &debug_sink,
    );
    assert!(debug.contains("=== Steve ==="), "{debug}");
    assert!(debug.contains(&player_id.to_string()), "{debug}");
    assert_eq!(service.player_count(), 1);

    let mut reload_sink = VecMessageSink::new();
    let reloaded = ok_text(
        host.commands()
            .dispatch(&actor, &mut target, "/tab reload", &mut reload_sink)?,
        &reload_sink,
    );
    assert!(
        reloaded.contains("Reloaded sunrise-tab configuration"),
        "{reloaded}"
    );

    let mut quit = PlayerQuitEvent {
        player: player_id,
        quit_message: None,
    };
    dispatch_event(&mut host, &mut quit)?;
    assert_eq!(service.player_count(), 0);
    assert!(service.is_empty());

    manager.disable_all(&mut host)?;
    assert_eq!(manager.state(TabPlugin::NAME), Some(&PluginState::Disabled));
    assert!(host.services().is_empty());
    assert!(host.services().get::<TabService>().is_none());
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert!(host.folia().folia_handle().is_empty());
    assert_eq!(host.folia_mut().cancel_all_for_plugin(TabPlugin::NAME), 0);
    assert!(service.is_empty());
    Ok(())
}

#[test]
fn live_header_footer_render_on_join_and_refresh_on_tick() -> SdkResult<()> {
    let bundle = TabConfigBundle::from_toml(
        r#"
[header-footer]
header = ["HP %health%"]
footer = ["%player%"]
"#,
        "",
        "",
        "",
    )
    .map_err(plugin_error)?;
    let plugin = TabPlugin::with_bundle(bundle).map_err(plugin_error)?;
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    let world = WorldId::new("overworld")?;
    host.server_mut().add_world(MockWorld::new(world.clone()));
    let player_id = PlayerId::new(42);
    host.server_mut().add_player(MockPlayer::new(
        player_id,
        "Steve",
        Location::at(world, 1.0, 64.0, 1.0),
    ));
    manager.enable_all(&mut host)?;

    let mut join = PlayerJoinEvent {
        player: player_id,
        join_message: None,
    };
    dispatch_event(&mut host, &mut join)?;
    assert_eq!(service.player_count(), 1);
    assert_eq!(header_text(&mut host, player_id).as_deref(), Some("HP 20"));
    assert_eq!(footer_text(&mut host, player_id).as_deref(), Some("Steve"));

    <LiveServerHost as Server>::with_player(&mut host, player_id, &mut |view| {
        let _ = view.set_health(7.0);
    });
    host.tick_folia();
    assert_eq!(header_text(&mut host, player_id).as_deref(), Some("HP 7"));
    assert_eq!(footer_text(&mut host, player_id).as_deref(), Some("Steve"));

    manager.disable_all(&mut host)?;
    assert!(service.is_empty());
    assert!(host.services().is_empty());
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert_eq!(host.folia_mut().cancel_all_for_plugin(TabPlugin::NAME), 0);
    Ok(())
}

struct ExternalResolver;

impl sunrise_plugin_sdk::world_services::PlaceholderResolver for ExternalResolver {
    fn resolve(&self, _player: Option<PlayerId>, input: &str) -> String {
        input.replace("%external%", "from-service")
    }
}

#[test]
fn external_resolver_service_fills_header_and_footer() -> SdkResult<()> {
    let bundle = TabConfigBundle::from_toml(
        r#"
[header-footer]
header = ["%external%"]
footer = ["a %external% b"]
"#,
        "",
        "",
        "",
    )
    .map_err(plugin_error)?;
    let plugin = TabPlugin::with_bundle(bundle).map_err(plugin_error)?;
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    let resolver: Arc<dyn sunrise_plugin_sdk::world_services::PlaceholderResolver> =
        Arc::new(ExternalResolver);
    let owner = host.service_owner("tab-tests");
    host.services_mut().register(owner, Arc::new(resolver))?;

    let world = WorldId::new("overworld")?;
    host.server_mut().add_world(MockWorld::new(world.clone()));
    let player_id = PlayerId::new(42);
    host.server_mut().add_player(MockPlayer::new(
        player_id,
        "Steve",
        Location::at(world, 1.0, 64.0, 1.0),
    ));
    manager.enable_all(&mut host)?;

    let mut join = PlayerJoinEvent {
        player: player_id,
        join_message: None,
    };
    dispatch_event(&mut host, &mut join)?;
    assert_eq!(
        header_text(&mut host, player_id).as_deref(),
        Some("from-service")
    );
    assert_eq!(
        footer_text(&mut host, player_id).as_deref(),
        Some("a from-service b")
    );

    manager.disable_all(&mut host)?;
    Ok(())
}
