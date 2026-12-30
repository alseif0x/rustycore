-- Remove stale and corrupt LFGDungeons.db2 (TableHash 0x999BB9C2 / 2577119682)
-- hotfix overlay rows so raw 3.4.3.54261 LFGDungeons.db2 is authoritative:
-- - All 99 rows in hotfixes.lfg_dungeons are older build 52237 or 3.3.5a build
--   12340 relics (79 redundant copies, 17 actively corrupt rows including 2447,
--   256, 258, and 14 LK Normal dungeons reassigned to GroupID 174, plus 3
--   non-DB2 rows 9259..9261).
-- - All 94 hotfix_data rows for TableHash 2577119682 reference those stale
--   rows and cause Status=Invalid(3) in HotfixConnect against empty hotfix_blob.
START TRANSACTION;

DELETE FROM `hotfix_data` WHERE `TableHash` = 2577119682;
DELETE FROM `lfg_dungeons_locale`;
DELETE FROM `lfg_dungeons`;

COMMIT;
