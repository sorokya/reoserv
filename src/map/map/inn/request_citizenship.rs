use eolib::protocol::{
    net::{PacketAction, PacketFamily, server::CitizenReplyServerPacket},
    r#pub::{NpcType, server::InnQuestionRecord},
};

use crate::{INN_DB, NPC_DB};

use super::super::Map;

fn answers_match(answer: &str, expected: &str) -> bool {
    answer.eq_ignore_ascii_case(expected)
}

fn count_wrong_answers(answers: &[String; 3], questions: &[InnQuestionRecord; 3]) -> i32 {
    answers
        .iter()
        .zip(questions.iter())
        .filter(|(answer, question)| !answers_match(answer, &question.answer))
        .count() as i32
}

impl Map {
    pub fn request_citizenship(&mut self, player_id: i32, npc_index: i32, answers: [String; 3]) {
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

        if npc_data.r#type != NpcType::Inn {
            return;
        }

        let inn_db = INN_DB.load();
        let inn_data = match inn_db
            .inns
            .iter()
            .find(|inn| inn.behavior_id == npc_data.behavior_id)
        {
            Some(inn_data) => inn_data,
            None => return,
        };

        let questions_wrong = count_wrong_answers(&answers, &inn_data.questions);

        if questions_wrong == 0 {
            character.home = inn_data.name.clone();
        }

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Reply,
                PacketFamily::Citizen,
                &CitizenReplyServerPacket { questions_wrong },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(answer: &str) -> InnQuestionRecord {
        InnQuestionRecord {
            question: String::new(),
            answer: answer.to_string(),
        }
    }

    #[test]
    fn answers_are_compared_case_insensitively() {
        let questions = [question("dan"), question("120"), question("Aeven")];
        let answers = ["DAN".to_string(), "120".to_string(), "aeven".to_string()];

        assert_eq!(count_wrong_answers(&answers, &questions), 0);
    }

    #[test]
    fn wrong_answers_are_counted() {
        let questions = [question("dan"), question("120"), question("Aeven")];
        let answers = ["Dan".to_string(), "121".to_string(), "aeven".to_string()];

        assert_eq!(count_wrong_answers(&answers, &questions), 1);
    }
}
