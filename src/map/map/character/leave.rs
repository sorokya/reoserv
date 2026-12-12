use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{AvatarRemoveServerPacket, WarpEffect},
};
use tokio::sync::oneshot;

use crate::{ARENAS, character::Character};

use super::super::Map;

impl Map {
    pub fn leave(
        &mut self,
        player_id: i32,
        warp_animation: Option<WarpEffect>,
        respond_to: oneshot::Sender<Character>,
        interact_player_id: Option<i32>,
    ) {
        if let Some(interact_player_id) = interact_player_id {
            self.cancel_trade(player_id, interact_player_id);
        }

        let target = match self.characters.remove(&player_id) {
            Some(character) => character,
            None => return,
        };

        // The world keeps the profile until the player logs out; this map just stops tracking
        // what it last sent so a later re-entry is sent again.
        self.profile_cache.remove(&player_id);

        if let Some(config) = ARENAS.load().arenas.iter().find(|a| a.map == self.id)
            && self.arena_players.iter().any(|p| p.player_id == player_id)
            && !config
                .spawns
                .iter()
                .any(|s| s.from.x == target.coords.x && s.from.y == target.coords.y)
        {
            self.arena_players.retain(|a| a.player_id != player_id);
            if self.arena_players.len() == 1 {
                self.abandon_arena();
            }
        }

        if !target.hidden {
            let packet = AvatarRemoveServerPacket {
                player_id,
                warp_effect: warp_animation,
            };

            self.send_packet_near(
                &target.coords,
                PacketAction::Remove,
                PacketFamily::Avatar,
                packet,
            );
        }

        let _ = respond_to.send(target);
    }
}
