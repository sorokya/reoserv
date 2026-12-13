SELECT IFNULL(b.`duration`, 0) 'duration', b.`created_at`
FROM `bans` b
INNER JOIN `accounts` a
  ON a.id = b.account_id
  AND LOWER(a.`name`) = :name
ORDER BY b.`created_at` DESC
