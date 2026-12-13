SELECT `characters`.`guild_rank`
FROM `characters`
INNER JOIN `guilds`
	ON `guilds`.`id` = `characters`.`guild_id`
WHERE LOWER(`characters`.`name`) = LOWER(:name)
	AND `guilds`.`tag` = :guild_tag
LIMIT 1;
