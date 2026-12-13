use eolib::{
    data::{EoReader, EoSerialize},
    protocol::{
        net::{
            PacketAction, PacketFamily,
            client::{
                GuildAcceptClientPacket, GuildAgreeClientPacket,
                GuildAgreeClientPacketInfoTypeData, GuildBuyClientPacket, GuildCreateClientPacket,
                GuildInfoType, GuildJunkClientPacket, GuildKickClientPacket, GuildOpenClientPacket,
                GuildPlayerClientPacket, GuildRankClientPacket, GuildRemoveClientPacket,
                GuildReportClientPacket, GuildRequestClientPacket, GuildTakeClientPacket,
                GuildTellClientPacket, GuildUseClientPacket,
            },
            server::{
                GuildAcceptServerPacket, GuildAgreeServerPacket, GuildMember,
                GuildRankServerPacket, GuildReply, GuildReplyServerPacket, GuildReportServerPacket,
                GuildSellServerPacket, GuildStaff, GuildTakeServerPacket, GuildTellServerPacket,
            },
        },
        r#pub::NpcType,
    },
};

use crate::{
    NPC_DB, SETTINGS,
    character::Character,
    db::{DbHandle, insert_params},
    map::registry,
    player::{
        PlayerHandle,
        player::guild::{
            guild_exists, validate_guild_description, validate_guild_name, validate_guild_rank,
            validate_guild_tag,
        },
    },
    utils::{can_recruit, capitalize, get_guild_ranks},
    word_filter::passes_word_filter,
    world::WorldHandle,
};

use super::super::Player;

