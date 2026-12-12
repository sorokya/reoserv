use eolib::protocol::net::server::{TalkServerServerPacket, WarpEffect};
use eolib::protocol::net::{PacketAction, PacketFamily};
use eolib::protocol::r#pub::EifRecord;
use eolib::protocol::{Coords, Direction};

use crate::commands::{ArgType, Command};
use crate::{character::Character, player::PlayerHandle, world::WorldHandle};

use crate::{COMMANDS, ITEM_DB, NPC_DB, SETTINGS, map::registry};

async fn warp(args: &[String], character: &Character, _world: &WorldHandle) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => return,
    };

    let map_id = args[0].parse::<i32>().unwrap();

    if let Some(map) = registry::get_map(map_id) {
        let coords = if args.len() >= 3 {
            Coords {
                x: args[1].parse::<i32>().unwrap(),
                y: args[2].parse::<i32>().unwrap(),
            }
        } else {
            let map_size = match map.get_dimensions().await {
                Ok(map_size) => map_size,
                Err(e) => {
                    send_error_message(player, format!("Failed to get map dimensions: {}", e));
                    return;
                }
            };
            Coords {
                x: map_size.x / 2,
                y: map_size.y / 2,
            }
        };

        player.request_warp(map_id, coords, false, Some(WarpEffect::Admin))
    } else {
        send_error_message(player, format!("Map {} does not exist.", map_id));
    }
}

/// The original's quake runs from strength 1 to 7.
fn clamp_quake_strength(strength: i64) -> i32 {
    strength.clamp(1, 7) as i32
}

/// A strength typed after `$quake`: held to 1-7 by the original, or used as
/// typed by reoserv before.
fn quake_argument_strength(strength: i64, original: bool) -> i32 {
    if original {
        clamp_quake_strength(strength)
    } else {
        strength as i32
    }
}

/// The tile in front of a character, as the original's `$t` uses it.
fn facing_tile(coords: Coords, direction: Direction) -> Coords {
    match direction {
        Direction::Left => Coords {
            x: coords.x - 1,
            y: coords.y,
        },
        Direction::Up => Coords {
            x: coords.x,
            y: coords.y - 1,
        },
        Direction::Right => Coords {
            x: coords.x + 1,
            y: coords.y,
        },
        Direction::Down => Coords {
            x: coords.x,
            y: coords.y + 1,
        },
        Direction::Unrecognized(_) => coords,
    }
}

async fn warp_to_me(args: &[String], character: &Character, world: &WorldHandle) {
    let target_name = &args[0];

    let coords = if SETTINGS.load().admin.warp_to_me_facing_tile {
        let coords = facing_tile(character.coords, character.direction);
        // The original falls back to the admin's own tile when the facing tile
        // is not clear.
        match registry::get_map(character.map_id) {
            Some(map) => match map.is_tile_clear(coords).await {
                Ok(true) => coords,
                _ => character.coords,
            },
            None => character.coords,
        }
    } else {
        character.coords
    };

    if let Ok(target) = world.get_character_by_name(target_name).await {
        let target = match target.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        target.request_warp(character.map_id, coords, false, Some(WarpEffect::Admin));
    }
}

// TODO: Make light guide and guardian warp near player out of site with scroll warp
async fn warp_me_to(args: &[String], character: &Character, world: &WorldHandle) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => return,
    };

    let target_name = &args[0];

    if let Ok(target) = world.get_character_by_name(target_name).await {
        player.request_warp(target.map_id, target.coords, false, Some(WarpEffect::Admin));
    }
}

async fn evacuate(character: &Character, _world: &WorldHandle) {
    let map = match registry::get_map(character.map_id) {
        Some(map) => map,
        None => {
            tracing::error!("Failed to get map: Map not found: {}", character.map_id);
            return;
        }
    };

    map.start_evacuate();
}

