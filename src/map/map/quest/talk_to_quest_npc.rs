use std::cmp::Ordering;

use eolib::protocol::{
    net::{
        PacketAction, PacketFamily,
        server::{
            DialogEntry, DialogEntryEntryTypeData, DialogEntryEntryTypeDataLink, DialogEntryType,
            DialogQuestEntry, QuestDialogServerPacket, QuestReportServerPacket,
        },
    },
    r#pub::NpcType,
};
use eoplus::{Arg, Quest};

use crate::{NPC_DB, QUEST_DB, SETTINGS, character::QuestProgress, utils::in_client_range};

use super::super::Map;
use super::try_take_quest_cooldown;

impl Map {
    pub fn talk_to_quest_npc(
        &mut self,
        player_id: i32,
        npc_index: i32,
        quest_id: i32,
        session_id: i32,
    ) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        let npc = match self.npcs.iter().find(|npc| npc.index == npc_index) {
            Some(npc) => npc,
            None => return,
        };

        let npc_db = NPC_DB.load();
        let npc_data = match npc_db.npcs.get(npc.id as usize - 1) {
            Some(npc_data) => npc_data,
            None => return,
        };

        if npc_data.r#type != NpcType::Quest || !in_client_range(&character.coords, &npc.coords) {
            return;
        }

        let quest_db = QUEST_DB.load();
        let max_active = SETTINGS.load().quests.max_active;
        let quests_for_npc = quest_db
            .iter()
            .filter(|(id, quest)| {
                if !can_start_quest(&character.quests, **id, max_active) {
                    return false;
                }

                let progress = character.get_quest_progress(**id);
                quest.states[progress.state as usize]
                    .actions
                    .iter()
                    .any(|action| {
                        (action.name == "AddNpcText" || action.name == "AddNpcInput")
                            && action.args[0] == Arg::Int(npc_data.behavior_id)
                    })
            })
            .collect::<Vec<(&i32, &Quest)>>();

        if quests_for_npc.is_empty() {
            return;
        }

        let (quest_id, quest) = if quest_id > 0 {
            match quests_for_npc.iter().find(|(id, _)| **id == quest_id) {
                Some((id, quest)) => (id, quest),
                None => return,
            }
        } else {
            (&quests_for_npc[0].0, &quests_for_npc[0].1)
        };

        let progress = character.get_quest_progress(**quest_id);

        let dialog_entries = quest.states[progress.state as usize]
            .actions
            .iter()
            .filter_map(|action| {
                if (action.name == "AddNpcText" || action.name == "AddNpcInput")
                    && action.args[0] == Arg::Int(npc_data.behavior_id)
                {
                    Some(DialogEntry {
                        entry_type: if action.name == "AddNpcText" {
                            DialogEntryType::Text
                        } else {
                            DialogEntryType::Link
                        },
                        entry_type_data: if action.name == "AddNpcText" {
                            None
                        } else {
                            Some(DialogEntryEntryTypeData::Link(
                                DialogEntryEntryTypeDataLink {
                                    link_id: match action.args[1] {
                                        Arg::Int(link_id) => link_id,
                                        _ => {
                                            tracing::error!("Invalid argument for AddNpcText");
                                            return None;
                                        }
                                    },
                                },
                            ))
                        },
                        line: match &action.args[if action.name == "AddNpcText" { 1 } else { 2 }] {
                            Arg::Str(line) => line.to_owned(),
                            _ => {
                                tracing::error!("Could not find NPC dialog line");
                                return None;
                            }
                        },
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<DialogEntry>>();

        let mut quest_entries = quests_for_npc
            .iter()
            .filter_map(|(quest_id, quest)| {
                let progress = character.get_quest_progress(**quest_id);

                if quest.states[progress.state as usize]
                    .actions
                    .iter()
                    .any(|action| {
                        (action.name == "AddNpcText" || action.name == "AddNpcInput")
                            && action.args[0] == Arg::Int(npc_data.behavior_id)
                    })
                {
                    Some(DialogQuestEntry {
                        quest_id: **quest_id,
                        quest_name: quest.name.to_owned(),
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<DialogQuestEntry>>();

        quest_entries.sort_by(|a, b| {
            if a.quest_id == **quest_id {
                Ordering::Less
            } else {
                a.quest_id.partial_cmp(&b.quest_id).unwrap()
            }
        });

        character.save_quest_progress(**quest_id, progress.state);

        let player = match character.player {
            Some(ref player) => player,
            None => return,
        };

        player.set_interact_npc_index(npc_index);

        player.send(
            PacketAction::Dialog,
            PacketFamily::Quest,
            &QuestDialogServerPacket {
                behavior_id: npc_data.behavior_id,
                quest_id: **quest_id,
                session_id,
                dialog_id: 0,
                quest_entries,
                dialog_entries,
            },
        );

        let messages = if try_take_quest_cooldown(&mut self.quest_cooldown) {
            quest.states[progress.state as usize]
                .actions
                .iter()
                .filter_map(|action| {
                    if action.name == "AddNpcChat"
                        && action.args[0] == Arg::Int(npc_data.behavior_id)
                    {
                        Some(match &action.args[1] {
                            Arg::Str(message) => message.to_owned(),
                            _ => {
                                tracing::error!("Invalid argument for AddNpcChat");
                                return None;
                            }
                        })
                    } else {
                        None
                    }
                })
                .collect::<Vec<String>>()
        } else {
            Vec::new()
        };

        if !messages.is_empty() {
            let packet = QuestReportServerPacket {
                npc_index,
                messages,
            };

            self.send_packet_near(
                &npc.coords,
                PacketAction::Report,
                PacketFamily::Quest,
                packet,
            );
        }
    }
}

fn active_quest_count(quests: &[QuestProgress]) -> usize {
    quests
        .iter()
        .filter(|quest| quest.done_at.is_none())
        .count()
}

fn can_start_quest(quests: &[QuestProgress], quest_id: i32, max_active: usize) -> bool {
    max_active == 0
        || quests.iter().any(|quest| quest.id == quest_id)
        || active_quest_count(quests) < max_active
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::{QuestProgress, active_quest_count, can_start_quest};

    fn active(id: i32) -> QuestProgress {
        QuestProgress {
            id,
            ..Default::default()
        }
    }

    fn completed(id: i32) -> QuestProgress {
        QuestProgress {
            id,
            state: 1,
            done_at: Some(Utc::now().naive_utc()),
            ..Default::default()
        }
    }

    #[test]
    fn counts_only_active_quests() {
        let quests = vec![active(1), active(2), completed(3)];

        assert_eq!(active_quest_count(&quests), 2);
    }

    #[test]
    fn allows_a_new_quest_below_the_cap() {
        let quests = vec![active(1)];

        assert!(can_start_quest(&quests, 2, 2));
    }

    #[test]
    fn blocks_a_new_quest_at_the_cap() {
        let quests = vec![active(1), active(2)];

        assert!(!can_start_quest(&quests, 3, 2));
    }

    #[test]
    fn allows_an_existing_quest_at_the_cap() {
        let quests = vec![active(1), active(2)];

        assert!(can_start_quest(&quests, 2, 2));
    }

    #[test]
    fn zero_means_no_cap() {
        let quests = (0..20).map(active).collect::<Vec<_>>();

        assert!(can_start_quest(&quests, 99, 0));
    }
}
