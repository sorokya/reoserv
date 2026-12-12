use eolib::{data::CHAR_MAX, protocol::Coords};

use super::get_distance;

/// Maximum number of characters that fit in the one-byte EO char count
/// prefixed to `NearbyInfo.characters`.
///
/// `CHAR_MAX` is 253, but EO's number encoding reserves 253 as the first byte
/// of a multi-byte number, so the largest single-byte value is 252.
pub const MAX_NEARBY_CHARACTERS: usize = CHAR_MAX as usize - 1;

/// Maximum number of NPCs that fit in the one-byte EO char count prefixed to
/// `NpcAgreeServerPacket.npcs`.
///
/// `CHAR_MAX` is 253, but EO's number encoding reserves 253 as the first byte
/// of a multi-byte number, so the largest single-byte value is 252.
pub const MAX_NEARBY_NPCS: usize = CHAR_MAX as usize - 1;

/// Returns at most `limit` entries, keeping the ones nearest to
/// `viewer_coords`. Entries for which `is_viewer` returns true are kept ahead
/// of all other entries. If the list already fits, its order is left untouched.
pub fn take_nearest<T>(
    viewer_coords: &Coords,
    mut entries: Vec<T>,
    limit: usize,
    coords: impl Fn(&T) -> Coords,
    is_viewer: impl Fn(&T) -> bool,
) -> Vec<T> {
    if entries.len() <= limit {
        return entries;
    }

    entries.sort_by_key(|entry| {
        (
            !is_viewer(entry),
            get_distance(viewer_coords, &coords(entry)),
        )
    });
    entries.truncate(limit);
    entries
}

#[cfg(test)]
mod tests {
    use eolib::protocol::Coords;

    use super::{MAX_NEARBY_CHARACTERS, take_nearest};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Entity {
        id: i32,
        coords: Coords,
    }

    fn entity(id: i32, x: i32, y: i32) -> Entity {
        Entity {
            id,
            coords: Coords { x, y },
        }
    }

    #[test]
    fn keeps_viewer_and_nearest_entries_when_over_limit() {
        let viewer_coords = Coords { x: 10, y: 10 };
        let entries = vec![
            entity(1, 100, 100),
            entity(2, 20, 20),
            entity(0, 10, 10),
            entity(3, 11, 10),
            entity(4, 10, 11),
        ];

        let result = take_nearest(
            &viewer_coords,
            entries,
            3,
            |entity| entity.coords,
            |entity| entity.id == 0,
        );

        assert_eq!(result.len(), 3);
        assert_eq!(result[0].id, 0);
        assert_eq!(result[1].id, 3);
        assert_eq!(result[2].id, 4);
    }

    #[test]
    fn respects_the_character_count_limit() {
        let viewer_coords = Coords { x: 0, y: 0 };
        let entries = (0..=MAX_NEARBY_CHARACTERS)
            .map(|id| entity(id as i32, id as i32, 0))
            .collect();

        let result = take_nearest(
            &viewer_coords,
            entries,
            MAX_NEARBY_CHARACTERS,
            |entity| entity.coords,
            |entity| entity.id == 0,
        );

        assert_eq!(result.len(), MAX_NEARBY_CHARACTERS);
        assert_eq!(result.first().unwrap().id, 0);
    }

    #[test]
    fn leaves_order_untouched_when_under_limit() {
        let viewer_coords = Coords { x: 0, y: 0 };
        let entries = vec![entity(1, 30, 30), entity(2, 1, 0), entity(3, 10, 10)];

        let result = take_nearest(
            &viewer_coords,
            entries.clone(),
            5,
            |entity| entity.coords,
            |entity| entity.id == 0,
        );

        assert_eq!(result, entries);
    }
}
