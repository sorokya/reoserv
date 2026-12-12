use std::collections::HashMap;

use eolib::protocol::Coords;

/// Edge length, in map tiles, of a single spatial grid cell.
pub const CELL_SIZE: i32 = 8;

/// Largest query radius required by the exact range predicates in
/// `crate::utils::in_range` / `crate::utils::in_client_range` (15 tiles).
///
/// Querying with this radius always returns a superset of the characters that
/// the exact predicate would accept, so callers can keep using the predicate
/// unchanged.
pub const QUERY_RADIUS: i32 = 15;

/// A uniform grid over map tiles used to narrow range queries down to the
/// characters in nearby cells.
///
/// The grid maps every character to exactly one cell and is a pure index: it
/// never decides whether a character is actually in range. Callers query a
/// square of cells and then apply the exact `in_range` / `in_client_range`
/// predicate to the returned candidates.
#[derive(Debug, Default)]
pub struct SpatialGrid {
    cells: HashMap<(i32, i32), Vec<i32>>,
    player_cells: HashMap<i32, (i32, i32)>,
}

impl SpatialGrid {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cell containing `coords`. Coordinates are non-negative map tiles but
    /// `div_euclid` keeps this correct if that ever changes.
    fn cell_of(coords: &Coords) -> (i32, i32) {
        (
            coords.x.div_euclid(CELL_SIZE),
            coords.y.div_euclid(CELL_SIZE),
        )
    }

    fn remove_from_cell(&mut self, cell: (i32, i32), player_id: i32) {
        let Some(ids) = self.cells.get_mut(&cell) else {
            return;
        };

        if let Some(index) = ids.iter().position(|id| *id == player_id) {
            ids.swap_remove(index);
        }

        if ids.is_empty() {
            self.cells.remove(&cell);
        }
    }

    /// Adds a character to the grid. Re-inserting an existing player moves it.
    pub fn insert(&mut self, player_id: i32, coords: &Coords) {
        if let Some(previous) = self.player_cells.remove(&player_id) {
            self.remove_from_cell(previous, player_id);
        }

        let cell = Self::cell_of(coords);
        self.cells.entry(cell).or_default().push(player_id);
        self.player_cells.insert(player_id, cell);
    }

    /// Removes a character from the grid. No-op if it was not indexed.
    pub fn remove(&mut self, player_id: i32) {
        if let Some(cell) = self.player_cells.remove(&player_id) {
            self.remove_from_cell(cell, player_id);
        }
    }

    /// Moves a character to `coords`. No-op if it was not indexed; callers keep
    /// the grid in sync with `Map.characters`, so an unknown id means the
    /// character is not on the map.
    pub fn move_to(&mut self, player_id: i32, coords: &Coords) {
        let Some(previous) = self.player_cells.get(&player_id).copied() else {
            return;
        };

        let cell = Self::cell_of(coords);
        if previous == cell {
            return;
        }

        self.remove_from_cell(previous, player_id);
        self.cells.entry(cell).or_default().push(player_id);
        self.player_cells.insert(player_id, cell);
    }

    /// Fills `out` with every player id whose cell intersects the square
    /// `[x - radius, x + radius] x [y - radius, y + radius]`.
    ///
    /// The result is a superset of the exact range query: it can contain
    /// characters outside `radius`, but never omits one that is inside.
    pub fn query(&self, center: &Coords, radius: i32, out: &mut Vec<i32>) {
        out.clear();

        if radius < 0 {
            return;
        }

        let min_cell_x = (center.x - radius).div_euclid(CELL_SIZE);
        let max_cell_x = (center.x + radius).div_euclid(CELL_SIZE);
        let min_cell_y = (center.y - radius).div_euclid(CELL_SIZE);
        let max_cell_y = (center.y + radius).div_euclid(CELL_SIZE);

        for cell_x in min_cell_x..=max_cell_x {
            for cell_y in min_cell_y..=max_cell_y {
                if let Some(ids) = self.cells.get(&(cell_x, cell_y)) {
                    out.extend_from_slice(ids);
                }
            }
        }
    }