impl Player {
    fn guild_open(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let open = match GuildOpenClientPacket::deserialize(&reader) {
                Ok(open) => open,
                Err(e) => {
                    tracing::error!("Error deserializing GuildOpenClientPacket: {}", e);
                    return;
                }
            };

            map.open_guild_master(self.id, open.npc_index);
        }
    }

    fn guild_request(&mut self, reader: EoReader) {
        let request = match GuildRequestClientPacket::deserialize(&reader) {
            Ok(request) => request,
            Err(e) => {
                tracing::error!("Error deserializing GuildRequestClientPacket: {}", e);
                return;
            }
        };

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        match self.session_id {
            Some(session_id) => {
                if session_id != request.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let player_id = self.id;
        let db = self.db.clone();

        self.guild_create_members = Vec::with_capacity(SETTINGS.load().guild.min_players);

        tokio::spawn(async move {
            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            if !validate_guild_tag(&request.guild_tag, &request.guild_name)
                || !validate_guild_name(&request.guild_name)
                || !passes_word_filter(&request.guild_name)
            {
                player.send_guild_reply(GuildReply::NotApproved);
                return;
            }

            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            let npc_db = NPC_DB.load();
            let npc_data = match npc_db.npcs.get(npc_id as usize - 1) {
                Some(npc_data) => npc_data,
                None => return,
            };

            if npc_data.r#type != NpcType::Guild {
                return;
            }

            if character.guild_tag.is_some()
                || character.get_item_amount(1) < SETTINGS.load().guild.create_cost
            {
                return;
            }

            if guild_exists(&db, &request.guild_tag, &request.guild_name).await {
                player.send_guild_reply(GuildReply::Exists);
                return;
            }

            if SETTINGS.load().guild.min_players == 1 {
                player.send_guild_reply(GuildReply::CreateAddConfirm);
            } else {
                let player_count = match map.get_player_count(|c| c.guild_tag.is_none()).await {
                    Ok(player_count) => player_count,
                    Err(e) => {
                        tracing::warn!("Failed to get player count: {}", e);
                        player.send_guild_reply(GuildReply::NoCandidates);
                        return;
                    }
                };
                if player_count < SETTINGS.load().guild.min_players {
                    player.send_guild_reply(GuildReply::NoCandidates);
                    return;
                }

                player.send_guild_reply(GuildReply::CreateBegin);
                map.send_guild_create_requests(
                    player_id,
                    format!(
                        "{} ({})",
                        capitalize(&character.name.to_lowercase()),
                        request.guild_tag.to_uppercase()
                    ),
                );
            }
        });
    }

    fn guild_accept(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let accept = match GuildAcceptClientPacket::deserialize(&reader) {
                Ok(accept) => accept,
                Err(e) => {
                    tracing::error!("Error deserializing GuildAcceptClientPacket: {}", e);
                    return;
                }
            };

            map.accept_guild_creation_request(self.id, accept.inviter_player_id);
        }
    }

    fn guild_create(&mut self, reader: EoReader) {
        let create = match GuildCreateClientPacket::deserialize(&reader) {
            Ok(create) => create,
            Err(e) => {
                tracing::error!("Error deserializing GuildCreateClientPacket: {}", e);
                return;
            }
        };

        if self.guild_create_members.len() + 1 < SETTINGS.load().guild.min_players {
            return;
        }

        match self.session_id {
            Some(session_id) => {
                if session_id != create.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let player_id = self.id;
        let db = self.db.clone();
        let guild_create_members = self.guild_create_members.clone();
        self.guild_create_members.clear();

        tokio::spawn(async move {
            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            if !validate_guild_tag(&create.guild_tag, &create.guild_name)
                || !validate_guild_name(&create.guild_name)
                || !passes_word_filter(&create.guild_name)
            {
                // The original's Create path validates silently; only the
                // Request path answers NotApproved.
                return;
            }

            if !validate_guild_description(&create.description) {
                player.send_guild_reply(GuildReply::NotApproved);
                return;
            }

            if character.guild_tag.is_some()
                || character.get_item_amount(1) < SETTINGS.load().guild.create_cost
            {
                return;
            }

            if guild_exists(&db, &create.guild_tag, &create.guild_name).await {
                player.send_guild_reply(GuildReply::Exists);
                return;
            }

            let guild_tag = create.guild_tag.to_uppercase();

            if let Err(e) =
                create_guild(&db, &guild_tag, &create.guild_name, &create.description).await
            {
                tracing::error!("Error creating guild: {}", e);
                return;
            }

            map.finish_guild_creation(
                player_id,
                guild_create_members,
                guild_tag,
                create.guild_name,
            );
        });
    }

    fn guild_player(&mut self, reader: EoReader) {
        let packet = match GuildPlayerClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildPlayerClientPacket: {}", e);
                return;
            }
        };

        match self.session_id {
            Some(session_id) => {
                if session_id != packet.session_id {
                    return;
                }
            }
            None => return,
        }

        if let Some(map) = &self.map {
            map.request_to_join_guild(self.id, packet.guild_tag, packet.recruiter_name);
        }
    }

    fn guild_use(&mut self, reader: EoReader) {
        let packet = match GuildUseClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildUseClientPacket: {}", e);
                return;
            }
        };

        match self.interact_player_id {
            Some(id) => {
                if id != packet.player_id {
                    return;
                }
            }
            None => return,
        }

        self.interact_player_id = None;

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let recruiter_id = self.id;

        let db = self.db.clone();

        tokio::spawn(async move {
            let character = match map.get_character(recruiter_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let tag = match character.guild_tag {
                Some(ref tag) => tag,
                None => return,
            };

            if !can_recruit(character.guild_rank) {
                return;
            }

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            let guild_bank = get_guild_bank(&db, tag).await;
            if guild_bank < SETTINGS.load().guild.recruit_cost {
                player.send(
                    PacketAction::Reply,
                    PacketFamily::Guild,
                    &GuildReplyServerPacket {
                        reply_code: GuildReply::AccountLow,
                        reply_code_data: None,
                    },
                );
                return;
            }

            if let Err(e) =
                set_guild_bank(&db, tag, guild_bank - SETTINGS.load().guild.recruit_cost).await
            {
                tracing::error!("Error setting guild bank: {}", e);
                return;
            }

            let guild_name = match get_guild_name(&db, tag).await {
                Some(guild_name) => guild_name,
                None => return,
            };

            let rank_string = match get_new_member_guild_rank(&db, tag).await {
                Some(rank_string) => rank_string,
                None => return,
            };

            map.join_guild(
                packet.player_id,
                recruiter_id,
                tag.to_owned(),
                guild_name,
                rank_string,
            );
        });
    }

    fn guild_kick(&mut self, reader: EoReader) {
        let packet = match GuildKickClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildKickClientPacket: {}", e);
                return;
            }
        };

        match self.session_id {
            Some(id) => {
                if id != packet.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let player_id = self.id;
        let world = self.world.clone();
        let db = self.db.clone();

        tokio::spawn(async move {
            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            if !character.is_guild_leader() {
                return;
            }

            match get_online_character_by_name(&world, &packet.member_name).await {
                Some(member) => {
                    if member.guild_tag != character.guild_tag {
                        player.send_guild_reply(GuildReply::RemoveNotMember);
                        return;
                    }

                    if member.is_guild_leader() {
                        player.send_guild_reply(GuildReply::RemoveLeader);
                        return;
                    }

                    let member_map = match registry::get_map(member.map_id) {
                        Some(map) => map,
                        None => {
                            tracing::error!("Error getting map {}", member.map_id);
                            return;
                        }
                    };

                    let member_player_id = match member.player_id {
                        Some(player_id) => player_id,
                        None => return,
                    };
                    member_map.kick_from_guild(member_player_id);

                    // TODO: Guild announce
                    // self.world.guild_announcement(guild_id, "Blah was kicked from the guild")

                    player.send_guild_reply(GuildReply::Removed);
                }
                None => {
                    // The original kicks an offline member through the database
                    // (Packets.cpp:6518-6541).
                    let guild_tag = match character.guild_tag.as_ref() {
                        Some(guild_tag) => guild_tag,
                        None => return,
                    };

                    let member_rank = match db
                        .query_int(&insert_params(
                            include_str!("../../../sql/get_character_guild_rank.sql"),
                            &[("name", &packet.member_name), ("guild_tag", guild_tag)],
                        ))
                        .await
                    {
                        Ok(Some(rank)) => rank,
                        Ok(None) => return,
                        Err(e) => {
                            tracing::error!("Error getting character guild rank: {}", e);
                            return;
                        }
                    };

                    if member_rank == 1 {
                        player.send_guild_reply(GuildReply::RemoveLeader);
                        return;
                    }

                    if let Err(e) = db
                        .execute(&insert_params(
                            include_str!("../../../sql/remove_character_from_guild.sql"),
                            &[("name", &packet.member_name), ("guild_tag", guild_tag)],
                        ))
                        .await
                    {
                        tracing::error!("Error removing character from guild: {}", e);
                        return;
                    }

                    player.send_guild_reply(GuildReply::Removed);
                }
            }
        });
    }

    fn guild_take(&mut self, reader: EoReader) {
        let packet = match GuildTakeClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildTakeClientPacket: {}", e);
                return;
            }
        };

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        match self.session_id {
            Some(id) => {
                if id != packet.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let db = self.db.clone();
        let player_id = self.id;

        tokio::spawn(async move {
            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            let npc_db = NPC_DB.load();
            let npc_data = match npc_db.npcs.get(npc_id as usize - 1) {
                Some(npc_data) => npc_data,
                None => return,
            };

            if npc_data.r#type != NpcType::Guild {
                return;
            }

            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let guild_tag = match character.guild_tag.as_ref() {
                Some(guild_tag) => guild_tag,
                None => return,
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            match packet.info_type {
                GuildInfoType::Description => {
                    let description = get_guild_description(&db, guild_tag).await;

                    player.send(
                        PacketAction::Take,
                        PacketFamily::Guild,
                        &GuildTakeServerPacket { description },
                    );
                }
                GuildInfoType::Ranks => {
                    let ranks = get_guild_ranks(&db, guild_tag).await;

                    player.send(
                        PacketAction::Rank,
                        PacketFamily::Guild,
                        &GuildRankServerPacket {
                            ranks: [
                                ranks[0].to_owned(),
                                ranks[1].to_owned(),
                                ranks[2].to_owned(),
                                ranks[3].to_owned(),
                                ranks[4].to_owned(),
                                ranks[5].to_owned(),
                                ranks[6].to_owned(),
                                ranks[7].to_owned(),
                                ranks[8].to_owned(),
                            ],
                        },
                    );
                }
                GuildInfoType::Bank => {
                    let gold_amount = get_guild_bank(&db, guild_tag).await;

                    player.send(
                        PacketAction::Sell,
                        PacketFamily::Guild,
                        &GuildSellServerPacket { gold_amount },
                    );
                }
                _ => {}
            }
        });
    }

    fn guild_buy(&mut self, reader: EoReader) {
        let packet = match GuildBuyClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildBuyClientPacket: {}", e);
                return;
            }
        };

        if self.trading {
            return;
        }

        if packet.gold_amount < SETTINGS.load().guild.min_deposit {
            return;
        }

        match self.session_id {
            Some(session_id) => {
                if session_id != packet.session_id {
                    return;
                }
            }
            None => {
                return;
            }
        };

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        map.deposit_guild_gold(self.id, npc_index, packet.gold_amount);
    }

    fn guild_agree(&mut self, reader: EoReader) {
        let packet = match GuildAgreeClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildAgreeClientPacket: {}", e);
                return;
            }
        };

        let info_type_data = match packet.info_type_data {
            Some(info_type_data) => info_type_data,
            None => return,
        };

        match self.session_id {
            Some(id) => {
                if id != packet.session_id {
                    return;
                }
            }
            None => return,
        }

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let db = self.db.clone();

        let player_id = self.id;

        tokio::spawn(async move {
            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            match NPC_DB.load().npcs.get(npc_id as usize - 1) {
                Some(npc_data) => {
                    if npc_data.r#type != NpcType::Guild {
                        return;
                    }
                }
                None => return,
            };

            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => {
                    return;
                }
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            match character.guild_rank {
                Some(rank_index) => {
                    if rank_index > 1 {
                        return;
                    }
                }
                None => return,
            }

            let guild_tag = match character.guild_tag.as_ref() {
                Some(guild_tag) => guild_tag,
                None => return,
            };

            match info_type_data {
                GuildAgreeClientPacketInfoTypeData::Description(description) => {
                    update_guild_description(player, guild_tag, description.description, &db).await
                }
                GuildAgreeClientPacketInfoTypeData::Ranks(ranks) => {
                    update_guild_ranks(player, guild_tag, ranks.ranks, &db).await
                }
            }
        });
    }

    fn guild_rank(&mut self, reader: EoReader) {
        let packet = match GuildRankClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildRankClientPacket: {}", e);
                return;
            }
        };

        if !(1..=9).contains(&packet.rank) {
            return;
        }

        match self.session_id {
            Some(id) => {
                if id != packet.session_id {
                    return;
                }
            }
            None => return,
        }

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let world = self.world.clone();

        let db = self.db.clone();

        let player_id = self.id;

        tokio::spawn(async move {
            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            match NPC_DB.load().npcs.get(npc_id as usize - 1) {
                Some(npc_data) => {
                    if npc_data.r#type != NpcType::Guild {
                        return;
                    }
                }
                None => return,
            };

            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => {
                    return;
                }
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            if !character.is_guild_leader() {
                return;
            }

            let guild_tag = match character.guild_tag {
                Some(ref guild_tag) => guild_tag,
                None => return,
            };

            let ranks = get_guild_ranks(&db, guild_tag).await;
            let rank_str = match ranks.get(packet.rank as usize - 1) {
                Some(rank) => rank,
                None => return,
            };

            let target_character =
                match get_online_character_by_name(&world, &packet.member_name).await {
                    Some(character) => character,
                    None => {
                        // The original changes an offline member's rank in the database
                        // (Packets.cpp:6492-6515).
                        let member_rank = match db
                            .query_int(&insert_params(
                                include_str!("../../../sql/get_character_guild_rank.sql"),
                                &[("name", &packet.member_name), ("guild_tag", guild_tag)],
                            ))
                            .await
                        {
                            Ok(Some(rank)) => rank,
                            Ok(None) => return,
                            Err(e) => {
                                tracing::error!("Error getting character guild rank: {}", e);
                                return;
                            }
                        };

                        if member_rank == 1 {
                            player.send_guild_reply(GuildReply::RankingLeader);
                            return;
                        }

                        if let Err(e) = db
                            .execute(&insert_params(
                                include_str!("../../../sql/update_character_guild_rank.sql"),
                                &[
                                    ("guild_rank", &packet.rank),
                                    ("guild_rank_string", rank_str),
                                    ("name", &packet.member_name),
                                    ("guild_tag", guild_tag),
                                ],
                            ))
                            .await
                        {
                            tracing::error!("Error updating character guild rank: {}", e);
                            return;
                        }

                        player.send_guild_reply(GuildReply::Updated);
                        return;
                    }
                };

            let target_guild_tag = match target_character.guild_tag {
                Some(ref guild_tag) => guild_tag,
                None => return,
            };

            if guild_tag != target_guild_tag {
                player.send_guild_reply(GuildReply::RankingNotMember);
                return;
            }

            if target_character.is_guild_leader() {
                player.send_guild_reply(GuildReply::RankingLeader);
                return;
            }

            let map = match registry::get_map(target_character.map_id) {
                Some(map) => map,
                None => {
                    tracing::error!("Error getting map {}", target_character.map_id);
                    return;
                }
            };

            let target_player_id = match target_character.player_id {
                Some(player_id) => player_id,
                None => return,
            };
            map.update_guild_rank(target_player_id, packet.rank, rank_str);

            player.send_guild_reply(GuildReply::Updated);
        });
    }

    fn guild_report(&mut self, reader: EoReader) {
        let report = match GuildReportClientPacket::deserialize(&reader) {
            Ok(report) => report,
            Err(e) => {
                tracing::error!("Error deserializing GuildReportClientPacket: {}", e);
                return;
            }
        };

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        match self.session_id {
            Some(id) => {
                if id != report.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let db = self.db.clone();
        let player_id = self.id;

        tokio::spawn(async move {
            let player = match map.get_character(player_id).await {
                Ok(Some(character)) => match &character.player {
                    Some(player) => player.to_owned(),
                    None => return,
                },
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            let npc_db = NPC_DB.load();
            let npc_data = match npc_db.npcs.get(npc_id as usize - 1) {
                Some(npc_data) => npc_data,
                None => return,
            };

            if npc_data.r#type != NpcType::Guild {
                return;
            }

            let row = match db
            .query_one(&insert_params("SELECT `id`, `tag`, `name`, `description`, `bank`, `created_at` FROM `guilds` WHERE :guild_identity IN (`tag`, `name`)", &[("guild_identity", &report.guild_identity)])).await {
                Ok(Some(row)) => row,
                Ok(None) => {
                    player.send_guild_reply(GuildReply::NotFound);
                    return;
                }
                Err(e) => {
                    tracing::error!("Error getting guild details: {}", e);
                    return;
                }
            };

            let guild_id = row.get_int(0).unwrap();
            let tag = row.get_string(1).unwrap();

            let staff = match db.query_map(
                &insert_params(
                    "SELECT `guild_rank`, `name` FROM `characters` WHERE `guild_id` = :guild_id AND `guild_rank` <= 2",
                    &[("guild_id", &guild_id)],
                ),
                |row| GuildStaff {
                    rank: row.get_int(0).unwrap(),
                    name: row.get_string(1).unwrap(),
                },
            ).await {
                Ok(staff) => staff,
                Err(e) => {
                    tracing::error!("Error getting guild staff: {}", e);
                    return;
                }
            };

            let ranks = get_guild_ranks(&db, &tag).await;

            let mut packet = GuildReportServerPacket::default();

            for (index, rank) in packet.ranks.iter_mut().enumerate() {
                *rank = format!("{:<4}", ranks.get(index).cloned().unwrap_or_default());
            }

            packet.staff = staff;

            packet.tag = tag;
            packet.name = row.get_string(2).unwrap();
            packet.description = row.get_string(3).unwrap();

            let created_at = row.get_date(5).unwrap();
            packet.create_date = created_at.format("%Y-%m-%d").to_string();

            let bank = row.get_int(4).unwrap();
            packet.wealth = if bank < 2000 {
                "bankrupt".to_string()
            } else if bank < 10_000 {
                "poor".to_string()
            } else if bank < 50_000 {
                "normal".to_string()
            } else if bank < 100_000 {
                "wealthy".to_string()
            } else {
                "very wealthy".to_string()
            };

            player.send(PacketAction::Report, PacketFamily::Guild, &packet);
        });
    }

    fn guild_tell(&mut self, reader: EoReader) {
        let tell = match GuildTellClientPacket::deserialize(&reader) {
            Ok(tell) => tell,
            Err(e) => {
                tracing::error!("Error deserializing GuildTellClientPacket: {}", e);
                return;
            }
        };

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        match self.session_id {
            Some(id) => {
                if id != tell.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.clone(),
            None => return,
        };

        let db = self.db.clone();

        let player_id = self.id;

        tokio::spawn(async move {
            let player = match map.get_character(player_id).await {
                Ok(Some(character)) => match &character.player {
                    Some(player) => player.to_owned(),
                    None => return,
                },
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            let npc_db = NPC_DB.load();
            let npc_data = match npc_db.npcs.get(npc_id as usize - 1) {
                Some(npc_data) => npc_data,
                None => return,
            };

            if npc_data.r#type != NpcType::Guild {
                return;
            }

            let members: Vec<GuildMember> = match db
                .query_map(
                    &insert_params(
                        include_str!("../../../sql/get_guild_memberlist.sql"),
                        &[("guild_identity", &tell.guild_identity)],
                    ),
                    |row| GuildMember {
                        rank: row.get_int(1).unwrap(),
                        name: row.get_string(0).unwrap(),
                        rank_name: row.get_string(2).unwrap(),
                    },
                )
                .await
            {
                Ok(members) => members,
                Err(e) => {
                    tracing::error!("Error getting guild memberlist: {}", e);
                    return;
                }
            };

            if members.is_empty() {
                player.send_guild_reply(GuildReply::NotFound);
                return;
            }

            player.send(
                PacketAction::Tell,
                PacketFamily::Guild,
                &GuildTellServerPacket { members },
            );
        });
    }

    fn guild_remove(&mut self, reader: EoReader) {
        let remove = match GuildRemoveClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildRemoveClientPacket: {}", e);
                return;
            }
        };

        match self.session_id {
            Some(id) => {
                if id != remove.session_id {
                    return;
                }
            }
            None => return,
        }

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let player_id = self.id;

        let db = self.db.clone();

        tokio::spawn(async move {
            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            let player = match &character.player {
                Some(player) => player,
                None => return,
            };

            let guild_tag = match character.guild_tag {
                Some(ref tag) => tag,
                None => return,
            };

            if character.guild_rank == Some(1) {
                let leader_count = match db
                    .query_int(&insert_params(
                        include_str!("../../../sql/get_count_guild_leader.sql"),
                        &[("guild_tag", guild_tag)],
                    ))
                    .await
                {
                    Ok(count) => count.unwrap_or(1),
                    Err(e) => {
                        tracing::error!("Error getting leader count: {}", e);
                        return;
                    }
                };

                if leader_count == 1 {
                    player.send_server_message("You are the last leader and cannot leave the guild. You must promote someone else to leader first.");

                    let guild_name = match character.guild_name.clone() {
                        Some(guild_name) => guild_name,
                        None => return,
                    };
                    let rank_name = match character.guild_rank_string.clone() {
                        Some(rank_name) => rank_name,
                        None => return,
                    };

                    // This is dumb but it tricks the v28 client into keeping you in your guild
                    player.send(
                        PacketAction::Agree,
                        PacketFamily::Guild,
                        &GuildAgreeServerPacket {
                            recruiter_id: player_id,
                            guild_tag: guild_tag.to_owned(),
                            guild_name,
                            rank_name,
                        },
                    );

                    player.send(
                        PacketAction::Accept,
                        PacketFamily::Guild,
                        &GuildAcceptServerPacket { rank: 1 },
                    );

                    return;
                }
            }

            map.leave_guild(player_id);
        });
    }

    fn guild_junk(&mut self, reader: EoReader) {
        let junk = match GuildJunkClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing GuildJunkClientPacket: {}", e);
                return;
            }
        };

        match self.session_id {
            Some(id) => {
                if id != junk.session_id {
                    return;
                }
            }
            None => return,
        }

        let npc_index = match self.interact_npc_index {
            Some(npc_index) => npc_index,
            None => return,
        };

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let world = self.world.clone();
        let player_id = self.id;

        tokio::spawn(async move {
            let npc_id = match map.get_npc_id_for_index(npc_index).await {
                Ok(Some(npc_id)) => npc_id,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!("Failed to get NPC id for index: {}", e);
                    return;
                }
            };

            match NPC_DB.load().npcs.get(npc_id as usize - 1) {
                Some(npc_data) => {
                    if npc_data.r#type != NpcType::Guild {
                        return;
                    }
                }
                None => return,
            };

            let character = match map.get_character(player_id).await {
                Ok(Some(character)) => character,
                Ok(None) => {
                    return;
                }
                Err(e) => {
                    tracing::warn!("Failed to get character: {}", e);
                    return;
                }
            };

            if !character.is_guild_leader() {
                return;
            }

            let guild_tag = match character.guild_tag {
                Some(ref guild_tag) => guild_tag,
                None => return,
            };

            world.disband_guild(guild_tag.to_owned());
        });
    }

    pub fn handle_guild(&mut self, action: PacketAction, reader: EoReader) {
        match action {
            PacketAction::Open => self.guild_open(reader),
            PacketAction::Request => self.guild_request(reader),
            PacketAction::Accept => self.guild_accept(reader),
            PacketAction::Create => self.guild_create(reader),
            PacketAction::Player => self.guild_player(reader),
            PacketAction::Use => self.guild_use(reader),
            PacketAction::Kick => self.guild_kick(reader),
            PacketAction::Take => self.guild_take(reader),
            PacketAction::Buy => self.guild_buy(reader),
            PacketAction::Agree => self.guild_agree(reader),
            PacketAction::Rank => self.guild_rank(reader),
            PacketAction::Report => self.guild_report(reader),
            PacketAction::Tell => self.guild_tell(reader),
            PacketAction::Remove => self.guild_remove(reader),
            PacketAction::Junk => self.guild_junk(reader),
            _ => tracing::error!("Unhandled packet Guild_{:?}", action),
        }
    }
}

