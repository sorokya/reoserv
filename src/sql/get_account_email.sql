SELECT `id`, `email`
FROM `accounts`
WHERE LOWER(`name`) = :name
