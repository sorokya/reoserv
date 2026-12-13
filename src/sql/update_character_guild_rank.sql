UPDATE `characters`
SET `guild_rank` = :guild_rank,
    `guild_rank_string` = :guild_rank_string
WHERE LOWER(`name`) = LOWER(:name)
    AND `guild_id` = (SELECT `id` FROM `guilds` WHERE `tag` = :guild_tag);