async fn get_online_character_by_name(world: &WorldHandle, name: &str) -> Option<Box<Character>> {
    match world.get_character_by_name(name).await {
        Ok(character) => Some(character),
        Err(_) => {
            let lowercase = name.to_lowercase();
            if lowercase == name {
                None
            } else {
                world.get_character_by_name(&lowercase).await.ok()
            }
        }
    }
}

async fn update_guild_description(
    player: &PlayerHandle,
    tag: &str,
    description: String,
    db: &DbHandle,
) {
    if !validate_guild_description(&description) {
        return;
    }

    match db
        .execute(&insert_params(
            "UPDATE `guilds` SET `description` = :description WHERE `tag` = :tag",
            &[
                ("description", &description.to_string()),
                ("tag", &tag.to_string()),
            ],
        ))
        .await
    {
        Ok(_) => {
            player.send_guild_reply(GuildReply::Updated);
        }
        Err(e) => {
            tracing::error!("Error updating guild description: {}", e);
        }
    };
}

async fn update_guild_ranks(player: &PlayerHandle, tag: &str, ranks: [String; 9], db: &DbHandle) {
    if ranks.iter().any(|rank| !validate_guild_rank(rank)) {
        return;
    }

    let existing_ranks = get_guild_ranks(db, tag).await;

    for (index, rank) in ranks.iter().enumerate() {
        if existing_ranks[index].eq(rank) {
            continue;
        }

        if let Err(e) = db
            .execute(&insert_params(
                include_str!("../../../sql/update_guild_rank.sql"),
                &[
                    ("rank", &rank.to_string()),
                    ("tag", &tag.to_string()),
                    ("index", &index.to_string()),
                ],
            ))
            .await
        {
            tracing::error!("Error updating guild rank: {}", e);
            return;
        }
    }

    player.send_guild_reply(GuildReply::RanksUpdated);
}

