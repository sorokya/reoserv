use eolib::protocol::Coords;

pub fn get_distance(a: &Coords, b: &Coords) -> i32 {
    let dx = (a.x as f64 - b.x as f64).abs();
    let dy = (a.y as f64 - b.y as f64).abs();

    (dx + dy) as i32
}

fn is_lower_right(from: &Coords, to: &Coords) -> bool {
    to.x > from.x && to.y > from.y
}

// Server_InViewRange: 15 steps to the lower right, 12 any other way.
pub fn in_range(observer: &Coords, other: &Coords) -> bool {
    let distance = get_distance(observer, other);

    if is_lower_right(observer, other) {
        distance <= 15
    } else {
        distance <= 12
    }
}

pub fn in_client_range(observer: &Coords, other: &Coords) -> bool {
    in_range(observer, other)
}

// Server_InViewRing: the outer edge of the view, 14 or 15 steps to the lower
// right and 11 or 12 any other way.
pub fn in_view_ring(observer: &Coords, other: &Coords) -> bool {
    let distance = get_distance(observer, other);

    if is_lower_right(observer, other) {
        distance <= 15 && distance > 13
    } else {
        distance <= 12 && distance > 10
    }
}

// Server_InItemViewRing: the outer edge for ground items, 12 or 13 steps.
pub fn in_item_view_ring(observer: &Coords, other: &Coords) -> bool {
    let distance = get_distance(observer, other);

    distance <= 13 && distance > 11
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coords(x: i32, y: i32) -> Coords {
        Coords { x, y }
    }

    #[test]
    fn view_range_is_twelve_or_fifteen() {
        let observer = coords(10, 10);

        // any other direction: 12
        assert!(in_range(&observer, &coords(22, 10)));
        assert!(!in_range(&observer, &coords(23, 10)));
        assert!(in_range(&observer, &coords(10, 22)));
        assert!(!in_range(&observer, &coords(10, 23)));

        // lower right: 15
        assert!(in_range(&observer, &coords(18, 17)));
        assert!(!in_range(&observer, &coords(19, 17)));
    }

    #[test]
    fn view_ring_is_the_outer_two_tiles() {
        let observer = coords(10, 10);

        // any other direction: 11 or 12
        assert!(!in_view_ring(&observer, &coords(20, 10)));
        assert!(in_view_ring(&observer, &coords(21, 10)));
        assert!(in_view_ring(&observer, &coords(22, 10)));
        assert!(!in_view_ring(&observer, &coords(23, 10)));

        // lower right: 14 or 15
        assert!(!in_view_ring(&observer, &coords(17, 16)));
        assert!(in_view_ring(&observer, &coords(18, 16)));
        assert!(in_view_ring(&observer, &coords(18, 17)));
        assert!(!in_view_ring(&observer, &coords(19, 17)));
    }

    #[test]
    fn item_view_ring_is_twelve_or_thirteen() {
        let observer = coords(10, 10);

        assert!(!in_item_view_ring(&observer, &coords(10, 21)));
        assert!(in_item_view_ring(&observer, &coords(10, 22)));
        assert!(in_item_view_ring(&observer, &coords(10, 23)));
        assert!(!in_item_view_ring(&observer, &coords(10, 24)));
    }
}
