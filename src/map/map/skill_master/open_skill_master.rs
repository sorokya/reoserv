use eolib::protocol::{
    net::{
        PacketAction, PacketFamily,
        server::{SkillLearn, SkillStatRequirements, StatSkillOpenServerPacket},
    },
    r#pub::NpcType,
};

use crate::{NPC_DB, SKILL_MASTER_DB, utils::in_client_range};

use super::super::Map;

impl Map {
    pub fn open_skill_master(&mut self, player_id: i32, npc_index: i32, session_id: i32) {
        let npc = match self.npcs.iter().find(|npc| npc.index == npc_index) {
            Some(npc) => npc,
            None => return,
        };

        let npc_db = NPC_DB.load();
        let npc_data = match npc_db.npcs.get(npc.id as usize - 1) {
            Some(npc_data) => npc_data,
            None => return,
        };

        if npc_data.r#type != NpcType::Trainer {
            return;
        }

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !in_client_range(&character.coords, &npc.coords) {
            return;
        }

        let skill_master_db = SKILL_MASTER_DB.load();
        let skill_master = match skill_master_db
            .skill_masters
            .iter()
            .find(|skill_master| skill_master.behavior_id == npc_data.behavior_id)
        {
            Some(skill_master) => skill_master,
            None => return,
        };

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        player.set_interact_npc_index(npc_index);

        player.send(
            PacketAction::Open,
            PacketFamily::StatSkill,
            &StatSkillOpenServerPacket {
                session_id,
                shop_name: skill_master.name.clone(),
                skills: skill_master
                    .skills
                    .iter()
                    .map(|skill| SkillLearn {
                        id: skill.skill_id,
                        level_requirement: skill.level_requirement,
                        class_requirement: skill.class_requirement,
                        cost: skill.price,
                        skill_requirements: skill.skill_requirements,
                        stat_requirements: SkillStatRequirements {
                            str: skill.str_requirement,
                            intl: skill.int_requirement,
                            wis: skill.wis_requirement,
                            agi: skill.agi_requirement,
                            con: skill.con_requirement,
                            cha: skill.cha_requirement,
                        },
                    })
                    .collect(),
            },
        );
    }
}
