//! Parser and permission gate for `/tab`, `/sb`, and `/bossbar` administrator commands.

use crate::{PlayerSnapshot, TabError};

pub const PERMISSION_ADMIN: &str = "tab.admin";
pub const PERMISSION_RELOAD: &str = "tab.reload";
pub const RELOAD_MESSAGE: &str = "Reloaded sunrise-tab configuration";
pub const PERMISSION_DEBUG: &str = "tab.debug";
pub const PERMISSION_PARSE: &str = "tab.parse";
pub const PERMISSION_SETCOLLISION: &str = "tab.setcollision";
pub const PERMISSION_NAMETAG_VISIBILITY: &str = "tab.nametag.visibility";
pub const PERMISSION_SCOREBOARD_TOGGLE: &str = "tab.scoreboard.toggle";
pub const PERMISSION_SCOREBOARD_SHOW: &str = "tab.scoreboard.show";
pub const PERMISSION_SCOREBOARD_ANNOUNCE: &str = "tab.announce.scoreboard";
pub const PERMISSION_BOSSBAR_TOGGLE: &str = "tab.bossbar.toggle";
pub const PERMISSION_BOSSBAR_SEND: &str = "tab.send.bar";
pub const PERMISSION_BOSSBAR_ANNOUNCE: &str = "tab.announce.bar";
pub const PROPERTY_CHANGE_PERMISSION_PREFIX: &str = "tab.change.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandSender {
    Console,
    Player(PlayerSnapshot),
}

