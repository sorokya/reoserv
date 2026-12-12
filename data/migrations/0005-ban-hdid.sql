-- The original bans by hardware id as well as by IP. Existing rows keep an
-- empty hdid and continue to match by IP prefix only.

ALTER TABLE `bans`
    ADD COLUMN `hdid` VARCHAR(255) NOT NULL DEFAULT '';
