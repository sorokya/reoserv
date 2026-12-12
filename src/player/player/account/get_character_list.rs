use eolib::protocol::{
    AdminLevel, Gender,
    net::server::{CharacterSelectionListEntry, EquipmentCharacterSelect},
};

use crate::{
    ITEM_DB,
    db::{DbHandle, insert_params},
};

pub async fn get_character_list(
    db: &DbHandle,
    account_id: i32,
    limit: usize,
) -> Result<Vec<CharacterSelectionListEntry>, Box<dyn std::error::Error + Send + Sync>> {
    let characters = db
        .query_map(
            &insert_params(
                include_str!("../../../sql/get_character_list.sql"),
                &[("account_id", &account_id), ("limit", &limit)],
            ),
            |row| {
                let item_db = ITEM_DB.load();
                let boots = row.get_int(8).unwrap();
                let armor = row.get_int(9).unwrap();
                let hat = row.get_int(10).unwrap();
                let shield = row.get_int(11).unwrap();
                let weapon = row.get_int(12).unwrap();

                CharacterSelectionListEntry {
                    id: row.get_int(0).unwrap(),
                    name: row.get_string(1).unwrap(),
                    level: row.get_int(2).unwrap(),
                    gender: Gender::from(row.get_int(3).unwrap()),
                    hair_style: row.get_int(4).unwrap(),
                    hair_color: row.get_int(5).unwrap(),
                    skin: row.get_int(6).unwrap(),
                    admin: AdminLevel::from(row.get_int(7).unwrap()),
                    equipment: EquipmentCharacterSelect {
                        boots: match boots {
                            0 => 0,
                            _ => match item_db.items.get(boots as usize - 1) {
                                Some(item) => item.spec1,
                                None => 0,
                            },
                        },
                        armor: match armor {
                            0 => 0,
                            _ => match item_db.items.get(armor as usize - 1) {
                                Some(item) => item.spec1,
                                None => 0,
                            },
                        },
                        hat: match hat {
                            0 => 0,
                            _ => match item_db.items.get(hat as usize - 1) {
                                Some(item) => item.spec1,
                                None => 0,
                            },
                        },
                        shield: match shield {
                            0 => 0,
                            _ => match item_db.items.get(shield as usize - 1) {
                                Some(item) => item.spec1,
                                None => 0,
                            },
                        },
                        weapon: match weapon {
                            0 => 0,
                            _ => match item_db.items.get(weapon as usize - 1) {
                                Some(item) => item.spec1,
                                None => 0,
                            },
                        },
                    },
                }
            },
        )
        .await?;

    Ok(order_character_list(characters, limit))
}

/// The original shows the highest-level characters, oldest row first on a
/// level tie (`ORDER BY level DESC LIMIT 3` with no explicit tie-break). The
/// limit is the configured character allowance (3 by default).
pub(crate) fn order_character_list(
    mut characters: Vec<CharacterSelectionListEntry>,
    limit: usize,
) -> Vec<CharacterSelectionListEntry> {
    characters.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| a.id.cmp(&b.id)));
    characters.truncate(limit);
    characters
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: i32, level: i32) -> CharacterSelectionListEntry {
        CharacterSelectionListEntry {
            id,
            level,
            ..Default::default()
        }
    }

    #[test]
    fn character_list_is_ordered_by_level_descending() {
        let ordered = order_character_list(vec![entry(1, 5), entry(2, 20), entry(3, 12)], 3);
        assert_eq!(
            ordered.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
    }

    #[test]
    fn character_list_ties_break_by_id_and_stop_at_the_limit() {
        let ordered = order_character_list(
            vec![
                entry(9, 10),
                entry(2, 10),
                entry(7, 10),
                entry(1, 10),
                entry(3, 30),
            ],
            3,
        );
        assert_eq!(
            ordered.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            vec![3, 1, 2]
        );

        // a server that raises max_characters sees its extra characters
        let ordered = order_character_list(
            vec![
                entry(9, 10),
                entry(2, 10),
                entry(7, 10),
                entry(1, 10),
                entry(3, 30),
            ],
            5,
        );
        assert_eq!(
            ordered.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            vec![3, 1, 2, 7, 9]
        );
    }
}
