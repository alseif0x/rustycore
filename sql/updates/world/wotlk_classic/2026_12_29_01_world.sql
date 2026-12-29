-- Post-v3.4.3.4 real-client & world-DB integrity fixes:
-- 1. Populate 153 missing creature_model_info rows referenced by creature_template_model
--    and creature/game_event overrides (85 from AzerothCore 3.3.5a, 15 from same-template
--    siblings, 53 WotLK Classic 3.4.3 HD defaults) so 547 spawned creatures (including
--    52 Winter Revelers in capital cities) load cleanly with zero missing-model skips.
-- 2. Clear bogus creature.modelid = 1 on 20 Smoldering Scrap Bunny (entry 30169) spawns
--    on map 571 so they use their valid template models (16480, 19595).
-- 3. Remove 24 template-less Retail gameobject relics (maps 30, 530, 571), 21 orphan
--    pool_members referencing nonexistent pool_template 369, and 2 nonexistent
--    creature_addon.PathId references (9069120, 9266880) on map 571.
-- 4. Re-anchor yearly non-holiday game_event start_times (New Year's Eve, Winter Veil:
--    Gifts, Brew of the Month Jan-Dec, Brewfest Building, Fireworks Spectacular, Summer
--    seasonal fish) to 2026 so 525600-minute (365-day) cadence has zero accumulated
--    leap-year drift (e.g. Winter Veil Gifts active Dec 25-Jan 2; New Year's Eve on Dec 31).
START TRANSACTION;

-- 1. Backfill missing creature_model_info rows (idempotent).
INSERT IGNORE INTO `creature_model_info` (`DisplayID`, `BoundingRadius`, `CombatReach`, `DisplayID_Other_Gender`, `VerifiedBuild`) VALUES
  (908, 2, 2.56, 0, 54261),
  (931, 0.85, 1.275, 0, 54261),
  (1018, 0.413, 1.75, 0, 54261),
  (1078, 2, 3.41, 0, 54261),
  (2157, 1.1, 2.2, 0, 54261),
  (3792, 0.9747, 4.05, 0, 54261),
  (4978, 0.575, 1.4375, 0, 54261),
  (7268, 0.5, 1, 0, 54261),
  (7269, 2, 2.56, 0, 54261),
  (7270, 2, 2.56, 0, 54261),
  (7552, 0.5, 0.75, 0, 54261),
  (8470, 0.6, 0.9, 0, 54261),
  (9015, 1.15, 2.3, 0, 54261),
  (9342, 0.6, 0.9, 0, 54261),
  (10819, 2, 3.51, 0, 54261),
  (10932, 3, 4.375, 0, 54261),
  (11254, 1.3, 1.95, 0, 54261),
  (11267, 2, 3, 0, 54261),
  (11730, 0.6929, 1.95, 0, 54261),
  (11814, 0.383, 1.5, 0, 54261),
  (13644, 2, 3.36, 0, 54261),
  (14380, 1.3, 1.95, 0, 54261),
  (14520, 2.709, 6, 0, 54261),
  (14693, 0, 0, 0, 54261),
  (15298, 2, 4, 0, 54261),
  (15399, 2, 3.8, 0, 54261),
  (15589, 0, 0, 0, 54261),
  (15713, 2, 0, 0, 54261),
  (16623, 0, 0, 0, 54261),
  (17675, 0, 0, 0, 54261),
  (17698, 0, 0, 0, 54261),
  (17702, 0, 0, 0, 54261),
  (18035, 0.7, 6, 0, 54261),
  (18147, 1.75, 3.5, 0, 54261),
  (18287, 1.8, 3.6, 0, 54261),
  (18510, 2, 0, 0, 54261),
  (18736, 0.31, 1, 0, 54261),
  (19286, 1.5, 3, 0, 54261),
  (19338, 4, 4, 0, 54261),
  (19525, 2, 3, 0, 54261),
  (19609, 0, 0, 0, 54261),
  (19717, 0.6, 2, 0, 54261),
  (20770, 1.05, 9, 0, 54261),
  (20964, 1.5, 3, 0, 54261),
  (21137, 0, 0, 0, 54261),
  (21526, 0, 0, 0, 54261),
  (22106, 0.465, 1.5, 0, 54261),
  (22254, 0, 0, 0, 54261),
  (22511, 0, 0, 22511, 54261),
  (22512, 0, 0, 22512, 54261),
  (22588, 0, 0, 0, 54261),
  (23033, 0.4092, 1.65, 0, 54261),
  (23056, 0, 0, 0, 54261),
  (23646, 1, 1.5, 0, 54261),
  (24446, 0.31, 1, 0, 54261),
  (24447, 0, 0, 0, 54261),
  (24472, 0.31, 1, 0, 54261),
  (24891, 0, 0, 0, 54261),
  (25452, 0.31, 8, 0, 54261),
  (25579, 0.31, 1, 0, 54261),
  (26077, 0.31, 3, 0, 54261),
  (26101, 0.2325, 3, 0, 54261),
  (26363, 1, 1.5, 0, 54261),
  (26762, 0.31, 1, 0, 54261),
  (27015, 0, 0, 0, 54261),
  (27016, 0, 0, 0, 54261),
  (27017, 0, 0, 0, 54261),
  (27074, 0.465, 6, 0, 54261),
  (27348, 0, 0, 0, 54261),
  (27403, 0.31, 3, 0, 54261),
  (27561, 0, 0, 0, 54261),
  (27721, 0, 0, 0, 54261),
  (27905, 0, 0, 0, 54261),
  (27983, 0, 0, 0, 54261),
  (28283, 0.3875, 1.25, 0, 54261),
  (28733, 0, 0, 0, 54261),
  (29065, 0, 0, 0, 54261),
  (29182, 0, 0, 0, 54261),
  (29372, 0, 0, 0, 54261),
  (29438, 0, 0, 0, 54261),
  (30521, 0.93, 12, 0, 54261),
  (30650, 0, 0, 0, 54261),
  (31181, 0.124, 1.6, 0, 54261),
  (31312, 0, 0, 0, 54261),
  (31812, 0.533, 1.5, 28733, 54261),
  (99835, 0.383, 1.5, 0, 54261),
  (100566, 0.306, 1.5, 0, 54261),
  (100824, 0.306, 1.5, 0, 54261),
  (102309, 0.306, 1.5, 0, 54261),
  (102499, 0.306, 1.5, 0, 54261),
  (104729, 0.248, 1.6, 0, 54261),
  (104981, 0.306, 1.5, 0, 54261),
  (104982, 0.306, 1.5, 0, 54261),
  (104983, 0.306, 1.5, 0, 54261),
  (104984, 0.306, 1.5, 0, 54261),
  (104985, 0.306, 1.5, 0, 54261),
  (104986, 0.306, 1.5, 0, 54261),
  (104987, 0.306, 1.5, 0, 54261),
  (104988, 0.306, 1.5, 0, 54261),
  (104989, 0.306, 1.5, 0, 54261),
  (104990, 0.306, 1.5, 0, 54261),
  (104991, 0.306, 1.5, 0, 54261),
  (104992, 0.306, 1.5, 0, 54261),
  (104993, 0.306, 1.5, 0, 54261),
  (104994, 0.306, 1.5, 0, 54261),
  (105270, 0.51705, 2.025, 0, 54261),
  (105271, 0.51705, 2.025, 0, 54261),
  (105272, 0.51705, 2.025, 0, 54261),
  (105273, 0.51705, 2.025, 0, 54261),
  (105274, 0.2704, 1.95, 0, 54261),
  (105275, 0.2704, 1.95, 0, 54261),
  (105276, 0.2704, 1.95, 0, 54261),
  (105277, 0.2704, 1.95, 0, 54261),
  (105278, 0.5745, 2.25, 0, 54261),
  (105279, 0.5745, 2.25, 0, 54261),
  (105280, 0.4284, 2.1, 0, 54261),
  (105281, 0.4284, 2.1, 0, 54261),
  (105304, 0.306, 1.5, 0, 54261),
  (105305, 0.306, 1.5, 0, 54261),
  (105306, 0.306, 1.5, 0, 54261),
  (105307, 0.306, 1.5, 0, 54261),
  (105308, 0.306, 1.5, 0, 54261),
  (105310, 0.306, 1.5, 0, 54261),
  (105317, 0.306, 1.5, 0, 54261),
  (105321, 0.306, 1.5, 0, 54261),
  (105322, 0.306, 1.5, 0, 54261),
  (105323, 0.306, 1.5, 0, 54261),
  (105395, 0.306, 1.5, 0, 54261),
  (105396, 0.306, 1.5, 0, 54261),
  (106231, 0.306, 1.5, 0, 54261),
  (106974, 0.306, 1.5, 0, 54261),
  (108688, 0.306, 1.5, 0, 54261),
  (108702, 0.306, 1.5, 0, 54261),
  (109216, 0.306, 1.5, 0, 54261),
  (109224, 0.306, 1.5, 0, 54261),
  (110171, 0.306, 1.5, 0, 54261),
  (110479, 1.0601, 1.1, 0, 54261),
  (112805, 0.306, 1.5, 0, 54261),
  (113014, 0.306, 1.5, 0, 54261),
  (113015, 0.306, 1.5, 0, 54261),
  (113016, 0.306, 1.5, 0, 54261),
  (113017, 0.306, 1.5, 0, 54261),
  (113466, 0.306, 1.5, 0, 54261),
  (114281, 0.306, 1.5, 0, 54261),
  (114283, 0.306, 1.5, 0, 54261),
  (114285, 0.306, 1.5, 0, 54261),
  (114286, 0.306, 1.5, 0, 54261),
  (114392, 0.306, 1.5, 0, 54261),
  (114393, 0.306, 1.5, 0, 54261),
  (115636, 0.306, 1.5, 0, 54261),
  (115700, 0.306, 1.5, 0, 54261),
  (115701, 0.306, 1.5, 0, 54261),
  (115702, 0.306, 1.5, 0, 54261);

-- 2. Clear invalid creature.modelid = 1 on Smoldering Scrap Bunny (30169) spawns.
UPDATE `creature` SET `modelid` = 0 WHERE `id` = 30169 AND `modelid` = 1;

-- 3. Remove template-less Retail gameobject relics and prune dependent rows.
DELETE g FROM `gameobject` g LEFT JOIN `gameobject_template` gt ON gt.`entry` = g.`id` WHERE gt.`entry` IS NULL;
DELETE ga FROM `gameobject_addon` ga LEFT JOIN `gameobject` g ON g.`guid` = ga.`guid` WHERE g.`guid` IS NULL;
DELETE geg FROM `game_event_gameobject` geg LEFT JOIN `gameobject` g ON g.`guid` = geg.`guid` WHERE g.`guid` IS NULL;
DELETE sg FROM `spawn_group` sg LEFT JOIN `gameobject` g ON sg.`spawnType` = 1 AND g.`guid` = sg.`spawnId` WHERE sg.`spawnType` = 1 AND g.`guid` IS NULL;
DELETE pm FROM `pool_members` pm LEFT JOIN `gameobject` g ON pm.`type` = 1 AND g.`guid` = pm.`spawnId` WHERE pm.`type` = 1 AND g.`guid` IS NULL;
DELETE go_ov FROM `gameobject_overrides` go_ov LEFT JOIN `gameobject` g ON g.`guid` = go_ov.`spawnId` WHERE g.`guid` IS NULL;

-- 4. Remove orphan pool_members referencing nonexistent pool_template (e.g. pool 369).
DELETE pm FROM `pool_members` pm LEFT JOIN `pool_template` pt ON pt.`entry` = pm.`poolSpawnId` WHERE pt.`entry` IS NULL;

-- 5. Clear nonexistent waypoint_path references on creature_addon (and matching MovementType=2).
UPDATE `creature` c JOIN `creature_addon` ca ON ca.`guid` = c.`guid` SET c.`MovementType` = 0 WHERE ca.`PathId` != 0 AND ca.`PathId` NOT IN (SELECT `PathId` FROM `waypoint_path`) AND c.`MovementType` = 2;
UPDATE `creature_addon` SET `PathId` = 0 WHERE `PathId` != 0 AND `PathId` NOT IN (SELECT `PathId` FROM `waypoint_path`);

-- 6. Re-anchor yearly non-holiday game_event start_times to 2025/2026 to eliminate leap-year drift.
UPDATE `game_event` SET `start_time` = '2025-12-31 06:00:00' WHERE `eventEntry` = 6;
UPDATE `game_event` SET `start_time` = '2026-10-01 00:01:00' WHERE `eventEntry` = 34;
UPDATE `game_event` SET `start_time` = '2026-11-01 00:01:00' WHERE `eventEntry` = 35;
UPDATE `game_event` SET `start_time` = '2026-12-01 00:01:00' WHERE `eventEntry` = 36;
UPDATE `game_event` SET `start_time` = '2026-01-01 00:01:00' WHERE `eventEntry` = 37;
UPDATE `game_event` SET `start_time` = '2026-02-01 00:01:00' WHERE `eventEntry` = 38;
UPDATE `game_event` SET `start_time` = '2026-03-01 00:01:00' WHERE `eventEntry` = 39;
UPDATE `game_event` SET `start_time` = '2026-04-01 00:01:00' WHERE `eventEntry` = 40;
UPDATE `game_event` SET `start_time` = '2026-05-01 00:01:00' WHERE `eventEntry` = 41;
UPDATE `game_event` SET `start_time` = '2026-06-01 00:01:00' WHERE `eventEntry` = 42;
UPDATE `game_event` SET `start_time` = '2026-07-01 00:01:00' WHERE `eventEntry` = 43;
UPDATE `game_event` SET `start_time` = '2026-08-01 00:01:00' WHERE `eventEntry` = 44;
UPDATE `game_event` SET `start_time` = '2026-09-01 00:01:00' WHERE `eventEntry` = 45;
UPDATE `game_event` SET `start_time` = '2025-12-25 05:00:00' WHERE `eventEntry` = 52;
UPDATE `game_event` SET `start_time` = '2026-09-17 03:01:00' WHERE `eventEntry` = 70;
UPDATE `game_event` SET `start_time` = '2026-07-04 09:00:00' WHERE `eventEntry` = 72;
UPDATE `game_event` SET `start_time` = '2026-03-20 06:00:00' WHERE `eventEntry` = 78;

COMMIT;
