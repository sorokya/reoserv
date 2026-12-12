UPDATE `characters`
SET `guild_id` = NULL,
    `guild_rank` = NULL,
    `guild_rank_string` = NULL
WHERE LOWER(`name`) = LOWER(:name)
    AND `guild_id` = (SELECT `id` FROM `guilds` WHERE `tag` = :guild_tag);
