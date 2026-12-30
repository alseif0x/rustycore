-- Restore canonical 3.4.3.54261 LFG world data:
-- 1. Set QUEST_SPECIAL_FLAGS_REPEATABLE | QUEST_SPECIAL_FLAGS_DF_QUEST (9) on
--    Titan Rune Protocol random reward quests 78505 and 78509 in
--    quest_template_addon.
-- 2. Clean corrupt/non-random lfg_dungeon_rewards rows and restore canonical
--    3.4.3 reward mappings for Random Classic (258), BC Normal/Heroic (259,
--    260), LK Normal/Heroic (261, 262), and Titan Rune Protocol Alpha/Beta/
--    Gamma (2485, 2470, 2447), leaving holiday rows 285..288 intact.
-- 3. Remove 18 corrupt WotLK-over-Classic rows and 3 non-DB2 junk rows
--    (9259..9261) from lfg_dungeon_template, restore the 7 canonical Classic
--    multi-wing entrance rows, set DB2 MinGear item-level thresholds on the
--    Random Heroic/Protocol parents (262, 2485, 2470, 2447) and all 41
--    Alpha/Beta/Gamma child dungeons, and normalize LK Normal thresholds
--    (245 -> 0; 251, 253, 255 -> 75).
START TRANSACTION;

-- 1. Enable repeatable + dungeon-finder quest flags on 3.4.3 Protocol DF quests.
INSERT INTO `quest_template_addon` (`ID`, `SpecialFlags`) VALUES
  (78505, 9),
  (78509, 9)
ON DUPLICATE KEY UPDATE `SpecialFlags` = `SpecialFlags` | 9;

-- 2. Clean corrupt/non-random lfg_dungeon_rewards rows and restore canonical 3.4.3 rows.
DELETE FROM `lfg_dungeon_rewards`
WHERE `dungeonId` IN (254, 256, 257, 258, 261, 2447, 2470, 2485)
   OR (`dungeonId` IN (259, 260) AND `maxLevel` > 70);

INSERT INTO `lfg_dungeon_rewards` (`dungeonId`, `maxLevel`, `firstQuestId`, `otherQuestId`) VALUES
  (258, 15, 24881, 24889),
  (258, 25, 24882, 24890),
  (258, 34, 24883, 24891),
  (258, 45, 24884, 24892),
  (258, 55, 24885, 24893),
  (258, 60, 24886, 24894),
  (259, 64, 24887, 24895),
  (259, 70, 24888, 24896),
  (260, 70, 24922, 24923),
  (261, 80, 24790, 24791),
  (262, 80, 24788, 24789),
  (2447, 80, 78505, 24789),
  (2470, 80, 78509, 24789),
  (2485, 80, 78509, 24789)
ON DUPLICATE KEY UPDATE
  `firstQuestId` = VALUES(`firstQuestId`),
  `otherQuestId` = VALUES(`otherQuestId`);

-- 3. Remove corrupt WotLK-over-Classic rows and non-DB2 junk rows from lfg_dungeon_template.
DELETE FROM `lfg_dungeon_template`
WHERE `dungeonId` IN (2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16, 17, 18, 19, 20, 21, 22, 9259, 9260, 9261);

-- 4. Restore the 7 canonical Classic multi-wing rows (AzerothCore 3.3.5a coordinates).
INSERT INTO `lfg_dungeon_template` (`dungeonId`, `name`, `position_x`, `position_y`, `position_z`, `orientation`, `requiredItemLevel`, `VerifiedBuild`) VALUES
  (2, 'Scholomance', 196.37, 127.05, 134.91, 6.09, 0, 0),
  (14, 'Gnomeregan', -332.22, -2.28, -150.86, 2.77, 0, 0),
  (18, 'Scarlet Monastery - Graveyard', 1688.99, 1053.48, 18.6775, 0.00117, 0, 0),
  (22, 'Uldaman', -226.8, 49.09, -46.03, 1.39, 0, 0),
  (30, 'Blackrock Depths - Prison', 458.32, 26.52, -70.67, 4.95, 0, 0),
  (32, 'Lower Blackrock Spire', 78.5083, -225.044, 49.839, 5.1, 0, 0),
  (276, 'Blackrock Depths - Upper City', 458.32, 26.52, -70.67, 4.95, 0, 0)
ON DUPLICATE KEY UPDATE
  `name` = VALUES(`name`),
  `position_x` = VALUES(`position_x`),
  `position_y` = VALUES(`position_y`),
  `position_z` = VALUES(`position_z`),
  `orientation` = VALUES(`orientation`),
  `requiredItemLevel` = VALUES(`requiredItemLevel`),
  `VerifiedBuild` = VALUES(`VerifiedBuild`);

-- 5. Upsert Random Heroic / Titan Rune Protocol parent gear requirements.
INSERT INTO `lfg_dungeon_template` (`dungeonId`, `name`, `position_x`, `position_y`, `position_z`, `orientation`, `requiredItemLevel`, `VerifiedBuild`) VALUES
  (262, 'Random Lich King Heroic', 0, 0, 0, 0, 180, 54261),
  (2447, 'Random Lich King Titan Rune Protocol Gamma', 0, 0, 0, 0, 210, 54261),
  (2470, 'Random Lich King Titan Rune Protocol Beta', 0, 0, 0, 0, 200, 54261),
  (2485, 'Random Lich King Titan Rune Protocol Alpha', 0, 0, 0, 0, 187, 54261)
