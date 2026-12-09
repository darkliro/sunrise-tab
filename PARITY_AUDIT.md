# NEZNAMY/TAB Parity Audit for `sunrise-tab`

Upstream oracle: `/tmp/upstream-tab` (`https://github.com/NEZNAMY/TAB`, shallow clone of `master`, `config-version: 8`).

## 1. Architecture Overview

NEZNAMY/TAB is structured around a platform-agnostic `shared` engine (`me.neznamy.tab.shared`) with thin platform adapters (`bukkit`, `fabric`, `neoforge`, `velocity`, `bungeecord`) and a public `api` module. Its core runtime model is:

1. **Configuration & Property Resolution**: `config.yml`, `groups.yml`, `users.yml`, `animations.yml`, and `messages.yml`. Player properties (`tabprefix`, `tabsuffix`, `customtabname`, `tagprefix`, `tagsuffix`, `abovename`, `belowname`) resolve through a strict precedence chain with per-world overrides.
2. **Placeholder & Condition Engine**: Pull-based cached placeholders (`Server`, `Player`, `Relational`) with per-placeholder refresh intervals (`placeholder-refresh-intervals`), output replacement maps (`placeholder-output-replacements`), boolean/comparison `conditions` (`%condition:<name>%`), and frame-based `animations` (`%animation:<name>%`).
3. **Packet/Protocol Feature Managers**: Independent features subscribed to player lifecycle (`join`, `quit`, `world_change`, `group_change`) and placeholder refresh ticks:
   - Header & Footer (`features/header`)
   - Tablist Name Formatting (`features/playerlist`)
   - Sorting & Nametag Scoreboard Teams (`features/sorting`, `features/nametags`)
   - Flicker-Free Sidebar Scoreboard (`features/scoreboard`)
   - Dynamic BossBars (`features/bossbar`)
   - Playerlist & Belowname Objectives (`features/playerlistobjective`, `features/belowname`)
   - Custom Tablist Layout (`features/layout`)
   - Per-world Playerlist & Ping Spoof (`features/pingspoof`, `per-world-playerlist`)
4. **Commands & Admin Surface**: `/tab` subcommands (`reload`, `debug`, `parse`, `group`, `player`, `playeruuid`, `nametag`, `setcollision`, `cpu`, `dump`) plus `/sb` and `/bossbar` toggles/announcements.

In `sunrise-tab`, we mirror this clean separation: pure Rust domain logic, deterministic state diffing, and transport-agnostic packet/protocol event outputs (`TabPacket` / `TabAction` enums) so Sunrise server integration stays thin and every feature is 100% unit-testable without a live Minecraft server.

---

## 2. Feature-by-Feature Audit

### 2.1 Tablist Header & Footer + Animations
- **Upstream**: `features/header/HeaderFooter.java`, `placeholders/animation/Animation.java`, `config/animations.yml`.
- **Designs & Conditions**: `header-footer.designs` defines ordered named designs; each may specify `display-condition` (e.g. `%world%=test`) and `header`/`footer` line lists. First matching design wins; `default` acts as fallback.
- **Animations**: `animations.yml` defines named animations with `change-interval` (milliseconds, quantized to tick/refresh granularity) and `texts: [...]`. Referenced anywhere via `%animation:<name>%`. Nested placeholders inside animation frames (e.g. `%time%`, `%date%`) are resolved per-viewer.
- **Text Formatting**: Legacy `&` color/format codes, hex gradients (`<#FFFFFF>...text...</#FFFF00>`), `#RRGGBB` / `&#RRGGBB`, and MiniMessage subset support.