    /// Checks the grid's internal invariants against an expected
    /// `player id -> coords` mapping. Used by tests to prove the index stays
    /// in sync across random insert/move/remove sequences.
    #[cfg(test)]
    fn assert_consistent(&self, expected: &HashMap<i32, Coords>) {
        assert_eq!(
            self.player_cells.len(),
            expected.len(),
            "player_cells size mismatch"
        );

        let indexed_total: usize = self.cells.values().map(Vec::len).sum();
        assert_eq!(
            indexed_total,
            expected.len(),
            "cell membership size mismatch"
        );

        for (player_id, coords) in expected {
            let cell = self
                .player_cells
                .get(player_id)
                .unwrap_or_else(|| panic!("player {player_id} missing from player_cells"));
            assert_eq!(
                *cell,
                Self::cell_of(coords),
                "player {player_id} in wrong cell"
            );

            let ids = self
                .cells
                .get(cell)
                .unwrap_or_else(|| panic!("cell {cell:?} missing"));
            assert!(
                ids.contains(player_id),
                "player {player_id} missing from its cell"
            );
        }

        for (cell, ids) in &self.cells {
            assert!(!ids.is_empty(), "empty cell {cell:?} should be removed");

            for player_id in ids {
                assert_eq!(
                    self.player_cells.get(player_id),
                    Some(cell),
                    "player {player_id} points at a different cell"
                );
                assert!(
                    expected.contains_key(player_id),
                    "unexpected player {player_id} in grid"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use eolib::rng::Rng;

    use crate::utils::{in_client_range, in_range};

    use super::*;

    fn random_coords(rng: &mut Rng) -> Coords {
        let mut coords = Coords {
            x: rng.rand_range(0..253) as i32,
            y: rng.rand_range(0..253) as i32,
        };

        // Bias towards the map edges, which are the interesting cell borders.
        match rng.rand_range(0..6) {
            0 => coords.x = 0,
            1 => coords.y = 0,
            2 => coords.x = 252,
            3 => coords.y = 252,
            _ => {}
        }

        coords
    }

    fn expected_cell_intersection(
        expected: &HashMap<i32, Coords>,
        center: &Coords,
        radius: i32,
    ) -> HashSet<i32> {
        let min_x = (center.x - radius).div_euclid(CELL_SIZE);
        let max_x = (center.x + radius).div_euclid(CELL_SIZE);
        let min_y = (center.y - radius).div_euclid(CELL_SIZE);
        let max_y = (center.y + radius).div_euclid(CELL_SIZE);

        expected
            .iter()
            .filter_map(|(player_id, coords)| {
                let cell = SpatialGrid::cell_of(coords);
                (cell.0 >= min_x && cell.0 <= max_x && cell.1 >= min_y && cell.1 <= max_y)
                    .then_some(*player_id)
            })
            .collect()
    }

    fn expected_exact(
        expected: &HashMap<i32, Coords>,
        center: &Coords,
        predicate: impl Fn(&Coords, &Coords) -> bool,
    ) -> HashSet<i32> {
        expected
            .iter()
            .filter_map(|(player_id, coords)| predicate(center, coords).then_some(*player_id))
            .collect()
    }

    fn query_set(grid: &SpatialGrid, center: &Coords, radius: i32) -> HashSet<i32> {
        let mut buffer = Vec::new();
        grid.query(center, radius, &mut buffer);
        buffer.into_iter().collect()
    }

    #[test]
    fn matches_brute_force_after_random_operations() {
        let mut rng = Rng::new(0x5eed_1234);
        let mut grid = SpatialGrid::new();
        let mut expected: HashMap<i32, Coords> = HashMap::new();

        for step in 0..1_000 {
            // Insert, move, or remove a random id from a fixed pool.
            let player_id = rng.rand_range(0..400) as i32;

            match rng.rand_range(0..10) {
                0..=4 => {
                    let coords = random_coords(&mut rng);
                    grid.insert(player_id, &coords);
                    expected.insert(player_id, coords);
                }
                5..=7 => {
                    if expected.contains_key(&player_id) {
                        let coords = random_coords(&mut rng);
                        grid.move_to(player_id, &coords);
                        expected.insert(player_id, coords);
                    }
                }
                _ => {
                    grid.remove(player_id);
                    expected.remove(&player_id);
                }
            }

            if step % 5 == 0 {
                grid.assert_consistent(&expected);

                for _ in 0..4 {
                    let center = random_coords(&mut rng);
                    let radius = rng.rand_range(0..QUERY_RADIUS as u32 + 1) as i32;

                    let actual = query_set(&grid, &center, radius);
                    let expected_superset = expected_cell_intersection(&expected, &center, radius);
                    assert_eq!(
                        actual, expected_superset,
                        "step {step}: superset mismatch at {center:?} r={radius}"
                    );

                    let mut buffer = Vec::new();
                    grid.query(&center, QUERY_RADIUS, &mut buffer);

                    // The exact predicate is asymmetric, so check both
                    // orientations; the 15-tile query square is a superset of
                    // either.
                    for reverse in [false, true] {
                        let actual_in_range: HashSet<i32> = buffer
                            .iter()
                            .copied()
                            .filter(|player_id| {
                                let other = &expected[player_id];
                                if reverse {
                                    in_range(other, &center)
                                } else {
                                    in_range(&center, other)
                                }
                            })
                            .collect();
                        let expected_in_range = expected_exact(&expected, &center, |a, b| {
                            if reverse {
                                in_range(b, a)
                            } else {
                                in_range(a, b)
                            }
                        });
                        assert_eq!(
                            actual_in_range, expected_in_range,
                            "step {step}: in_range mismatch at {center:?} reverse={reverse}"
                        );

                        let actual_client_range: HashSet<i32> = buffer
                            .iter()
                            .copied()
                            .filter(|player_id| {
                                let other = &expected[player_id];
                                if reverse {
                                    in_client_range(other, &center)
                                } else {
                                    in_client_range(&center, other)
                                }
                            })
                            .collect();
                        let expected_client_range = expected_exact(&expected, &center, |a, b| {
                            if reverse {
                                in_client_range(b, a)
                            } else {
                                in_client_range(a, b)
                            }
                        });
                        assert_eq!(
                            actual_client_range, expected_client_range,
                            "step {step}: in_client_range mismatch at {center:?} reverse={reverse}"
                        );
                    }
                }
            }
        }

        grid.assert_consistent(&expected);
    }

    #[test]
    fn move_within_same_cell_keeps_membership() {
        let mut grid = SpatialGrid::new();
        let first = Coords { x: 0, y: 0 };
        let second = Coords { x: 7, y: 7 };

        grid.insert(1, &first);
        grid.move_to(1, &second);

        let mut expected = HashMap::new();
        expected.insert(1, second);
        grid.assert_consistent(&expected);

        let mut ids = Vec::new();
        grid.query(&Coords { x: 3, y: 3 }, 0, &mut ids);
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn query_includes_only_cells_intersecting_the_square() {
        let mut grid = SpatialGrid::new();
        grid.insert(1, &Coords { x: 0, y: 0 });
        grid.insert(2, &Coords { x: 8, y: 0 });
        grid.insert(3, &Coords { x: 16, y: 0 });

        let mut ids = Vec::new();
        grid.query(&Coords { x: 0, y: 0 }, 0, &mut ids);
        ids.sort_unstable();
        assert_eq!(ids, vec![1]);

        grid.query(&Coords { x: 8, y: 0 }, 0, &mut ids);
        ids.sort_unstable();
        assert_eq!(ids, vec![2]);

        grid.query(&Coords { x: 12, y: 0 }, 15, &mut ids);
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn radius_fifteen_covers_manhattan_range_everywhere() {
        // Be exhaustive around a cell corner: every coordinate whose exact
        // predicate accepts it must be returned by the superset query.
        let mut grid = SpatialGrid::new();
        let mut expected = HashMap::new();

        for x in 0..24 {
            for y in 0..24 {
                let player_id = x * 100 + y;
                let coords = Coords { x, y };
                grid.insert(player_id, &coords);
                expected.insert(player_id, coords);
            }
        }

        grid.assert_consistent(&expected);

        for cx in 0..24 {
            for cy in 0..24 {
                let center = Coords { x: cx, y: cy };
                let mut ids = Vec::new();
                grid.query(&center, QUERY_RADIUS, &mut ids);

                for reverse in [false, true] {
                    let actual_in_range: HashSet<i32> = ids
                        .iter()
                        .copied()
                        .filter(|player_id| {
                            let other = &expected[player_id];
                            if reverse {
                                in_range(other, &center)
                            } else {
                                in_range(&center, other)
                            }
                        })
                        .collect();
                    let expected_in_range = expected_exact(&expected, &center, |a, b| {
                        if reverse {
                            in_range(b, a)
                        } else {
                            in_range(a, b)
                        }
                    });
                    assert_eq!(
                        actual_in_range, expected_in_range,
                        "in_range mismatch at {center:?} reverse={reverse}"
                    );

                    let actual_client_range: HashSet<i32> = ids
                        .iter()
                        .copied()
                        .filter(|player_id| {
                            let other = &expected[player_id];
                            if reverse {
                                in_client_range(other, &center)
                            } else {
                                in_client_range(&center, other)
                            }
                        })
                        .collect();
                    let expected_client_range = expected_exact(&expected, &center, |a, b| {
                        if reverse {
                            in_client_range(b, a)
                        } else {
                            in_client_range(a, b)
                        }
                    });
                    assert_eq!(
                        actual_client_range, expected_client_range,
                        "in_client_range mismatch at {center:?} reverse={reverse}"
                    );
                }
            }
        }
    }
}
