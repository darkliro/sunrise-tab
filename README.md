# sunrise-tab

A first-party, modular, clean-room [NEZNAMY/TAB](https://github.com/NEZNAMY/TAB)-compatible tablist engine for [Sunrise](https://github.com/sunrise-org/sunrise) servers.

`sunrise-tab` reimplements the TAB feature set without Bukkit or packets: header/footer, tablist name formatting, teams and nametags, playerlist and belowname objectives, sidebar scoreboards, bossbars, animations, layout and placeholder output. The engine is transport-agnostic — it produces `TabPacket` values that a platform adapter applies — so rendering logic, sorting and placeholder resolution are pure and testable.

## What it does

- **Header/footer and tablist** — per-viewer headers/footers, display names, latency and visibility.
- **Teams and nametags** — prefixes, suffixes, colours, collision rules, visibility modes and `show`/`hide`/`toggle` commands.
- **Scoreboards** — objectives, sidebar/playerlist/belowname display slots, scores, and `announce` countdowns.
- **Bossbars** — named bars with colour, style, progress, per-player toggles, `send` and `announce`.
- **Layout, sorting and animations** — configurable layout types, five sorting modes, group/user properties and animated text.
- **Placeholders** — universal placeholders plus an external resolver when another plugin registers one (see `soft_depends`).
- **Config model** — TAB-style keys with `header-footer`, `scoreboard-teams` and other dash aliases, so existing configurations translate directly.

## sunrise-plugin-sdk integration

Built against [`sunrise-plugin-sdk`](https://github.com/darkliro/sunrise-plugin-sdk) 8.1.2.

| Item | Value |
|---|---|
| `Plugin` struct | `TabPlugin` |
| Declared API version | `ApiVersion::new(8, 0)` |
| Registered service | `Arc<TabService>` (`ctx.register_service`) |
| `soft_depends` | `sunrise-papi` (optional placeholder provider) |
| Command | `/tab` |

`Cargo.toml` pins `sunrise-plugin-sdk` to git tag `v8.1.2`; `Cargo.lock` pins the resolved SDK revision. The plugin advertises API 8.0.

The binding subscribes to `PlayerJoinEvent` and `PlayerQuitEvent`, starts one global fixed-rate refresh task, and implements `save_state`/`restore_state` so a plugin-manager dev reload keeps configuration and tracked players. Header/footer text is passed through an external `PlaceholderResolver` service when one is present.

Sidebars and teams are applied through the SDK `DisplayHost` capability when the host provides one, with the legacy `Scoreboard` fallback otherwise; owned display state is cleaned up on disable.

Worlds are tracked by `WorldUuid` via `ChunkWorldHost::world_uuid`, falling back to the deterministic `WorldUuid::for_world_id` when the host has no assigned UUID. Tracking runs on enable, join and refresh alongside the existing world-name config matching, and clears on disable.

## Commands

The plugin registers `/tab`. The engine's parser also accepts the `sb`/`scoreboard` and `bossbar` roots for hosts that register those commands or dispatch through `TabService::execute`.

| Command | Permission | Description |
|---|---|---|
| `/tab reload` | `tab.reload` | Re-reads `tab.toml` (or `config.toml`) and companion files |
| `/tab debug <player>` | `tab.debug` | Prints a player's identity, group and tab/tag properties |
| `/tab parse <player> <text>` | `tab.parse` | Renders placeholders in `<text>` for a player |
| `/tab group <group> <property> [value] [-w <world>]` | `tab.change.<property>` | Sets a group property; omitting the value removes it |
| `/tab player <player> <property> [value] [-w <world>]` | `tab.change.<property>` | Sets a player property; omitting the value removes it |
| `/tab nametag <show\|hide\|toggle> [player]` | `tab.nametag.visibility` | Changes nametag visibility |
| `/tab setcollision <player> <true\|false>` | `tab.setcollision` | Changes a player's collision rule |
| `/sb on\|off\|toggle [player]` | `tab.scoreboard.toggle` | Enables, disables or toggles a player's scoreboard |
| `/sb show <scoreboard> [player]` | `tab.scoreboard.show` | Shows a scoreboard |
| `/sb announce <scoreboard> <seconds>` | `tab.announce.scoreboard` | Announces a scoreboard for a duration |
| `/bossbar on\|off\|toggle [player]` | `tab.bossbar.toggle` | Enables, disables or toggles bossbars |
| `/bossbar send <bar> <player>` | `tab.send.bar` | Sends a bar to one player |
| `/bossbar announce <bar> <seconds>` | `tab.announce.bar` | Announces a bar for a duration |

`tab.admin` grants every command permission to a player. Console is always allowed.

## Persistence

Configuration lives in `<data_dir>`:

| File | Purpose |
|---|---|
| `tab.toml` (or `config.toml`) | Main configuration: header/footer, teams, objectives, bossbars, layout, sorting, placeholders |
| `groups.toml` | Group properties and sorting |
| `users.toml` | Per-player properties |
| `animations.toml` | Animated text definitions |

The files are loaded on enable and re-read by `tab reload`. Missing files fall back to defaults. A malformed file is logged on enable and keeps the current configuration; `tab reload` surfaces it as a command error instead of applying a partial config.

Runtime `/tab group` and `/tab player` edits are persisted to `groups.toml` and `users.toml` under `<data_dir>` on each mutation and flushed again on disable, so tab formatting edits survive restarts and reloads. `save_state`/`restore_state` serialize the active configuration plus tracked players for plugin-manager dev reloads.

## Folia

The plugin schedules one regionless global task with `global_scheduler_mut().run_at_fixed_rate(owner, 1, 20, ..)` — first run after one tick, then once per second. Each run refreshes online player snapshots and pushes the resulting packets. Join/quit events update state immediately, and the task is cancelled on disable.

## Usage

```rust
use sunrise_tab::TabPlugin;

// Default configuration; call with_bundle to supply parsed TOML sections.
let mut plugin = TabPlugin::new()?;
let service = plugin.service();

// Execute a command through the engine and apply the packets it produced.
let result = service.execute(&sender, "/tab reload", now_ms)?;
service.apply_result(server, result);
```

## Building

Requires Rust 1.95 and edition 2024. The `sunrise-plugin-sdk` dependency is fetched from its pinned git tag `v8.1.2`; no sibling checkout is required.

## Testing

```sh
cargo test --locked --all-targets
```

## Clean-room provenance

Clean-room implementation: zero upstream Java code is copied, translated, linked, or vendored. It is written from the public TAB documentation and aims to be compatible with NEZNAMY/TAB behaviour. The tracked compatibility ledger is a compatibility checklist, not derived source.

## License


PolyForm Shield License 1.0.0, as declared in `Cargo.toml` and reproduced in [LICENSE](LICENSE). This is a source-available license, not an OSI open-source license.