async fn get_guild_description(db: &DbHandle, tag: &str) -> String {
    let value = match db
        .query_string(&insert_params(
            include_str!("../../../sql/get_guild_description.sql"),
            &[("tag", &tag.to_string())],
        ))
        .await
    {
        Ok(description) => description,
        Err(e) => {
            tracing::error!("Error getting guild description: {}", e);
            None
        }
    };

    match value {
        Some(description) => {
            if description.is_empty() {
                " ".to_string()
            } else {
                description
            }
        }
        None => " ".to_string(),
    }
}

async fn get_guild_bank(db: &DbHandle, tag: &str) -> i32 {
    match db
        .query_int(&insert_params(
            "SELECT `bank` FROM `guilds` WHERE `tag` = :tag",
            &[("tag", &tag.to_string())],
        ))
        .await
    {
        Ok(Some(amount)) => amount,
        Err(e) => {
            tracing::error!("Error getting guild bank: {}", e);
            0
        }
        _ => 0,
    }
}

async fn set_guild_bank(db: &DbHandle, tag: &str, bank: i32) -> anyhow::Result<()> {
    db.execute(&insert_params(
        "UPDATE `guilds` SET `bank` = :bank WHERE `tag` = :tag",
        &[("bank", &bank.to_string()), ("tag", &tag.to_string())],
    ))
    .await
}

