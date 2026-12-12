SELECT
    IFNULL(`duration`, 0) 'duration',
    `created_at`,
    `ip`,
    `hdid`
FROM `bans`
ORDER BY `created_at` DESC
