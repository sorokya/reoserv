#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum PartyRequest {
    None,
    Invite(i32),
    Join(i32),
}