async fn get_guild_name(db: &DbHandle, tag: &str) -> Option<String> {
    match db
        .query_string(&insert_params(
            "SELECT `name` FROM `guilds` WHERE `tag` = :tag",
            &[("tag", &tag.to_string())],
        ))
        .await
    {
        Ok(Some(name)) => Some(name),
        Err(e) => {
            tracing::error!("Error getting guild name: {}", e);
            None
        }
        _ => None,
    }
}

async fn get_new_member_guild_rank(db: &DbHandle, tag: &str) -> Option<String> {
    match db
        .query_string(&insert_params(
            "SELECT `rank` FROM `guilds` INNER JOIN `guild_ranks` ON `guild_ranks`.`guild_id` = `guilds`.`id` AND `guild_ranks`.`index` = 8 WHERE `tag` = :tag",
            &[("tag", &tag.to_string())],
        ))
        .await
    {
        Ok(Some(rank)) => Some(rank),
        Err(e) => {
            tracing::error!("Error getting guild rank: {}", e);
            None
        }
        _ => None,
    }
}

async fn create_guild(
    db: &DbHandle,
    tag: &str,
    name: &str,
    description: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let guild_id = db
        .execute_returning_id(&insert_params(
            include_str!("../../../sql/create_guild.sql"),
            &[
                ("tag", &tag.to_string()),
                ("name", &name.to_string()),
                ("description", &description.to_string()),
            ],
        ))
        .await?
        .ok_or("Failed to get new guild id")?;

    db.execute(&insert_params(
        include_str!("../../../sql/create_guild_ranks.sql"),
        &[
            ("guild_id", &guild_id.to_string()),
            (
                "leader_rank_name",
                &SETTINGS.load().guild.default_leader_rank_name.clone(),
            ),
            (
                "recruiter_rank_name",
                &SETTINGS.load().guild.default_recruiter_rank_name.clone(),
            ),
            (
                "new_member_rank_name",
                &SETTINGS.load().guild.default_new_member_rank_name.clone(),
            ),
        ],
    ))
    .await?;

    Ok(())
}