### 2.2 Playerlist Name Formatting & Sorting
- **Upstream**: `features/playerlist/TabListFormat.java`, `features/sorting/Sorting.java`, `features/sorting/types/*`.
- **Formatting**: Combines `tabprefix` + `customtabname` (default `%player%`) + `tabsuffix`. Respects `disable-condition` (e.g. `%world%=disabledworld`).
- **Sorting Types** (chained in order to build a deterministic lexicographical team sort key):
  1. `GROUPS:owner,admin,mod,...` — index in configured group priority list
  2. `PERMISSIONS:node1,node2,...` — first matching permission node
  3. `PLACEHOLDER:%ph%:val1,val2,...` — index in explicit value list
  4. `PLACEHOLDER_A_TO_Z:%ph%` — lexicographical ascending
  5. `PLACEHOLDER_Z_TO_A:%ph%` — lexicographical descending
  6. `PLACEHOLDER_HIGH_TO_LOW:%ph%` — numeric descending (fixed-width inverted encoding)
  7. `PLACEHOLDER_LOW_TO_HIGH:%ph%` — numeric ascending (fixed-width encoding)
- **Case sensitivity**: `case-sensitive-sorting` flag (default `true`).
- **Team Name Encoding**: Minecraft sorts tablist entries by scoreboard team name alphabetically. TAB encodes the composite sort key into a unique, collision-free team name (historically <= 16 chars for legacy, unbounded for 1.18+, with anti-collision suffix).

### 2.3 Nametag Teams
- **Upstream**: `features/nametags/NameTag.java`, `features/nametags/CollisionManager.java`, `features/nametags/VisibilityRefresher.java`.
- **Team Properties**: `tagprefix`, `tagsuffix`, team color (derived from last color code of `tagprefix`), `enable-collision` (plus per-player `/tab setcollision` override), `invisible-nametags` (NameTagVisibility `never` vs `always`), `can-see-friendly-invisibles`.
- **Lifecycle**: Emits `CreateTeam`, `UpdateTeam`, `RemoveTeam`, `AddEntities`, `RemoveEntities` diffs only when team name, prefix, suffix, collision, or visibility actually changes.
- **Disable Condition**: `scoreboard-teams.disable-condition` removes players from managed teams in disabled worlds.

### 2.4 Flicker-Free Sidebar Scoreboards
- **Upstream**: `features/scoreboard/ScoreboardManagerImpl.java`, `features/scoreboard/ScoreboardImpl.java`, `features/scoreboard/lines/{NoFlickerLine,LongLine,EmptyLine}.java`.
- **Flicker-Free Mechanism**:
  - Uses stable fake player entries (unique invisible color-code identifiers like `§0§r`, `§1§r`, ...) bound to dedicated scoreboard teams (or 1.20.3+ `NumberFormat` / `DisplayName` score entries).
  - Updating a line modifies the team prefix/suffix (or score display name) in-place instead of removing/re-adding the score entry — zero client flicker.
  - Supports `||` separator on 1.20.3+ clients to split left text and right-aligned fixed `NumberFormat` value (e.g. `* &eOnline&7:||%online%`).
- **Multi-Scoreboard Selection**: Ordered `scoreboards` map with `display-condition` (e.g. `%player-version-id%>=765;%bedrock%=false`).
- **Toggle & UX**: `/sb` (`on`, `off`, `toggle`, `show <board>`, `announce <board> <seconds>`), `hidden-by-default`, `remember-toggle-choice`, `delay-on-join-milliseconds`.

### 2.5 Dynamic BossBars
- **Upstream**: `features/bossbar/BossBarManagerImpl.java`, `features/bossbar/BossBarLine.java`.
- **Dynamic Properties**: Each bar has `text`, `progress` (0–100%, parsed dynamically from placeholders), `color` (`BLUE`, `GREEN`, `PINK`, `PURPLE`, `RED`, `WHITE`, `YELLOW` — supports animations like `%animation:barcolors%`), `style` (`PROGRESS`, `NOTCHED_6`, `NOTCHED_10`, `NOTCHED_12`, `NOTCHED_20`), and optional `display-condition`.
- **Diffing**: Only emits `Add`, `Remove`, `UpdateTitle`, `UpdateProgress`, `UpdateStyle` when the resolved value changes.
- **Commands**: `/bossbar` (`on`, `off`, `toggle`, `send <bar> <player>`, `announce <bar> <seconds>`), `hidden-by-default`, `remember-toggle-choice`.

