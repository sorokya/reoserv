use std::{cmp, fs::File, io::Read};

use bytes::Bytes;
use eolib::{
    data::EoReader,
    protocol::r#pub::server::{InnFile, InnQuestionRecord, InnRecord},
};
use glob::glob;
use serde_json::Value;

use crate::SETTINGS;

use super::save_pub_file;

#[derive(Debug, Default)]
pub struct InnDb {
    pub inns: Vec<InnRecord>,
    // The original stores the alternate spawn level in the EID; eolib only
    // exposes it as a boolean, so keep the level alongside each record.
    alternate_spawn_levels: Vec<i32>,
}

impl InnDb {
    pub fn find_inn(&self, name: &str) -> Option<(&InnRecord, i32)> {
        self.inns
            .iter()
            .enumerate()
            .find(|(_, inn)| inn.name == name)
            .map(|(index, inn)| {
                (
                    inn,
                    self.alternate_spawn_levels.get(index).copied().unwrap_or(0),
                )
            })
    }

    // A character without a home inn falls back to the default inn, as the
    // original does when home_id is 0.
    pub fn find_inn_or_default(&self, home: &str, default_home: &str) -> Option<(&InnRecord, i32)> {
        self.find_inn(home).or_else(|| self.find_inn(default_home))
    }
}

pub fn load_inn_file() -> Result<InnDb, Box<dyn std::error::Error>> {
    if SETTINGS.load().server.generate_pub {
        load_json()
    } else {
        load_pub()
    }
}

fn load_json() -> Result<InnDb, Box<dyn std::error::Error>> {
    let mut inn_db = InnDb::default();

    for entry in glob("data/pub/inns/*.json")? {
        let path = entry?;
        let mut file = File::open(path)?;
        let mut json = String::new();
        file.read_to_string(&mut json)?;

        let v: Value = serde_json::from_str(&json)?;

        let questions = v["questions"].as_array().unwrap();
        let questions = questions
            .iter()
            .map(|v| InnQuestionRecord {
                question: v["question"].as_str().unwrap_or_default().to_string(),
                answer: v["answer"].as_str().unwrap_or_default().to_string(),
            })
            .collect::<Vec<_>>();

        let alternate_spawn_level = v["alternate_spawn_level"]
            .as_u64()
            .map(|level| level as i32)
            .unwrap_or_else(|| {
                if v["alternate_spawn_enabled"].as_bool().unwrap_or(false) {
                    1
                } else {
                    0
                }
            });

        inn_db.inns.push(InnRecord {
            behavior_id: v["behavior_id"].as_u64().unwrap_or(0) as i32,
            name: v["name"].as_str().unwrap_or_default().to_string(),
            spawn_map: v["spawn_map"].as_u64().unwrap_or(0) as i32,
            spawn_x: v["spawn_x"].as_u64().unwrap_or(0) as i32,
            spawn_y: v["spawn_y"].as_u64().unwrap_or(0) as i32,
            sleep_map: v["sleep_map"].as_u64().unwrap_or(0) as i32,
            sleep_x: v["sleep_x"].as_u64().unwrap_or(0) as i32,
            sleep_y: v["sleep_y"].as_u64().unwrap_or(0) as i32,
            alternate_spawn_enabled: alternate_spawn_level > 0,
            alternate_spawn_map: v["alternate_spawn_map"].as_u64().unwrap_or(0) as i32,
            alternate_spawn_x: v["alternate_spawn_x"].as_u64().unwrap_or(0) as i32,
            alternate_spawn_y: v["alternate_spawn_y"].as_u64().unwrap_or(0) as i32,
            questions: questions.try_into().unwrap(),
        });
        inn_db.alternate_spawn_levels.push(alternate_spawn_level);
    }

    save_pub_file(
        &InnFile {
            inns: inn_db.inns.clone(),
        },
        "data/pub/din001.eid",
    )?;

    Ok(inn_db)
}