async fn get_item_id_and_amount(player: &PlayerHandle, args: &[String]) -> Option<(i32, i32)> {
    let amount = if args.len() > 1 {
        args.last()
            .and_then(|s| s.parse::<i32>().ok().map(Some))
            .unwrap_or(None)
    } else {
        None
    };

    let identifier = if args.len() > 1 && amount.is_some() {
        args[..args.len() - 1].join(" ")
    } else {
        args.join(" ")
    };

    match identifier.parse::<u32>() {
        Ok(id) => Some((id as i32, amount.unwrap_or(1))),
        Err(_) => {
            // find matches from item db where name starts with identifier
            let item_db = ITEM_DB.load();
            let matches = item_db
                .items
                .iter()
                .filter(|item| item.name.to_lowercase() == identifier.to_lowercase())
                .collect::<Vec<&EifRecord>>();

            match matches.len() {
                0 => {
                    send_error_message(
                        player,
                        format!("No item found with name \"{}\".", identifier),
                    );
                    None
                }
                1 => ITEM_DB
                    .load()
                    .items
                    .iter()
                    .position(|item| item.name.to_lowercase() == identifier.to_lowercase())
                    .map(|index| index as i32 + 1)
                    .map(|id| (id, amount.unwrap_or(1))),
                _ => {
                    let mut item_ids: Vec<i32> = Vec::new();
                    for (index, item) in ITEM_DB.load().items.iter().enumerate() {
                        if item.name.to_lowercase() == identifier.to_lowercase() {
                            item_ids.push(index as i32 + 1);
                        }
                    }

                    send_error_message(
                        player,
                        format!(
                            "Multiple items found with name \"{}\": IDs {:?}.",
                            identifier, item_ids
                        ),
                    );
                    None
                }
            }
        }
    }
}

async fn spawn_item(args: &[String], character: &Character) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => return,
    };

    let (item_id, amount) = match get_item_id_and_amount(player, args).await {
        Some(data) => data,
        None => return,
    };

    if let Ok(map) = player.get_map().await {
        let player_id = match player.get_player_id().await {
            Ok(player_id) => player_id,
            Err(e) => {
                tracing::error!("Failed to get player id: {}", e);
                return;
            }
        };

        map.give_item(player_id, item_id, amount);
    }
}

async fn drop_item(args: &[String], character: &Character) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => return,
    };

    let (item_id, amount) = match get_item_id_and_amount(player, args).await {
        Some(data) => data,
        None => return,
    };

    if let Ok(map) = player.get_map().await {
        let player_id = match player.get_player_id().await {
            Ok(player_id) => player_id,
            Err(e) => {
                tracing::error!("Failed to get player id: {}", e);
                return;
            }
        };

        map.spawn_item_at_feet(player_id, item_id, amount);
    }
}

async fn spawn_npc(args: &[String], character: &Character) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => return,
    };

    let amount = args
        .last()
        .and_then(|s| s.parse::<i32>().ok().map(Some))
        .unwrap_or(None);

    let identifier = if args.len() > 1 && amount.is_some() {
        args[..args.len() - 1].join(" ")
    } else {
        args.join(" ")
    };

    let npc_id = match identifier.parse::<u32>() {
        Ok(id) => id as i32,
        Err(_) => {
            // find matches from item db where name starts with identifier
            match NPC_DB
                .load()
                .npcs
                .iter()
                .position(|npc| npc.name.to_lowercase() == identifier.to_lowercase())
            {
                Some(index) => index as i32 + 1,
                None => {
                    send_error_message(
                        player,
                        format!("No npc found with name \"{}\".", identifier),
                    );
                    return;
                }
            }
        }
    };

    if let Ok(map) = player.get_map().await {
        let player_id = match player.get_player_id().await {
            Ok(player_id) => player_id,
            Err(e) => {
                tracing::error!("Failed to get player id: {}", e);
                return;
            }
        };

        map.spawn_npc(player_id, npc_id, amount.unwrap_or(1), 3);
    }
}

