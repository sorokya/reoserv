/// A per-player spending budget refilled by a once-a-second counter, as the
/// original's talk, global and drop budgets are (Packets.cpp Game_Tick ->
/// Players::Player_RegenHpTp).
///
/// The counters live in the player actor, so spending never needs a
/// round-trip to the map or world actor.
#[derive(Debug)]
pub struct TickBudget {
    remaining: i32,
    ticks: i32,
}

impl TickBudget {
    /// A full budget.
    pub fn new(budget: i32) -> Self {
        Self {
            remaining: budget,
            ticks: 0,
        }
    }

    /// Called once a second: refills to `budget` once `window` seconds have passed.
    pub fn tick(&mut self, budget: i32, window: i32) {
        self.ticks += 1;
        if self.ticks >= window {
            self.remaining = budget;
            self.ticks = 0;
        }
    }

    /// Spends one unit; a `budget` of 0 or less means no limit.
    pub fn try_spend(&mut self, budget: i32) -> bool {
        if budget <= 0 {
            return true;
        }

        if self.remaining > 0 {
            self.remaining -= 1;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TickBudget;

    #[test]
    fn spends_until_empty() {
        let mut budget = TickBudget::new(2);
        assert!(budget.try_spend(2));
        assert!(budget.try_spend(2));
        assert!(!budget.try_spend(2));
    }

    #[test]
    fn refills_once_the_window_has_passed() {
        let mut budget = TickBudget::new(1);
        assert!(budget.try_spend(1));

        for _ in 0..60 {
            budget.tick(1, 61);
        }
        assert!(!budget.try_spend(1));

        budget.tick(1, 61);
        assert!(budget.try_spend(1));
        assert!(!budget.try_spend(1));
    }

    #[test]
    fn zero_budget_is_unlimited() {
        let mut budget = TickBudget::new(0);
        for _ in 0..100 {
            assert!(budget.try_spend(0));
        }
    }
}