ON DUPLICATE KEY UPDATE
  `name` = VALUES(`name`),
  `position_x` = VALUES(`position_x`),
  `position_y` = VALUES(`position_y`),
  `position_z` = VALUES(`position_z`),
  `orientation` = VALUES(`orientation`),
  `requiredItemLevel` = VALUES(`requiredItemLevel`),
  `VerifiedBuild` = VALUES(`VerifiedBuild`);

-- 6. Set Gamma child dungeon gear requirement (preserving existing entrance coordinates).
UPDATE `lfg_dungeon_template` SET `requiredItemLevel` = 210 WHERE `dungeonId` BETWEEN 2448 AND 2463;

-- 7. Upsert Beta child dungeons (2471..2483, requiredItemLevel = 200).
INSERT INTO `lfg_dungeon_template` (`dungeonId`, `name`, `position_x`, `position_y`, `position_z`, `orientation`, `requiredItemLevel`, `VerifiedBuild`) VALUES
  (2471, 'Trial of the Champion', 0, 0, 0, 0, 200, 54261),
  (2472, 'The Culling of Stratholme', 0, 0, 0, 0, 200, 54261),
  (2473, 'Halls of Stone', 0, 0, 0, 0, 200, 54261),
  (2474, 'Utgarde Keep', 0, 0, 0, 0, 200, 54261),
  (2475, 'Violet Hold', 0, 0, 0, 0, 200, 54261),
  (2476, 'Ahn''kahet: The Old Kingdom', 0, 0, 0, 0, 200, 54261),
  (2477, 'The Nexus', 0, 0, 0, 0, 200, 54261),
  (2478, 'Gundrak', 0, 0, 0, 0, 200, 54261),
  (2479, 'Utgarde Pinnacle', 0, 0, 0, 0, 200, 54261),
  (2480, 'Halls of Lightning', 0, 0, 0, 0, 200, 54261),
  (2481, 'Drak''Tharon Keep', 0, 0, 0, 0, 200, 54261),
  (2482, 'The Oculus', 0, 0, 0, 0, 200, 54261),
  (2483, 'Azjol-Nerub', 0, 0, 0, 0, 200, 54261)
ON DUPLICATE KEY UPDATE
  `name` = VALUES(`name`),
  `position_x` = VALUES(`position_x`),
  `position_y` = VALUES(`position_y`),
  `position_z` = VALUES(`position_z`),
  `orientation` = VALUES(`orientation`),
  `requiredItemLevel` = VALUES(`requiredItemLevel`),
  `VerifiedBuild` = VALUES(`VerifiedBuild`);

-- 8. Upsert Alpha child dungeons (2486..2497, requiredItemLevel = 187).
INSERT INTO `lfg_dungeon_template` (`dungeonId`, `name`, `position_x`, `position_y`, `position_z`, `orientation`, `requiredItemLevel`, `VerifiedBuild`) VALUES
  (2486, 'Ahn''kahet: The Old Kingdom', 0, 0, 0, 0, 187, 54261),
  (2487, 'Halls of Lightning', 0, 0, 0, 0, 187, 54261),
  (2488, 'Halls of Stone', 0, 0, 0, 0, 187, 54261),
  (2489, 'Utgarde Pinnacle', 0, 0, 0, 0, 187, 54261),
  (2490, 'Gundrak', 0, 0, 0, 0, 187, 54261),
  (2491, 'Utgarde Keep', 0, 0, 0, 0, 187, 54261),
  (2492, 'The Nexus', 0, 0, 0, 0, 187, 54261),
  (2493, 'The Culling of Stratholme', 0, 0, 0, 0, 187, 54261),
  (2494, 'Azjol-Nerub', 0, 0, 0, 0, 187, 54261),
  (2495, 'Violet Hold', 0, 0, 0, 0, 187, 54261),
  (2496, 'Drak''Tharon Keep', 0, 0, 0, 0, 187, 54261),
  (2497, 'The Oculus', 0, 0, 0, 0, 187, 54261)
ON DUPLICATE KEY UPDATE
  `name` = VALUES(`name`),
  `position_x` = VALUES(`position_x`),
  `position_y` = VALUES(`position_y`),
  `position_z` = VALUES(`position_z`),
  `orientation` = VALUES(`orientation`),
  `requiredItemLevel` = VALUES(`requiredItemLevel`),
  `VerifiedBuild` = VALUES(`VerifiedBuild`);

-- 9. Normalize LK Normal dungeon gear requirements to match raw 3.4.3.54261 LFGDungeons.db2 MinGear.
UPDATE `lfg_dungeon_template` SET `requiredItemLevel` = 0 WHERE `dungeonId` = 245;
UPDATE `lfg_dungeon_template` SET `requiredItemLevel` = 75 WHERE `dungeonId` IN (251, 253, 255);

COMMIT;
