SELECT `id`, `password_hash`
FROM `accounts`
WHERE LOWER(`name`) = :name
