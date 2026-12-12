mod buy_item;
mod craft_item;
mod open_shop;
mod sell_item;

/// Total shop price for `amount` units at `unit_price`.
///
/// Returns `None` when the total does not fit in an `i32`, matching the
/// original server's refusal to trade amounts it could not represent.
fn calculate_shop_price(unit_price: i32, amount: i32) -> Option<i32> {
    i64::from(unit_price)
        .checked_mul(i64::from(amount))
        .filter(|total| *total <= i64::from(i32::MAX))
        .map(|total| total as i32)
}

/// True when `amount` exceeds the configured per-transaction cap.
///
/// A cap of `0` (or less) disables the limit.
fn exceeds_shop_transaction_limit(amount: i32, limit: i32) -> bool {
    limit > 0 && amount > limit
}

#[cfg(test)]
mod tests {
    use super::{calculate_shop_price, exceeds_shop_transaction_limit};

    #[test]
    fn calculates_a_shop_price() {
        assert_eq!(calculate_shop_price(25, 4), Some(100));
        assert_eq!(calculate_shop_price(0, 4), Some(0));
    }

    #[test]
    fn refuses_a_price_that_overflows_an_i32() {
        assert_eq!(calculate_shop_price(i32::MAX, 2), None);
        assert_eq!(calculate_shop_price(i32::MAX / 2 + 1, 2), None);
        assert_eq!(calculate_shop_price(i32::MAX / 2, 2), Some(i32::MAX - 1));
    }

    #[test]
    fn shop_transaction_limit_uses_the_configured_cap() {
        assert!(exceeds_shop_transaction_limit(101, 100));
        assert!(!exceeds_shop_transaction_limit(100, 100));
        assert!(!exceeds_shop_transaction_limit(i32::MAX, 0));
    }
}