async fn hide(character: &Character) {
    let player = match character.player.as_ref() {
        Some(player) => player,
        None => {
            return;
        }
    };

    let player_id = match player.get_player_id().await {
        Ok(player_id) => player_id,
        Err(e) => {
            tracing::error!("Failed to get player id: {}", e);
            return;
        }
    };

    if let Ok(map) = player.get_map().await {
        map.toggle_hidden(player_id);
    }
}

fn validate_args(args: &[String], command: &Command, player: &PlayerHandle) -> bool {
    let required_args_length = command.args.iter().filter(|arg| arg.required).count();
    if args.len() < required_args_length {
        send_error_message(
            player,
            format!(
                "Wrong number of args. Got {}, expected: {}. (usage: \"{}\")",
                args.len(),
                required_args_length,
                command.usage
            ),
        );
        return false;
    }

    if args.len() > command.args.len() {
        send_error_message(
            player,
            format!(
                "Too many args. Got {}, expected: {}. (usage: \"{}\")",
                args.len(),
                command.args.len(),
                command.usage
            ),
        );
        return false;
    }

    for (i, raw_arg) in args.iter().enumerate() {
        let arg = &command.args[i];
        let valid_type = match arg.r#type {
            ArgType::UInt => raw_arg.parse::<u32>().is_ok(),
            ArgType::String => true,
            ArgType::Bool => raw_arg.parse::<bool>().is_ok(),
        };
        if !valid_type {
            send_error_message(
                player,
                format!(
                    "Invalid arg type. Got {}, expected: {:?}. (usage: \"{}\")",
                    raw_arg, arg.r#type, command.usage
                ),
            );
            return false;
        }
    }
    true
}

fn send_error_message(player: &PlayerHandle, message: String) {
    player.send(
        PacketAction::Server,
        PacketFamily::Talk,
        &TalkServerServerPacket { message },
    );
}

