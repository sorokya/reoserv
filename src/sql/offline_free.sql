UPDATE `characters`
SET `map` = :map, `x` = :x, `y` = :y
WHERE `name` = :name AND `map` = :jail_map;
