-- Base HP/TP/SP from the original server. Existing rows keep the zero default and
-- are replayed from their level when next loaded (Character::base_stats_for_level).

ALTER TABLE `characters`
    ADD COLUMN `base_hp` INTEGER NOT NULL DEFAULT 0;

ALTER TABLE `characters`
    ADD COLUMN `base_tp` INTEGER NOT NULL DEFAULT 0;

ALTER TABLE `characters`
    ADD COLUMN `base_sp` INTEGER NOT NULL DEFAULT 0;
