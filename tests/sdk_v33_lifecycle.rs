use std::sync::Arc;

use sunrise_plugin_sdk::actor::VecMessageSink;
use sunrise_plugin_sdk::events::player::{PlayerJoinEvent, PlayerQuitEvent};
use sunrise_plugin_sdk::prelude::{
    CommandActor, CommandResult, LiveServerHost, Location, MockPlayer, MockWorld, PlayerId,
    PluginManager, PluginState, SdkResult, WorldId, dispatch_event,
};
use sunrise_tab::sdk_plugin::{TabPlugin, TabService};

fn ok_text(result: CommandResult, sink: &VecMessageSink) -> String {
    match result {
        CommandResult::Ok(_) => sink.messages().join("\n"),
        other => panic!("expected command success, got {other:?}"),
    }
}

#[test]
fn tab_plugin_boots_and_tears_down_in_live_host() -> SdkResult<()> {
    let plugin = TabPlugin::new()
        .map_err(|error| sunrise_plugin_sdk::error::SdkError::PluginError(error.to_string()))?;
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
    assert!(service.is_empty());
    Ok(())
}