pub async fn handle_command(
    args: &[&str],
    character: &Character,
    player: PlayerHandle,
    world: WorldHandle,
) {
    let command = (*args[0]).to_string();
    let mut args: Vec<String> = args[1..].iter().map(|s| s.to_string()).collect();

    match COMMANDS
        .load()
        .commands
        .iter()
        .find(|c| c.name == command || c.alias == command)
    {
        Some(command) => {
            if (command.name.as_str() == "spawnitem"
                || command.name.as_str() == "spawnnpc"
                || command.name.as_str() == "dropitem")
                && args.len() > 1
            {
                if let Ok(amount) = args.last().unwrap().parse::<u32>() {
                    // join all but the last arg into a single string
                    let item_name = args[..args.len() - 1].join(" ");
                    args = vec![item_name, amount.to_string()];
                } else {
                    let item_name = args[..args.len()].join(" ");
                    args = vec![item_name];
                }
            }

            if command.name.as_str() == "set" {
                if args.len() > 3 {
                    let value = args[2..].join(" ");
                    args = vec![args[0].clone(), args[1].clone(), value];
                } else if args.len() < 3 {
                    args.push("".to_string());
                }
            }

            if i32::from(character.admin_level) >= i32::from(command.admin_level)
                && validate_args(&args, command, &player)
            {
                match command.name.as_str() {
                    "hide" => hide(character).await,
                    "spawnitem" => spawn_item(&args, character).await,
                    "dropitem" => drop_item(&args, character).await,
                    "spawnnpc" => spawn_npc(&args, character).await,
                    "warp" => warp(&args, character, &world).await,
                    "warptome" => warp_to_me(&args, character, &world).await,
                    "warpmeto" => warp_me_to(&args, character, &world).await,
                    "evacuate" => evacuate(character, &world).await,
                    "jail" => world.jail_player(args[0].to_owned(), character.name.to_owned()),
                    "free" => world.free_player(args[0].to_owned()),
                    "kick" => {
                        world.kick_player(args[0].to_owned(), character.name.to_owned(), false)
                    }
                    "skick" => {
                        world.kick_player(args[0].to_owned(), character.name.to_owned(), true)
                    }
                    "ban" => world.ban_player(
                        args[0].to_owned(),
                        if args.len() > 1 {
                            args[1].to_owned()
                        } else {
                            "".to_string()
                        },
                        character.name.to_owned(),
                        false,
                    ),
                    "sban" => world.ban_player(
                        args[0].to_owned(),
                        if args.len() > 1 {
                            args[1].to_owned()
                        } else {
                            "".to_string()
                        },
                        character.name.to_owned(),
                        true,
                    ),
                    "quake" => {
                        let settings = SETTINGS.load();
                        let admin = &settings.admin;
                        let magnitude = match args.first() {
                            Some(raw) => quake_argument_strength(
                                raw.parse::<i64>().unwrap(),
                                admin.quake_random_strength,
                            ),
                            None if admin.quake_random_strength => {
                                let mut rng = crate::utils::new_seeded_rng();
                                rng.rand_range(1..8) as i32
                            }
                            None => 1,
                        };
                        if admin.quake_own_map_only {
                            world.quake(character.map_id, magnitude)
                        } else {
                            world.quake_all(magnitude)
                        }
                    }
                    "mute" => world.mute_player(args[0].to_owned(), character.name.to_owned()),
                    "player" => {
                        world.request_player_info(character.player_id.unwrap(), args[0].to_owned())
                    }
                    "inventory" => world
                        .request_player_inventory(character.player_id.unwrap(), args[0].to_owned()),
                    "freeze" => world.freeze_player(args[0].to_owned(), character.name.to_owned()),
                    "unfreeze" => {
                        world.unfreeze_player(args[0].to_owned(), character.name.to_owned())
                    }
                    "global" => world.toggle_global(character.name.to_owned()),
                    "remap" => world.reload_map(character.map_id),
                    "captcha" => {
                        world.show_captcha(args[0].to_owned(), args[1].parse::<i32>().unwrap())
                    }
                    "set" => world.set_character_property(
                        args[0].to_owned(),
                        args[1].to_owned(),
                        args[2].to_owned(),
                    ),
                    _ => {
                        send_error_message(
                            &player,
                            format!("Unimplemented command: {}", command.name),
                        );
                    }
                }
            }
        }
        None => {
            send_error_message(&player, format!("Unknown command: {}", command));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_quake_strength, facing_tile, quake_argument_strength};
    use eolib::protocol::{Coords, Direction};

    #[test]
    fn quake_strength_is_clamped_to_one_through_seven() {
        assert_eq!(clamp_quake_strength(0), 1);
        assert_eq!(clamp_quake_strength(1), 1);
        assert_eq!(clamp_quake_strength(5), 5);
        assert_eq!(clamp_quake_strength(7), 7);
        assert_eq!(clamp_quake_strength(8), 7);
    }

    #[test]
    fn quake_argument_strength_follows_the_option() {
        assert_eq!(quake_argument_strength(8, true), 7);
        assert_eq!(quake_argument_strength(0, true), 1);
        assert_eq!(quake_argument_strength(8, false), 8);
        assert_eq!(quake_argument_strength(0, false), 0);
    }

    #[test]
    fn facing_tile_follows_the_admin_direction() {
        let coords = Coords { x: 10, y: 20 };

        assert_eq!(facing_tile(coords, Direction::Left), Coords { x: 9, y: 20 });
        assert_eq!(facing_tile(coords, Direction::Up), Coords { x: 10, y: 19 });
        assert_eq!(
            facing_tile(coords, Direction::Right),
            Coords { x: 11, y: 20 }
        );
        assert_eq!(
            facing_tile(coords, Direction::Down),
            Coords { x: 10, y: 21 }
        );
        assert_eq!(facing_tile(coords, Direction::Unrecognized(9)), coords);
    }
}
