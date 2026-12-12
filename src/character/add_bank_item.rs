use std::cmp;

use eolib::protocol::net::Item;

use crate::SETTINGS;

use super::Character;

impl Character {
    pub fn add_bank_item(&mut self, item_id: i32, amount: i32) {
        let settings = SETTINGS.load();
        let cap = settings.bank.max_item_amount;
        let cap_new_stack = settings.bank.cap_new_stack;
        let existing_item = self.bank.iter_mut().find(|item| item.id == item_id);

        if let Some(existing_item) = existing_item {
            existing_item.amount = capped_stack_amount(existing_item.amount, amount, cap);
        } else {
            self.bank.push(Item {
                id: item_id,
                amount: new_stack_amount(amount, cap, cap_new_stack),
            });
        }
    }
}

fn capped_stack_amount(current: i32, amount: i32, cap: i32) -> i32 {
    let total = current.saturating_add(amount);

    if cap <= 0 {
        total
    } else {
        cmp::min(total, cap)
    }
}

// The original inserts a new stack with the full deposit (only the deposit
// limit applies); cap_new_stack restores reoserv's previous behaviour.
fn new_stack_amount(amount: i32, cap: i32, cap_new_stack: bool) -> i32 {
    if cap_new_stack {
        capped_stack_amount(0, amount, cap)
    } else {
        amount
    }
}

#[cfg(test)]
mod tests {
    use super::{capped_stack_amount, new_stack_amount};

    #[test]
    fn existing_locker_stack_is_capped() {
        assert_eq!(capped_stack_amount(0, 200, 120), 120);
        assert_eq!(capped_stack_amount(110, 20, 120), 120);
        assert_eq!(capped_stack_amount(10, 20, 120), 30);
    }

    #[test]
    fn a_zero_cap_means_no_limit() {
        assert_eq!(capped_stack_amount(110, 200, 0), 310);
        assert_eq!(new_stack_amount(200, 0, true), 200);
    }

    #[test]
    fn new_stacks_are_only_capped_when_configured() {
        assert_eq!(new_stack_amount(200, 120, false), 200);
        assert_eq!(new_stack_amount(200, 120, true), 120);
        assert_eq!(new_stack_amount(10, 120, true), 10);
    }
}
