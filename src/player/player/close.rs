use super::Player;

impl Player {
    /// Closes the connection after malformed traffic (bad init packet or framing
    /// error), additionally blocking the IP. Fire-and-forget: the actor does not
    /// wait for the world.
    pub async fn close_malformed(&mut self, reason: String) {
        self.world.block_ip_for_malformed_packet(&self.ip);
        self.close(reason).await;
    }

    pub async fn close(&mut self, reason: String) {
        if let Some(map) = self.map.as_ref() {
            match map.leave(self.id, None, self.interact_player_id).await {
                Ok(character) => {
                    self.character = Some(character);
                }
                Err(e) => {
                    tracing::error!("Failed to leave map: {}", e);
                }
            }
        }

        if let Some(character) = self.character.clone()
            && let Err(e) = self.saver.save_one(character).await
        {
            tracing::error!("Failed to save character: {}", e);
        }

        self.world.remove_party_member(self.id, self.id);

        self.world.drop_player(
            self.id,
            self.ip.clone(),
            self.account_id,
            &self.character_name,
            &self.guild_tag,
        );

        self.closed = true;

        tracing::info!("player {} connection closed: {:?}", self.id, reason);
    }
}
