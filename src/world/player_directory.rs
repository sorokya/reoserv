use std::collections::HashMap;

use eolib::protocol::{AdminLevel, net::server::CharacterIcon};

use crate::{
    character::Character,
    player::{ClientState, PartyRequest, PlayerHandle},
};

/// Snapshot of the character fields the world actor needs to answer commands without
/// round-tripping to the map/player actors.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerProfile {
    /// Database id of the character (not the connection/player id).
    pub id: i32,
    pub name: String,
    pub admin_level: AdminLevel,
    pub level: i32,
    pub class: i32,
    pub title: Option<String>,
    pub guild_tag: Option<String>,
    pub map_id: i32,
    pub hp: i32,
    pub max_hp: i32,
    /// Whether the character is hidden from other players (the original's `hide_online`).
    pub hidden: bool,
}

impl PlayerProfile {
    pub fn from_character(character: &Character, map_id: i32) -> Self {
        Self {
            id: character.id,
            name: character.name.clone(),
            admin_level: character.admin_level,
            level: character.level,
            class: character.class,
            title: character.title.clone(),
            guild_tag: character.guild_tag.clone(),
            map_id,
            hp: character.hp,
            max_hp: character.max_hp,
            hidden: character.hidden,
        }
    }

    /// Returns true when the player's admin level is at least `level`.
    ///
    /// This is the same numeric comparison the old character-based checks used
    /// (`i32::from(admin_level) >= i32::from(level)`).
    pub fn has_admin_level_at_least(&self, level: AdminLevel) -> bool {
        i32::from(self.admin_level) >= i32::from(level)
    }

    pub fn get_hp_percentage(&self) -> i32 {
        if self.max_hp == 0 {
            return 0;
        }

        let percent = (self.hp as f32 / self.max_hp as f32) * 100.0;
        percent.floor() as i32
    }