fn load_pub() -> Result<InnDb, Box<dyn std::error::Error>> {
    if let Ok(mut file) = File::open("data/pub/serv_inns.epf") {
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;

        let bytes = Bytes::from(buf);
        let reader = EoReader::new(bytes);
        if reader.get_fixed_string(3) != "EID" {
            return Err("Invalid file".into());
        }

        reader.get_short();
        reader.get_short();

        let mut inn_db = InnDb::default();

        let num_records = reader.get_short();

        inn_db.inns = Vec::with_capacity(num_records as usize);
        inn_db.alternate_spawn_levels = Vec::with_capacity(num_records as usize);

        reader.get_char();

        for _ in 0..num_records {
            let mut record = InnRecord {
                behavior_id: reader.get_short(),
                ..Default::default()
            };

            let name_length = reader.get_char();
            record.name = reader.get_fixed_string(name_length as usize);

            // sleep cost
            reader.get_three();

            record.sleep_map = reader.get_short();
            record.sleep_x = reader.get_char();
            record.sleep_y = reader.get_char();
            record.spawn_map = reader.get_short();
            record.spawn_x = reader.get_char();
            record.spawn_y = reader.get_char();
            let alternate_spawn_level = reader.get_short();
            record.alternate_spawn_enabled = alternate_spawn_level > 0;
            record.alternate_spawn_map = reader.get_short();
            record.alternate_spawn_x = reader.get_char();
            record.alternate_spawn_y = reader.get_char();

            let num_questions = reader.get_char();
            for question_record in record
                .questions
                .iter_mut()
                .take(cmp::min(num_questions as usize, 3))
            {
                let question_length = reader.get_char();
                let question = reader.get_fixed_string(question_length as usize);
                let answer_length = reader.get_char();
                let answer = reader.get_fixed_string(answer_length as usize);
                *question_record = InnQuestionRecord { question, answer };
            }
            inn_db.inns.push(record);
            inn_db.alternate_spawn_levels.push(alternate_spawn_level);
        }

        return Ok(inn_db);
    }

    if let Ok(mut file) = File::open("data/pub/din001.eid") {
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;

        let bytes = Bytes::from(buf);
        let reader = EoReader::new(bytes);
        return load_eid(&reader);
    }

    Ok(InnDb::default())
}

fn load_eid(reader: &EoReader) -> Result<InnDb, Box<dyn std::error::Error>> {
    if reader.get_fixed_string(3) != "EID" {
        return Err("Invalid file".into());
    }

    let mut inn_db = InnDb::default();

    while reader.remaining() > 0 {
        let behavior_id = reader.get_short();
        let name_length = reader.get_char();
        let name = reader.get_fixed_string(name_length as usize);
        let spawn_map = reader.get_short();
        let spawn_x = reader.get_char();
        let spawn_y = reader.get_char();
        let sleep_map = reader.get_short();
        let sleep_x = reader.get_char();
        let sleep_y = reader.get_char();
        let alternate_spawn_level = reader.get_char();
        let alternate_spawn_map = reader.get_short();
        let alternate_spawn_x = reader.get_char();
        let alternate_spawn_y = reader.get_char();

        let mut questions: [InnQuestionRecord; 3] =
            std::array::from_fn(|_| InnQuestionRecord::default());
        for question_record in questions.iter_mut() {
            let question_length = reader.get_char();
            let question = reader.get_fixed_string(question_length as usize);
            let answer_length = reader.get_char();
            let answer = reader.get_fixed_string(answer_length as usize);
            *question_record = InnQuestionRecord { question, answer };
        }

        inn_db.inns.push(InnRecord {
            behavior_id,
            name,
            spawn_map,
            spawn_x,
            spawn_y,
            sleep_map,
            sleep_x,
            sleep_y,
            alternate_spawn_enabled: alternate_spawn_level > 0,
            alternate_spawn_map,
            alternate_spawn_x,
            alternate_spawn_y,
            questions,
        });
        inn_db.alternate_spawn_levels.push(alternate_spawn_level);
    }

    Ok(inn_db)
}

#[cfg(test)]
mod tests {
    use super::InnDb;
    use eolib::protocol::r#pub::server::InnRecord;

    fn inn(name: &str) -> InnRecord {
        InnRecord {
            name: name.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn a_missing_home_falls_back_to_the_default_inn() {
        let db = InnDb {
            inns: vec![inn("Wanderer"), inn("Aeven")],
            alternate_spawn_levels: vec![0, 0],
        };

        assert_eq!(
            db.find_inn_or_default("Aeven", "Wanderer")
                .map(|(inn, _)| inn.name.as_str()),
            Some("Aeven")
        );
        assert_eq!(
            db.find_inn_or_default("", "Wanderer")
                .map(|(inn, _)| inn.name.as_str()),
            Some("Wanderer")
        );
        assert!(db.find_inn_or_default("", "missing").is_none());
    }
}
