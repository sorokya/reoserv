use std::cmp;

use eolib::protocol::net::Item;

use crate::SETTINGS;

use super::Character;

impl Character {
    pub fn add_bank_item(&mut self, item_id: i32, amount: i32) {
        let cap = SETTINGS.load().bank.max_item_amount;
        let existing_item = self.bank.iter_mut().find(|item| item.id == item_id);

        if let Some(existing_item) = existing_item {
            existing_item.amount = capped_stack_amount(existing_item.amount, amount, cap);
        } else {
            self.bank.push(Item {
                id: item_id,
                amount: capped_stack_amount(0, amount, cap),
            });
        }
    }
}

fn capped_stack_amount(current: i32, amount: i32, cap: i32) -> i32 {
    cmp::min(current.saturating_add(amount), cap)
}

#[cfg(test)]
mod tests {
    use super::capped_stack_amount;

    #[test]
    fn locker_stack_is_capped() {
        assert_eq!(capped_stack_amount(0, 200, 120), 120);
        assert_eq!(capped_stack_amount(110, 20, 120), 120);
        assert_eq!(capped_stack_amount(10, 20, 120), 30);
    }
}