    pub fn get_icon(&self, in_party: bool) -> CharacterIcon {
        match self.admin_level {
            AdminLevel::Guardian | AdminLevel::GameMaster => {
                if in_party {
                    CharacterIcon::GmParty
                } else {
                    CharacterIcon::Gm
                }
            }
            AdminLevel::HighGameMaster => {
                if in_party {
                    CharacterIcon::HgmParty
                } else {
                    CharacterIcon::Hgm
                }
            }
            _ => {
                if in_party {
                    CharacterIcon::Party
                } else {
                    CharacterIcon::Player
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayerEntry {
    pub handle: PlayerHandle,
    pub state: ClientState,
    pub profile: Option<PlayerProfile>,
    pub party_request: PartyRequest,
    pub hdid: String,
}

/// World-owned index of online players and their character profiles.
///
/// All reads used while handling a world command are synchronous; the data is kept up to date
/// by fire-and-forget events from the player and map actors.
#[derive(Debug, Default)]
pub struct PlayerDirectory {
    players: HashMap<i32, PlayerEntry>,
    characters: HashMap<String, i32>,
}

impl PlayerDirectory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, player_id: i32, handle: PlayerHandle) {
        self.players.insert(
            player_id,
            PlayerEntry {
                handle,
                state: ClientState::Uninitialized,
                profile: None,
                party_request: PartyRequest::None,
                hdid: String::new(),
            },
        );
    }

    /// Removes the player entry and any character name mappings that point at it.
    pub fn remove(&mut self, player_id: i32) -> Option<PlayerEntry> {
        let entry = self.players.remove(&player_id);
        self.characters.retain(|_, id| *id != player_id);
        entry
    }

    pub fn contains_key(&self, player_id: &i32) -> bool {
        self.players.contains_key(player_id)
    }

    pub fn get(&self, player_id: &i32) -> Option<&PlayerEntry> {
        self.players.get(player_id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&i32, &PlayerEntry)> {
        self.players.iter()
    }

    pub fn values(&self) -> impl Iterator<Item = &PlayerEntry> {
        self.players.values()
    }

    pub fn len(&self) -> usize {
        self.players.len()
    }

    pub fn add_character(&mut self, player_id: i32, name: String, hdid: String) {
        if let Some(entry) = self.players.get_mut(&player_id) {
            entry.hdid = hdid;
        }
        self.characters.insert(name, player_id);
    }

    pub fn remove_character(&mut self, name: &str) {
        self.characters.remove(name);
    }

    pub fn character_count(&self) -> usize {
        self.characters.len()
    }

    pub fn has_character(&self, name: &str) -> bool {
        self.characters.contains_key(name)
    }

    pub fn player_id_by_name(&self, name: &str) -> Option<i32> {
        self.characters.get(name).copied()
    }

    pub fn handle_by_name(&self, name: &str) -> Option<PlayerHandle> {
        self.characters
            .get(name)
            .and_then(|player_id| self.players.get(player_id))
            .map(|entry| entry.handle.clone())
    }

    pub fn hdid_by_name(&self, name: &str) -> String {
        self.characters
            .get(name)
            .and_then(|player_id| self.players.get(player_id))
            .map(|entry| entry.hdid.clone())
            .unwrap_or_default()
    }

    pub fn set_state(&mut self, player_id: i32, state: ClientState) {
        if let Some(entry) = self.players.get_mut(&player_id) {
            entry.state = state;
        }
    }

    pub fn set_party_request(&mut self, player_id: i32, request: PartyRequest) {
        if let Some(entry) = self.players.get_mut(&player_id) {
            entry.party_request = request;
        }
    }

    pub fn set_profile(&mut self, player_id: i32, profile: PlayerProfile) {
        let old_name = self
            .players
            .get(&player_id)
            .and_then(|entry| entry.profile.as_ref())
            .map(|old_profile| old_profile.name.clone());

        if old_name.as_deref() != Some(profile.name.as_str()) {
            let stale_names = self
                .characters
                .iter()
                .filter(|(_, id)| **id == player_id)
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>();

            for stale_name in stale_names {
                self.characters.remove(&stale_name);
            }

            self.characters.insert(profile.name.clone(), player_id);
        }

        if let Some(entry) = self.players.get_mut(&player_id) {
            entry.profile = Some(profile);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(id: i32, name: &str, hp: i32) -> Character {
        Character {
            id,
            name: name.to_string(),
            hp,
            max_hp: 100,
            ..Default::default()
        }
    }

    #[test]
    fn insert_update_and_remove() {
        let mut directory = PlayerDirectory::new();
        directory.add_character(7, "PlayerOne".to_string(), String::new());
        directory.insert(7, PlayerHandle::test_handle());

        assert!(directory.contains_key(&7));
        assert_eq!(directory.len(), 1);
        assert_eq!(directory.player_id_by_name("PlayerOne"), Some(7));
        assert!(directory.handle_by_name("PlayerOne").is_some());

        directory.set_state(7, ClientState::InGame);
        assert_eq!(directory.get(&7).unwrap().state, ClientState::InGame);

        directory.set_party_request(7, PartyRequest::Invite(9));
        assert_eq!(
            directory.get(&7).unwrap().party_request,
            PartyRequest::Invite(9)
        );

        directory.remove(7);
        assert!(!directory.contains_key(&7));
        assert_eq!(directory.len(), 0);
        assert_eq!(directory.player_id_by_name("PlayerOne"), None);
    }

    #[test]
    fn profile_update_reindexes_renamed_character() {
        let mut directory = PlayerDirectory::new();
        directory.add_character(1, "alice".to_string(), String::new());
        directory.insert(1, PlayerHandle::test_handle());

        directory.set_profile(
            1,
            PlayerProfile::from_character(&character(42, "alice", 80), 5),
        );

        let profile = directory.get(&1).unwrap().profile.as_ref().unwrap();
        assert_eq!(profile.name, "alice");
        assert_eq!(profile.map_id, 5);
        assert_eq!(profile.get_hp_percentage(), 80);

        directory.set_profile(
            1,
            PlayerProfile::from_character(&character(42, "bob", 40), 6),
        );

        assert_eq!(directory.player_id_by_name("alice"), None);
        assert_eq!(directory.player_id_by_name("bob"), Some(1));
        assert_eq!(
            directory
                .get(&1)
                .unwrap()
                .profile
                .as_ref()
                .unwrap()
                .get_hp_percentage(),
            40
        );
    }

    #[test]
    fn profile_sets_name_lookup_without_add_character() {
        let mut directory = PlayerDirectory::new();
        directory.insert(1, PlayerHandle::test_handle());

        directory.set_profile(
            1,
            PlayerProfile::from_character(&character(42, "alice", 80), 5),
        );

        assert_eq!(directory.player_id_by_name("alice"), Some(1));
        assert!(directory.handle_by_name("alice").is_some());
        assert_eq!(directory.character_count(), 1);
    }

    #[test]
    fn profile_admin_level_check_is_inclusive() {
        let mut raw = character(42, "alice", 80);
        raw.admin_level = AdminLevel::Guardian;
        let guardian = PlayerProfile::from_character(&raw, 5);

        assert!(guardian.has_admin_level_at_least(AdminLevel::Player));
        assert!(guardian.has_admin_level_at_least(AdminLevel::Guardian));
        assert!(!guardian.has_admin_level_at_least(AdminLevel::GameMaster));

        let player_profile = PlayerProfile::from_character(&character(43, "bob", 80), 5);
        assert!(player_profile.has_admin_level_at_least(AdminLevel::Player));
        assert!(!player_profile.has_admin_level_at_least(AdminLevel::Guardian));
    }

    #[test]
    fn profile_only_reindexes_when_name_changes() {
        let mut directory = PlayerDirectory::new();
        directory.add_character(1, "alice".to_string(), String::new());
        directory.insert(1, PlayerHandle::test_handle());

        directory.set_profile(
            1,
            PlayerProfile::from_character(&character(42, "alice", 80), 5),
        );
        directory.set_profile(
            1,
            PlayerProfile::from_character(&character(42, "alice", 60), 5),
        );

        assert_eq!(directory.player_id_by_name("alice"), Some(1));
        assert_eq!(directory.get(&1).unwrap().profile.as_ref().unwrap().hp, 60);
    }
}