impl CommandSender {
    pub fn has_permission(&self, permission: &str) -> bool {
        match self {
            Self::Console => true,
            Self::Player(player) => {
                player.permissions.contains(PERMISSION_ADMIN)
                    || player.permissions.contains(permission)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameTagMode {
    Show,
    Hide,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScoreboardSubcommand {
    On {
        player: Option<String>,
    },
    Off {
        player: Option<String>,
    },
    Toggle {
        player: Option<String>,
    },
    Show {
        scoreboard: String,
        player: Option<String>,
    },
    Announce {
        scoreboard: String,
        seconds: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BossBarSubcommand {
    On { player: Option<String> },
    Off { player: Option<String> },
    Toggle { player: Option<String> },
    Send { bar: String, player: String },
    Announce { bar: String, seconds: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedCommand {
    Reload,
    Debug {
        player: String,
    },
    Parse {
        player: String,
        text: String,
    },
    GroupProperty {
        group: String,
        property: String,
        value: Option<String>,
        world: Option<String>,
    },
    PlayerProperty {
        player: String,
        property: String,
        value: Option<String>,
        world: Option<String>,
    },
    NameTag {
        mode: NameTagMode,
        player: Option<String>,
    },
    SetCollision {
        player: String,
        collide: bool,
    },
    Scoreboard(ScoreboardSubcommand),
    BossBar(BossBarSubcommand),
}

impl ParsedCommand {
    pub fn required_permission(&self) -> String {
        match self {
            Self::Reload => PERMISSION_RELOAD.to_string(),
            Self::Debug { .. } => PERMISSION_DEBUG.to_string(),
            Self::Parse { .. } => PERMISSION_PARSE.to_string(),
            Self::GroupProperty { property, .. } | Self::PlayerProperty { property, .. } => {
                format!("{PROPERTY_CHANGE_PERMISSION_PREFIX}{property}")
            }
            Self::NameTag { .. } => PERMISSION_NAMETAG_VISIBILITY.to_string(),
            Self::SetCollision { .. } => PERMISSION_SETCOLLISION.to_string(),
            Self::Scoreboard(sub) => match sub {
                ScoreboardSubcommand::On { .. }
                | ScoreboardSubcommand::Off { .. }
                | ScoreboardSubcommand::Toggle { .. } => PERMISSION_SCOREBOARD_TOGGLE.to_string(),
                ScoreboardSubcommand::Show { .. } => PERMISSION_SCOREBOARD_SHOW.to_string(),
                ScoreboardSubcommand::Announce { .. } => PERMISSION_SCOREBOARD_ANNOUNCE.to_string(),
            },
            Self::BossBar(sub) => match sub {
                BossBarSubcommand::On { .. }
                | BossBarSubcommand::Off { .. }
                | BossBarSubcommand::Toggle { .. } => PERMISSION_BOSSBAR_TOGGLE.to_string(),
                BossBarSubcommand::Send { .. } => PERMISSION_BOSSBAR_SEND.to_string(),
                BossBarSubcommand::Announce { .. } => PERMISSION_BOSSBAR_ANNOUNCE.to_string(),
            },
        }
    }
}

pub fn check_permission(sender: &CommandSender, command: &ParsedCommand) -> Result<(), TabError> {
    let permission = command.required_permission();
    if sender.has_permission(&permission) {
        Ok(())
    } else {
        Err(TabError::PermissionDenied(permission))
    }
}

pub fn parse(input: &str) -> Result<ParsedCommand, TabError> {
    let body = input.trim().trim_start_matches('/');
    let tokens = tokenize(body);
    let Some((root, rest)) = tokens.split_first() else {
        return Err(invalid("empty command"));
    };
    match root.to_ascii_lowercase().as_str() {
        "tab" => parse_tab(rest),
        "sb" | "scoreboard" => Ok(ParsedCommand::Scoreboard(parse_scoreboard(rest)?)),
        "bossbar" => Ok(ParsedCommand::BossBar(parse_bossbar(rest)?)),
        other => Err(invalid(format!("unknown command: {other}"))),
    }
}

fn parse_tab(args: &[String]) -> Result<ParsedCommand, TabError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(invalid("missing subcommand"));
    };
    match sub.to_ascii_lowercase().as_str() {
        "reload" => {
            if rest.is_empty() {
                Ok(ParsedCommand::Reload)
            } else {
                Err(invalid("reload takes no arguments"))
            }
        }
        "debug" => Ok(ParsedCommand::Debug {
            player: required(rest, 0, "debug <player>")?,
        }),
        "parse" => {
            let player = required(rest, 0, "parse <player> <text>")?;
            let text = rest[1..].join(" ").trim().to_string();
            if text.is_empty() {
                return Err(invalid("parse <player> <text>"));
            }
            Ok(ParsedCommand::Parse { player, text })
        }
        "group" => parse_property(rest, true),
        "player" => parse_property(rest, false),
        "nametag" => {
            let mode = match required(rest, 0, "nametag <show|hide|toggle> [player]")?
                .to_ascii_lowercase()
                .as_str()
            {
                "show" => NameTagMode::Show,
                "hide" => NameTagMode::Hide,
                "toggle" => NameTagMode::Toggle,
                other => return Err(invalid(format!("unknown nametag mode: {other}"))),
            };
            Ok(ParsedCommand::NameTag {
                mode,
                player: rest.get(1).cloned(),
            })
        }
        "setcollision" => {
            let player = required(rest, 0, "setcollision <player> <true|false>")?;
            let collide = match required(rest, 1, "setcollision <player> <true|false>")?
                .to_ascii_lowercase()
                .as_str()
            {
                "true" => true,
                "false" => false,
                other => return Err(invalid(format!("expected true or false, got {other}"))),
            };
            Ok(ParsedCommand::SetCollision { player, collide })
        }
        other => Err(invalid(format!("unknown tab subcommand: {other}"))),
    }
}

fn parse_property(args: &[String], group: bool) -> Result<ParsedCommand, TabError> {
    if args.len() < 2 {
        return Err(invalid(if group {
            "group <group> <property> [value] [-w world]"
        } else {
            "player <player> <property> [value] [-w world]"
        }));
    }
    let entity = args[0].clone();
    let property = args[1].to_ascii_lowercase();
    let mut remaining = args[2..].to_vec();
    let mut world = None;
    if remaining.len() >= 2 && remaining[remaining.len() - 2] == "-w" {
        world = remaining.pop();
        remaining.pop();
    }
    let value = {
        let joined = remaining.join(" ").trim().to_string();
        (!joined.is_empty()).then_some(joined)
    };
    Ok(if group {
        ParsedCommand::GroupProperty {
            group: entity,
            property,
            value,
            world,
        }
    } else {
        ParsedCommand::PlayerProperty {
            player: entity,
            property,
            value,
            world,
        }
    })
}

fn parse_scoreboard(args: &[String]) -> Result<ScoreboardSubcommand, TabError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(invalid("missing scoreboard subcommand"));
    };
    match sub.to_ascii_lowercase().as_str() {
        "on" => Ok(ScoreboardSubcommand::On {
            player: rest.first().cloned(),
        }),
        "off" => Ok(ScoreboardSubcommand::Off {
            player: rest.first().cloned(),
        }),
        "toggle" => Ok(ScoreboardSubcommand::Toggle {
            player: rest.first().cloned(),
        }),
        "show" => Ok(ScoreboardSubcommand::Show {
            scoreboard: required(rest, 0, "show <scoreboard> [player]")?,
            player: rest.get(1).cloned(),
        }),
        "announce" => Ok(ScoreboardSubcommand::Announce {
            scoreboard: required(rest, 0, "announce <scoreboard> <seconds>")?,
            seconds: parse_seconds(rest, 1, "announce <scoreboard> <seconds>")?,
        }),
        other => Err(invalid(format!("unknown scoreboard subcommand: {other}"))),
    }
}

fn parse_bossbar(args: &[String]) -> Result<BossBarSubcommand, TabError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(invalid("missing bossbar subcommand"));
    };
    match sub.to_ascii_lowercase().as_str() {
        "on" => Ok(BossBarSubcommand::On {
            player: rest.first().cloned(),
        }),
        "off" => Ok(BossBarSubcommand::Off {
            player: rest.first().cloned(),
        }),
        "toggle" => Ok(BossBarSubcommand::Toggle {
            player: rest.first().cloned(),
        }),
        "send" => Ok(BossBarSubcommand::Send {
            bar: required(rest, 0, "send <bar> <player>")?,
            player: required(rest, 1, "send <bar> <player>")?,
        }),
        "announce" => Ok(BossBarSubcommand::Announce {
            bar: required(rest, 0, "announce <bar> <seconds>")?,
            seconds: parse_seconds(rest, 1, "announce <bar> <seconds>")?,
        }),
        other => Err(invalid(format!("unknown bossbar subcommand: {other}"))),
    }
}

fn required(args: &[String], index: usize, usage: &str) -> Result<String, TabError> {
    args.get(index)
        .cloned()
        .ok_or_else(|| invalid(format!("usage: {usage}")))
}

fn parse_seconds(args: &[String], index: usize, usage: &str) -> Result<u64, TabError> {
    let raw = required(args, index, usage)?;
    match raw.parse::<u64>() {
        Ok(seconds) if seconds > 0 => Ok(seconds),
        _ => Err(invalid(format!("expected positive seconds, got {raw}"))),
    }
}

fn invalid(message: impl Into<String>) -> TabError {
    TabError::InvalidCommand(message.into())
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(delimiter) => {
                if ch == delimiter {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                } else if ch.is_whitespace() {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                } else {
                    current.push(ch);
                }
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlayerId;
    use std::collections::BTreeSet;

    fn sender_with(permissions: &[&str]) -> CommandSender {
        CommandSender::Player(PlayerSnapshot {
            id: PlayerId(1),
            name: "Admin".to_string(),
            world: "world".to_string(),
            server: "lobby".to_string(),
            primary_group: "admin".to_string(),
            permissions: permissions
                .iter()
                .map(|p| p.to_string())
                .collect::<BTreeSet<_>>(),
            ping_ms: 10,
            gamemode: 0,
            health: 20,
            vanished: false,
            bedrock: false,
            protocol_version: 767,
            version_name: "1.21".to_string(),
        })
    }

    #[test]
    fn parses_reload_debug_and_parse() {
        assert_eq!(parse("/tab reload").unwrap(), ParsedCommand::Reload);
        assert_eq!(
            parse("tab debug Alice").unwrap(),
            ParsedCommand::Debug {
                player: "Alice".to_string()
            }
        );
        assert_eq!(
            parse("/tab parse Alice hello %player%").unwrap(),
            ParsedCommand::Parse {
                player: "Alice".to_string(),
                text: "hello %player%".to_string()
            }
        );
        assert!(parse("/tab debug").is_err());
        assert!(parse("/tab parse Alice").is_err());
        assert!(parse("/tab reload now").is_err());
    }

    #[test]
    fn parses_group_and_player_property_commands_with_world_scope() {
        assert_eq!(
            parse("/tab group admin tabprefix &c[ADMIN]").unwrap(),
            ParsedCommand::GroupProperty {
                group: "admin".to_string(),
                property: "tabprefix".to_string(),
                value: Some("&c[ADMIN]".to_string()),
                world: None,
            }
        );
        assert_eq!(
            parse("/tab player Alice tagprefix \"&aHi\" -w world_nether").unwrap(),
            ParsedCommand::PlayerProperty {
                player: "Alice".to_string(),
                property: "tagprefix".to_string(),
                value: Some("&aHi".to_string()),
                world: Some("world_nether".to_string()),
            }
        );
        assert_eq!(
            parse("/tab group vip tabprefix").unwrap(),
            ParsedCommand::GroupProperty {
                group: "vip".to_string(),
                property: "tabprefix".to_string(),
                value: None,
                world: None,
            }
        );
        assert!(parse("/tab group admin").is_err());
    }

    #[test]
    fn parses_nametag_and_collision() {
        assert_eq!(
            parse("/tab nametag toggle").unwrap(),
            ParsedCommand::NameTag {
                mode: NameTagMode::Toggle,
                player: None
            }
        );
        assert_eq!(
            parse("/tab nametag hide Alice").unwrap(),
            ParsedCommand::NameTag {
                mode: NameTagMode::Hide,
                player: Some("Alice".to_string())
            }
        );
        assert_eq!(
            parse("/tab setcollision Alice false").unwrap(),
            ParsedCommand::SetCollision {
                player: "Alice".to_string(),
                collide: false
            }
        );
        assert!(parse("/tab setcollision Alice maybe").is_err());
    }

    #[test]
    fn parses_scoreboard_and_bossbar_subcommands() {
        assert_eq!(
            parse("/sb toggle").unwrap(),
            ParsedCommand::Scoreboard(ScoreboardSubcommand::Toggle { player: None })
        );
        assert_eq!(
            parse("/sb show admin_board Alice").unwrap(),
            ParsedCommand::Scoreboard(ScoreboardSubcommand::Show {
                scoreboard: "admin_board".to_string(),
                player: Some("Alice".to_string())
            })
        );
        assert_eq!(
            parse("/sb announce admin_board 30").unwrap(),
            ParsedCommand::Scoreboard(ScoreboardSubcommand::Announce {
                scoreboard: "admin_board".to_string(),
                seconds: 30
            })
        );
        assert_eq!(
            parse("/bossbar send event Alice").unwrap(),
            ParsedCommand::BossBar(BossBarSubcommand::Send {
                bar: "event".to_string(),
                player: "Alice".to_string()
            })
        );
        assert_eq!(
            parse("/bossbar announce event 5").unwrap(),
            ParsedCommand::BossBar(BossBarSubcommand::Announce {
                bar: "event".to_string(),
                seconds: 5
            })
        );
        assert!(parse("/sb announce admin_board zero").is_err());
        assert!(parse("/bossbar send event").is_err());
    }

    #[test]
    fn permission_gate_requires_subcommand_permission_or_admin() {
        let reload = parse("/tab reload").unwrap();
        assert!(check_permission(&CommandSender::Console, &reload).is_ok());
        assert!(check_permission(&sender_with(&[]), &reload).is_err());
        assert_eq!(
            check_permission(&sender_with(&[]), &reload).unwrap_err(),
            TabError::PermissionDenied(PERMISSION_RELOAD.to_string())
        );
        assert!(check_permission(&sender_with(&["tab.reload"]), &reload).is_ok());
        assert!(check_permission(&sender_with(&["tab.admin"]), &reload).is_ok());

        let property = parse("/tab group admin tabprefix &cX").unwrap();
        assert_eq!(
            property.required_permission(),
            "tab.change.tabprefix".to_string()
        );
        assert!(check_permission(&sender_with(&["tab.change.tabprefix"]), &property).is_ok());
        assert!(check_permission(&sender_with(&["tab.groupinfo"]), &property).is_err());
    }

    #[test]
    fn rejects_unknown_and_malformed_commands() {
        assert!(matches!(parse(""), Err(TabError::InvalidCommand(_))));
        assert!(matches!(parse("/"), Err(TabError::InvalidCommand(_))));
        assert!(matches!(parse("/nope"), Err(TabError::InvalidCommand(_))));
        assert!(matches!(parse("/tab"), Err(TabError::InvalidCommand(_))));
        assert!(matches!(parse("/sb"), Err(TabError::InvalidCommand(_))));
        assert!(matches!(
            parse("/bossbar"),
            Err(TabError::InvalidCommand(_))
        ));
        assert!(matches!(
            parse("/tab nametag sideways"),
            Err(TabError::InvalidCommand(_))
        ));
    }
}
