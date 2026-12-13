use eolib::protocol::net::{Item, Spell};

use crate::db::{Db, DbTransaction, TransactionFuture, insert_params};

use super::{Character, QuestProgress};

pub(super) struct SaveCharacterTransaction {
    character: Character,
}

impl SaveCharacterTransaction {
    pub(super) fn new(character: Character) -> Self {
        Self { character }
    }
}

impl DbTransaction for SaveCharacterTransaction {
    fn run<'a>(self: Box<Self>, db: &'a mut Db) -> TransactionFuture<'a> {
        Box::pin(async move { self.character.update_in_transaction(db).await })
    }
}

pub struct SaveCharactersTransaction {
    characters: Vec<Character>,
}

impl SaveCharactersTransaction {
    pub fn new(characters: Vec<Character>) -> Self {
        Self { characters }
    }
}

impl DbTransaction for SaveCharactersTransaction {
    fn run<'a>(self: Box<Self>, db: &'a mut Db) -> TransactionFuture<'a> {
        Box::pin(async move {
            for character in &self.characters {
                character.update_in_transaction(db).await?;
            }

            Ok(())
        })
    }
}

impl Character {
    async fn update_in_transaction(&self, db: &mut Db) -> anyhow::Result<()> {
        let old_items = db
            .query_prepared(&insert_params(
                include_str!("../sql/get_character_inventory.sql"),
                &[("character_id", &self.id)],
            ))
            .await?
            .into_iter()
            .map(|row| Item {
                id: row.get_int(0).unwrap(),
                amount: row.get_int(1).unwrap(),
            })
            .collect::<Vec<_>>();

        let old_bank = db
            .query_prepared(&insert_params(
                include_str!("../sql/get_character_bank.sql"),
                &[("character_id", &self.id)],
            ))
            .await?
            .into_iter()
            .map(|row| Item {
                id: row.get_int(0).unwrap(),
                amount: row.get_int(1).unwrap(),
            })
            .collect::<Vec<_>>();

        let old_spells = db
            .query_prepared(&insert_params(
                include_str!("../sql/get_character_spells.sql"),
                &[("character_id", &self.id)],
            ))
            .await?
            .into_iter()
            .map(|row| Spell {
                id: row.get_int(0).unwrap(),
                level: row.get_int(1).unwrap(),
            })
            .collect::<Vec<_>>();

        let old_quests = db
            .query_prepared(&insert_params(
                include_str!("../sql/get_character_quest_progress.sql"),
                &[("character_id", &self.id)],
            ))
            .await?
            .into_iter()
            .map(|row| QuestProgress {
                id: row.get_int(0).unwrap(),
                ..Default::default()
            })
            .collect::<Vec<_>>();

        let old_auto_pickup = db
            .query_prepared(&insert_params(
                include_str!("../sql/get_character_auto_pickup.sql"),
                &[("character_id", &self.id)],
            ))
            .await?
            .into_iter()
            .map(|row| row.get_int(0).unwrap())
            .collect::<Vec<_>>();

        db.execute_prepared(&insert_params(
            include_str!("../sql/update_character.sql"),
            &[
                ("character_id", &self.id),
                ("title", &self.title),
                ("home", &self.home),
                ("fiance", &self.fiance),
                ("partner", &self.partner),
                ("admin_level", &i32::from(self.admin_level)),
                ("class", &(self.class as u32)),
                ("gender", &i32::from(self.gender)),
                ("race", &self.skin),
                ("hair_style", &(self.hair_style as u32)),
                ("hair_color", &(self.hair_color as u32)),
                ("bank_level", &self.bank_level),
                ("gold_bank", &self.gold_bank),
                ("guild_tag", &self.guild_tag),
                ("guild_rank_string", &self.guild_rank_string),
                ("guild_rank", &self.guild_rank),
                ("boots", &(self.equipment.boots as u32)),
                ("accessory", &(self.equipment.accessory as u32)),
                ("gloves", &(self.equipment.gloves as u32)),
                ("belt", &(self.equipment.belt as u32)),
                ("armor", &(self.equipment.armor as u32)),
                ("necklace", &(self.equipment.necklace as u32)),
                ("hat", &(self.equipment.hat as u32)),
                ("shield", &(self.equipment.shield as u32)),
                ("weapon", &(self.equipment.weapon as u32)),
                ("ring2", &(self.equipment.ring[1] as u32)),
                ("ring", &(self.equipment.ring[0] as u32)),
                ("armlet2", &(self.equipment.armlet[1] as u32)),
                ("armlet", &(self.equipment.armlet[0] as u32)),
                ("bracer2", &(self.equipment.bracer[1] as u32)),
                ("bracer", &(self.equipment.bracer[0] as u32)),
                ("map_id", &(self.map_id as u32)),
                ("x", &(self.coords.x as u32)),
                ("y", &(self.coords.y as u32)),
                ("direction", &i32::from(self.direction)),
                ("sitting", &i32::from(self.sit_state)),
                ("hidden", &i32::from(self.hidden)),
                ("level", &(self.level as u32)),
                ("experience", &self.experience),
                ("hp", &(self.hp as u32)),
                ("tp", &(self.tp as u32)),
                ("base_hp", &(self.base_hp as u32)),
                ("base_tp", &(self.base_tp as u32)),
                ("base_sp", &(self.base_sp as u32)),
                ("strength", &(self.base_strength as u32)),
                ("intelligence", &(self.base_intelligence as u32)),
                ("wisdom", &(self.base_wisdom as u32)),
                ("agility", &(self.base_agility as u32)),
                ("constitution", &(self.base_constitution as u32)),
                ("charisma", &(self.base_charisma as u32)),
                ("stat_points", &(self.stat_points as u32)),
                ("skill_points", &(self.skill_points as u32)),
                ("karma", &(self.karma as u32)),
                ("usage", &self.usage),
            ],
        ))
        .await?;

        for spell in &old_spells {
            if !self.has_spell(spell.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/delete_spell.sql"),
                    &[("character_id", &self.id), ("spell_id", &spell.id)],
                ))
                .await?;
            }
        }

        for spell in &self.spells {
            if !old_spells.iter().any(|s| s.id == spell.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/create_spell.sql"),
                    &[
                        ("character_id", &self.id),
                        ("spell_id", &spell.id),
                        ("level", &spell.level),
                    ],
                ))
                .await?;
            } else {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/update_spell.sql"),
                    &[
                        ("character_id", &self.id),
                        ("spell_id", &spell.id),
                        ("level", &spell.level),
                    ],
                ))
                .await?;
            }
        }

        for item in &old_items {
            if !self.items.iter().any(|i| i.id == item.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/delete_inventory_item.sql"),
                    &[("character_id", &self.id), ("item_id", &item.id)],
                ))
                .await?;
            }
        }

        for item in &self.items {
            if !old_items.iter().any(|i| i.id == item.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/create_inventory_item.sql"),
                    &[
                        ("character_id", &self.id),
                        ("item_id", &item.id),
                        ("quantity", &item.amount),
                    ],
                ))
                .await?;
            } else {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/update_inventory_item.sql"),
                    &[
                        ("character_id", &self.id),
                        ("item_id", &item.id),
                        ("quantity", &item.amount),
                    ],
                ))
                .await?;
            }
        }

        for item in &old_bank {
            if !self.bank.iter().any(|i| i.id == item.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/delete_bank_item.sql"),
                    &[("character_id", &self.id), ("item_id", &item.id)],
                ))
                .await?;
            }
        }

        for item in &self.bank {
            if !old_bank.iter().any(|i| i.id == item.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/create_bank_item.sql"),
                    &[
                        ("character_id", &self.id),
                        ("item_id", &item.id),
                        ("quantity", &item.amount),
                    ],
                ))
                .await?;
            } else {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/update_bank_item.sql"),
                    &[
                        ("character_id", &self.id),
                        ("item_id", &item.id),
                        ("quantity", &item.amount),
                    ],
                ))
                .await?;
            }
        }

        for quest in &old_quests {
            if !self.quests.iter().any(|q| q.id == quest.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/delete_quest_progress.sql"),
                    &[("character_id", &self.id), ("quest_id", &quest.id)],
                ))
                .await?;
            }
        }

        for quest in &self.quests {
            let mut npc_kills = String::from('{');
            for (index, (npc_id, kills)) in quest.npc_kills.iter().enumerate() {
                npc_kills.push_str(&format!(
                    "\"{}\":{}{}",
                    npc_id,
                    kills,
                    if index < quest.npc_kills.len() - 1 {
                        ","
                    } else {
                        ""
                    }
                ));
            }
            npc_kills.push('}');

            if !old_quests.iter().any(|q| q.id == quest.id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/create_quest_progress.sql"),
                    &[
                        ("character_id", &self.id),
                        ("quest_id", &quest.id),
                        ("state", &quest.state),
                        ("npc_kills", &npc_kills),
                        ("player_kills", &quest.player_kills),
                        ("done_at", &quest.done_at),
                        ("completions", &quest.completions),
                    ],
                ))
                .await?;
            } else {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/update_quest_progress.sql"),
                    &[
                        ("character_id", &self.id),
                        ("quest_id", &quest.id),
                        ("state", &quest.state),
                        ("npc_kills", &npc_kills),
                        ("player_kills", &quest.player_kills),
                        ("done_at", &quest.done_at),
                        ("completions", &quest.completions),
                    ],
                ))
                .await?;
            }
        }

        for item_id in &old_auto_pickup {
            if !self.auto_pickup_items.iter().any(|i| i == item_id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/delete_auto_pickup_item.sql"),
                    &[("character_id", &self.id), ("item_id", item_id)],
                ))
                .await?;
            }
        }

        for item_id in &self.auto_pickup_items {
            if !old_auto_pickup.iter().any(|i| i == item_id) {
                db.execute_prepared(&insert_params(
                    include_str!("../sql/create_auto_pickup_item.sql"),
                    &[("character_id", &self.id), ("item_id", item_id)],
                ))
                .await?;
            }
        }

        Ok(())
    }
}
