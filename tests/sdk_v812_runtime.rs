use std::sync::Arc;

use sunrise_plugin_sdk::actor::VecMessageSink;
use sunrise_plugin_sdk::events::player::PlayerJoinEvent;
use sunrise_plugin_sdk::prelude::{
    CommandActor, CommandResult, LiveServerHost, Location, MockPlayer, MockWorld, PlayerId,
    PluginManager, SdkResult, WorldId, dispatch_event_observe,
};
use sunrise_plugin_sdk::world::WorldUuid;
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

fn host_with_player(root: &std::path::Path) -> SdkResult<LiveServerHost> {
    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(root);
    let world = WorldId::new("overworld")?;
    host.server_mut().add_world(MockWorld::new(world.clone()));
    host.server_mut().add_player(MockPlayer::new(
        PlayerId::new(42),
        "Steve",
        Location::at(world, 1.0, 64.0, 1.0),
    ));
    Ok(host)
}

fn join_steve(host: &mut LiveServerHost) -> SdkResult<()> {
    let mut join = PlayerJoinEvent {
        player: PlayerId::new(42),
        join_message: None,
    };
    dispatch_event_observe(host, &mut join)
}

#[test]
fn runtime_group_and_player_edits_survive_restart_and_reload() -> SdkResult<()> {
    let root = temp_data_root("runtime-edits");
    write_config(&root, "");

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    let mut host = host_with_player(&root)?;
    manager.enable_all(&mut host)?;
    join_steve(&mut host)?;

    let actor = CommandActor::console();
    let mut target = LiveServerHost::new();
    let mut sink = VecMessageSink::new();
    let group = ok_text(
        host.commands().dispatch(
            &actor,
            &mut target,
            "/tab group _DEFAULT_ tabsuffix &7G",
            &mut sink,
        )?,
        &sink,
    );
    assert!(group.contains("tabsuffix"), "{group}");
    let mut sink = VecMessageSink::new();
    let player = ok_text(
        host.commands().dispatch(
            &actor,
            &mut target,
            "/tab player Steve tabprefix &aP",
            &mut sink,
        )?,
        &sink,
    );
    assert!(player.contains("tabprefix"), "{player}");

    let plugin_dir = root.join(TabPlugin::NAME);
    let groups = std::fs::read_to_string(plugin_dir.join("groups.toml")).expect("groups saved");
    let users = std::fs::read_to_string(plugin_dir.join("users.toml")).expect("users saved");
    assert!(
        groups.contains("_DEFAULT_") && groups.contains("&7G"),
        "{groups}"
    );
    assert!(
        users.contains("tabprefix") && users.contains("&aP"),
        "{users}"
    );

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
    let mut debug_sink = VecMessageSink::new();
    let debug = ok_text(
        host.commands()
            .dispatch(&actor, &mut target, "/tab debug Steve", &mut debug_sink)?,
        &debug_sink,
    );
    assert!(debug.contains("tabprefix: &aP"), "{debug}");
    assert!(debug.contains("tabsuffix: &7G"), "{debug}");

    manager.disable_all(&mut host)?;
    std::fs::remove_file(plugin_dir.join("tab.toml")).expect("remove tab.toml");

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    let mut host = host_with_player(&root)?;
    manager.enable_all(&mut host)?;
    join_steve(&mut host)?;
    let actor = CommandActor::console();
    let mut target = LiveServerHost::new();
    let mut debug_sink = VecMessageSink::new();
    let debug = ok_text(
        host.commands()
            .dispatch(&actor, &mut target, "/tab debug Steve", &mut debug_sink)?,
        &debug_sink,
    );
    assert!(debug.contains("tabprefix: &aP"), "{debug}");
    assert!(debug.contains("tabsuffix: &7G"), "{debug}");

    manager.disable_all(&mut host)?;
    std::fs::remove_dir_all(&root).ok();
    Ok(())
}

#[test]
fn on_disable_flushes_runtime_configuration_changes() -> SdkResult<()> {
    let root = temp_data_root("disable-flush");
    write_config(&root, "");

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    let mut host = host_with_player(&root)?;
    manager.enable_all(&mut host)?;

    let mut bundle = service.snapshot().0;
    bundle.set_group_property("vip", None, "tabprefix", "&dVIP");
    service.apply_bundle(bundle, 0).map_err(plugin_error)?;
    manager.disable_all(&mut host)?;

    let saved = std::fs::read_to_string(root.join(TabPlugin::NAME).join("groups.toml"))
        .expect("groups saved on disable");
    assert!(saved.contains("vip") && saved.contains("&dVIP"), "{saved}");
    std::fs::remove_dir_all(&root).ok();
    Ok(())
}

#[test]
fn tracks_world_uuids_with_fallback_and_clears_on_disable() -> SdkResult<()> {
    let root = temp_data_root("world-uuid");
    let overworld = WorldId::new("overworld")?;
    let creative = WorldId::new("creative")?;
    let nether = WorldId::new("the_nether")?;
    let custom = WorldUuid::new(0x1111_2222_3333_4444);
    let creative_uuid = WorldUuid::new(0x5555_6666_7777_8888);

    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;

    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(&root);
    host.server_mut()
        .add_world(MockWorld::new(overworld.clone()).with_uuid(custom));
    manager.enable_all(&mut host)?;

    assert_eq!(service.world_uuid("overworld"), Some(custom));
    assert_eq!(service.tracked_world_uuids().len(), 1);

    host.server_mut()
        .add_world(MockWorld::new(creative.clone()).with_uuid(creative_uuid));
    host.server_mut().add_world(MockWorld::new(nether.clone()));
    service.refresh(&mut host, 0);

    assert_eq!(service.world_uuid("creative"), Some(creative_uuid));
    assert_eq!(
        service.world_uuid("the_nether"),
        Some(WorldUuid::for_world_id(&nether))
    );
    assert_eq!(service.tracked_world_uuids().len(), 3);

    manager.disable_all(&mut host)?;
    assert!(service.tracked_world_uuids().is_empty());
    assert_eq!(service.world_uuid("overworld"), None);
    std::fs::remove_dir_all(&root).ok();
    Ok(())
}

#[test]
fn tab_service_public_api_remains_boxable_plugin_and_service() -> SdkResult<()> {
    let plugin = TabPlugin::new().map_err(plugin_error)?;
    let service: Arc<TabService> = plugin.service();
    let boxed: Box<dyn sunrise_plugin_sdk::manager::Plugin> = Box::new(plugin);
    assert_eq!(boxed.meta().name, TabPlugin::NAME);
    assert!(service.is_empty());
    Ok(())
}
