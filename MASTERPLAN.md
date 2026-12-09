# `sunrise-tab` Master Plan

Execution plan for achieving NEZNAMY/TAB parity in pure, transport-agnostic Rust (`sunrise-tab`).
Every wave is partitioned into **strictly disjoint file-ownership slices** so parallel Flash workers can land implementations and unit tests simultaneously without merge conflicts.

## Shared Seam (Wave 0 — Landed)

Owned by the lead and already compiled in `src/lib.rs`:
- `Cargo.toml`
- `src/lib.rs` — module declarations and shared core types (`PlayerId`, `PlayerSnapshot`, `ServerSnapshot`, `TabPacket`, `TeamAction`, `ScoreboardAction`, `BossBarAction`, `BossBarColor`, `BossBarStyle`, `CollisionRule`, `NameTagVisibility`, `RenderType`, `TabError`).

Workers in Waves 1–4 MUST NOT edit `src/lib.rs` (all module exports are already wired) or files owned by sibling slices.

---

## Wave 1 — Core Foundations (5 Parallel Disjoint Slices)

| Slice | Ledger IDs | Owned Files | Dependencies |
| --- | --- | --- | --- |
| **W1-A: Config & Property Resolution** | `config.schema_load`, `config.property_precedence`, `config.runtime_mutation` | `src/config.rs` | `src/lib.rs` |
| **W1-B: Color, Hex, Gradient & MiniMessage Formatter** | `format.legacy_and_hex`, `format.gradients`, `format.minimessage_subset` | `src/format.rs` | `src/lib.rs` |
| **W1-C: Placeholder Engine, Refresh & Conditions** | `placeholder.registry`, `placeholder.builtin_universal`, `placeholder.refresh_scheduler`, `placeholder.output_replacements`, `placeholder.conditions` | `src/placeholder.rs` | `src/lib.rs` |
| **W1-D: Animation Engine** | `animation.engine` | `src/animation.rs` | `src/lib.rs` |
| **W1-E: Vault / Permission Group Bridge** | `vault.group_prefix_bridge` | `src/vault_bridge.rs` | `src/lib.rs` |

### Wave 1 Verification
`CARGO_TARGET_DIR=/srv/build/t3-target/tab cargo test` — each slice includes thorough unit tests covering edge cases (6-tier property precedence, gradient interpolation, nested placeholder cycles, refresh-interval change detection, condition AND/OR precedence, animation frame wrap-around, permission-list group fallback).

---

## Wave 2 — Tablist, Sorting & Nametags (4 Parallel Disjoint Slices)

Depends on Wave 1 (`config`, `format`, `placeholder`, `animation`, `vault_bridge`).

| Slice | Ledger IDs | Owned Files |
| --- | --- | --- |
| **W2-A: Sorting Engine & Team Name Encoder** | `sorting.groups_and_permissions`, `sorting.placeholder_types`, `sorting.team_name_encoder` | `src/sorting.rs` |
| **W2-B: Header & Footer Manager** | `header_footer.designs`, `header_footer.animated_diff` | `src/header_footer.rs` |
| **W2-C: Playerlist Formatting, Per-World Visibility & Ping Spoof** | `playerlist.name_formatting`, `playerlist.per_world_visibility`, `playerlist.ping_spoof` | `src/playerlist.rs` |
| **W2-D: Nametag Team Manager** | `nametag.team_lifecycle`, `nametag.collision_and_visibility` | `src/nametag.rs` |

---

## Wave 3 — Scoreboards, BossBars, Objectives & Layout (4 Parallel Disjoint Slices)

Depends on Wave 1 (`config`, `format`, `placeholder`, `animation`).

| Slice | Ledger IDs | Owned Files |
| --- | --- | --- |
| **W3-A: Flicker-Free Sidebar Scoreboard** | `scoreboard.selection_and_lifecycle`, `scoreboard.flicker_free_lines` | `src/scoreboard.rs` |
| **W3-B: Dynamic BossBar Manager** | `bossbar.dynamic_rendering`, `bossbar.toggle_and_announce` | `src/bossbar.rs` |
| **W3-C: Playerlist & Belowname Objectives** | `objectives.playerlist_and_belowname` | `src/objectives.rs` |
| **W3-D: Custom 80-Slot Layout** | `layout.custom_slots` | `src/layout.rs` |

---

## Wave 4 — Commands & Top-Level Engine Integration (2 Parallel Disjoint Slices)

Depends on Waves 2 & 3.

| Slice | Ledger IDs | Owned Files |
| --- | --- | --- |
| **W4-A: Command Dispatcher (`/tab`, `/sb`, `/bossbar`)** | `commands.tab_sb_bossbar` | `src/commands.rs` |
| **W4-B: Top-Level `TabEngine` & End-to-End Integration Tests** | `engine.orchestrator` | `src/engine.rs`, `tests/integration.rs` |

---

## Build & Check Convention

Always run Cargo with the shared target directory on `pc-fixe`:
```bash
export PATH="$HOME/.cargo/bin:$PATH"
CARGO_TARGET_DIR=/srv/build/t3-target/tab cargo check
CARGO_TARGET_DIR=/srv/build/t3-target/tab cargo test
```
