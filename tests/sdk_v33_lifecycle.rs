use std::sync::Arc;

use sunrise_plugin_sdk::actor::VecMessageSink;
use sunrise_plugin_sdk::events::player::{PlayerJoinEvent, PlayerQuitEvent};
use sunrise_plugin_sdk::prelude::{
    CommandActor, CommandResult, Component, LiveServerHost, Location, MockPlayer, MockWorld,
    PlayerId, PluginManager, PluginState, SdkResult, Server, WorldId, dispatch_event_observe,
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
    dispatch_event_observe(&mut host, &mut join)?;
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
    dispatch_event_observe(&mut host, &mut quit)?;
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
    dispatch_event_observe(&mut host, &mut join)?;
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
    dispatch_event_observe(&mut host, &mut join)?;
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

fn temp_data_root(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    std::env::temp_dir().join(format!(
        "sunrise-tab-{label}-{}-{nanos}",
        std::process::id()
    ))
}

fn write_config(root: &std::path::Path, contents: &str) {
    let plugin_dir = root.join(TabPlugin::NAME);
    std::fs::create_dir_all(&plugin_dir).expect("create plugin data dir");
    std::fs::write(plugin_dir.join("tab.toml"), contents).expect("write tab.toml");
}

#[test]
fn data_dir_config_loads_on_enable_and_reload_rereads_it() -> SdkResult<()> {
    let root = temp_data_root("data-dir");
    write_config(
        &root,
        r#"
[header-footer]
header = ["from-disk"]
footer = ["%player%"]
"#,
    );

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(&root);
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
    dispatch_event_observe(&mut host, &mut join)?;
    assert_eq!(
        header_text(&mut host, player_id).as_deref(),
        Some("from-disk")
    );

    write_config(
        &root,
        r#"
[header-footer]
header = ["reloaded-from-disk"]
footer = ["%player%"]
"#,
    );
    let actor = CommandActor::console();
    let mut target = LiveServerHost::new();
    let target_world = WorldId::new("overworld")?;
    target
        .server_mut()
        .add_world(MockWorld::new(target_world.clone()));
    target.server_mut().add_player(MockPlayer::new(
        player_id,
        "Steve",
        Location::at(target_world, 1.0, 64.0, 1.0),
    ));
    let mut sink = VecMessageSink::new();
    let message = ok_text(
        host.commands()
            .dispatch(&actor, &mut target, "/tab reload", &mut sink)?,
        &sink,
    );
    assert!(
        message.contains("Reloaded sunrise-tab configuration"),
        "{message}"
    );
    assert_eq!(
        header_text(&mut target, player_id).as_deref(),
        Some("reloaded-from-disk")
    );

    write_config(&root, "not = [valid");
    let mut invalid_sink = VecMessageSink::new();
    let invalid =
        host.commands()
            .dispatch(&actor, &mut target, "/tab reload", &mut invalid_sink)?;
    assert!(matches!(invalid, CommandResult::Error(_)), "{invalid:?}");
    assert_eq!(
        header_text(&mut target, player_id).as_deref(),
        Some("reloaded-from-disk")
    );

    manager.disable_all(&mut host)?;
    assert!(service.is_empty());
    assert!(host.services().is_empty());
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert_eq!(host.folia_mut().cancel_all_for_plugin(TabPlugin::NAME), 0);
    std::fs::remove_dir_all(&root).ok();
    Ok(())
}

#[test]
fn invalid_data_dir_config_warns_and_keeps_default() -> SdkResult<()> {
    let root = temp_data_root("invalid");
    write_config(&root, "not = [valid");

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(&root);
    manager.enable_all(&mut host)?;
    assert!(
        host.server()
            .logger()
            .entries()
            .iter()
            .any(|entry| entry.message.contains("config error")),
        "expected a warning about the invalid config"
    );
    manager.disable_all(&mut host)?;
    std::fs::remove_dir_all(&root).ok();
    Ok(())
}

#[test]
fn reload_plugin_restores_config_and_tracked_players() -> SdkResult<()> {
    let bundle = TabConfigBundle::from_toml(
        r#"
[header-footer]
header = ["before-reload"]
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
    dispatch_event_observe(&mut host, &mut join)?;
    assert_eq!(service.player_count(), 1);

    manager.reload_plugin(TabPlugin::NAME, &mut host)?;
    assert_eq!(manager.state(TabPlugin::NAME), Some(&PluginState::Enabled));
    assert_eq!(service.player_count(), 1);
    host.tick_folia();
    assert_eq!(
        header_text(&mut host, player_id).as_deref(),
        Some("before-reload")
    );

    manager.disable_all(&mut host)?;
    assert!(service.is_empty());
    assert!(host.services().is_empty());
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert!(host.folia().folia_handle().is_empty());
    Ok(())
}
