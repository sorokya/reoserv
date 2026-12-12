UPDATE `characters`
SET `base_hp` = :base_hp,
    `base_tp` = :base_tp,
    `base_sp` = :base_sp
WHERE `id` = :character_id;
