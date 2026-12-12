use std::cmp;

use crate::{ITEM_DB, SETTINGS};

use super::Character;

impl Character {
    pub fn can_hold(&self, item_id: i32, max_amount: i32) -> i32 {
        let item_db = ITEM_DB.load();
        let item_data = match item_db.items.get(item_id as usize - 1) {
            Some(item_data) => item_data,
            None => return 0,
        };

        let amount = weight_limited_amount(
            self.weight,
            self.max_weight,
            item_data.weight,
            max_amount,
            SETTINGS.load().items.soft_weight_cap,
        );

        let current_amount = self.get_item_amount(item_id);

        let amount = cmp::min(amount, max_amount);
        cmp::min(SETTINGS.load().limits.max_item - current_amount, amount)
    }
}

// The original never stops an item from being picked up because of weight; it
// only blocks attacking and casting while over the limit (max weight + 2).
fn weight_limited_amount(
    weight: i32,
    max_weight: i32,
    item_weight: i32,
    max_amount: i32,
    soft_weight_cap: bool,
) -> i32 {
    if !soft_weight_cap && weight > max_weight {
        return 0;
    }

    let max_items = if soft_weight_cap || item_weight <= 0 {
        max_amount
    } else {
        let remaining_weight = max_weight - weight;
        if remaining_weight <= 0 {
            0
        } else {
            (remaining_weight as f64 / item_weight as f64).floor() as i32
        }
    };

    cmp::min(max_items, max_amount)
}

#[cfg(test)]
mod tests {
    use super::weight_limited_amount;

    #[test]
    fn hard_cap_refuses_items_when_overweight() {
        assert_eq!(weight_limited_amount(101, 100, 1, 10, false), 0);
    }

    #[test]
    fn hard_cap_limits_to_remaining_weight() {
        assert_eq!(weight_limited_amount(90, 100, 3, 10, false), 3);
        assert_eq!(weight_limited_amount(99, 100, 3, 10, false), 0);
        assert_eq!(weight_limited_amount(90, 100, 0, 10, false), 10);
    }

    #[test]
    fn soft_cap_allows_going_overweight() {
        assert_eq!(weight_limited_amount(101, 100, 3, 10, true), 10);
        assert_eq!(weight_limited_amount(90, 100, 3, 10, true), 10);
    }

    #[test]
    fn soft_cap_still_respects_the_requested_amount() {
        assert_eq!(weight_limited_amount(0, 100, 1, 4, true), 4);
        assert_eq!(weight_limited_amount(0, 100, 1, 0, true), 0);
    }
}