### 2.6 Placeholder Engine, Refresh Intervals & Vault/Group Bridge
- **Upstream**: `placeholders/UniversalPlaceholderRegistry.java`, `placeholders/PlaceholderRefreshTask.java`, `placeholders/PlaceholderReplacementPattern.java`, `placeholders/conditions/*`, `hook/LuckPermsHook.java`.
- **Placeholder Types**:
  - `ServerPlaceholder` (global value, refreshed once per interval)
  - `PlayerPlaceholder` (per-player value, refreshed per player per interval)
  - `RelationalPlaceholder` (`%rel_...%`, per `(viewer, target)` pair)
- **Built-in Placeholders**: `%player%`, `%uuid%`, `%world%`, `%server%`, `%group%`, `%ping%`, `%gamemode%`, `%vanished%`, `%bedrock%`, `%player-version%`, `%player-version-id%`, `%online%`, `%worldonline%`, `%serveronline%`, `%staffonline%`, `%nonstaffonline%`, `%online_<world/server>%`, `%time%`, `%date%`, `%memory-used%`, `%memory-used-gb%`, `%memory-max%`, `%memory-max-gb%`, `%luckperms-prefix%`, `%luckperms-suffix%`, `%vault_prefix%`, `%vault_suffix%`, `%vault_group%`, `%%`.
- **Refresh Intervals**: `placeholder-refresh-intervals` with `default-refresh-interval: 500` ms and per-placeholder overrides; `-1` disables periodic polling (event-driven only).
- **Output Replacements**: `placeholder-output-replacements` maps exact values, numeric ranges (`0~10`), or `else` fallback to replacement strings.
- **Conditions**: `conditions` section supporting `;` (AND) and `|` (OR) combinators, operators `=`, `!=`, `<`, `<=`, `>`, `>=`, `|-` (startsWith), `-|` (endsWith), `<-` (contains), `permission:<node>`, `!permission:<node>`.
- **Vault / Permission Group Bridge**:
  - Trait-based `PermissionGroupProvider` (`primary_group`, `has_permission`, `prefix`, `suffix`, `groups`) that bridges cleanly to `sunrise-vault` (or LuckPerms-style adapters).
  - Supports `assign-groups-by-permissions: true` using `primary-group-finding-list` when no group plugin is attached, refreshed on `permission-refresh-interval` (default `1000` ms).

### 2.7 Per-World / Per-Group / Per-User Config
- **Upstream**: `config/files/{Groups,Users}.java`, `Property.java`.
- **Precedence** (highest to lowest):
  1. `users.yml` -> `per-world.<world>.<uuid_or_name>.<prop>`
  2. `users.yml` -> `<uuid_or_name>.<prop>`
  3. `groups.yml` -> `per-world.<world>.<group>.<prop>`
  4. `groups.yml` -> `<group>.<prop>`
  5. `groups.yml` -> `per-world.<world>._DEFAULT_.<prop>`
  6. `groups.yml` -> `_DEFAULT_.<prop>`
- Supports both YAML (upstream compat) and TOML (Sunrise native) deserialization via `serde`.

### 2.8 Auxiliary Features & Commands
- **Playerlist Objective**: `playerlist-objective` (`value`, `fancy-value`, `render-type: INTEGER|HEARTS`, `disable-condition`).
- **Belowname Objective**: `belowname-objective` (`value`, `fancy-value`, `title`, `view-distance`, `disable-condition`).
- **Ping Spoof**: `ping-spoof` (`enabled`, `value`).
- **Per-World Playerlist**: `per-world-playerlist` (`shared-playerlist-world-groups`, `allow-bypass-permission`, `disable-condition`).
- **Custom Layout**: `layout` (`slot-count: 80`, `direction: COLUMNS|ROWS`, `fixed-slots`, `groups` with `display-condition` and slot ranges, `remaining-players-text`).
- **Commands**: `/tab reload`, `/tab debug <player>`, `/tab parse <player> <text>`, `/tab group <group> <prop> <val>`, `/tab player <player> <prop> <val>`, `/tab nametag <show|hide|toggle>`, `/tab setcollision <player> <true|false>`, `/sb ...`, `/bossbar ...`.
