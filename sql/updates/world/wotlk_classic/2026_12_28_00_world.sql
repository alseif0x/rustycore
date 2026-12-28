START TRANSACTION;

-- Residual TDB 343.24081 spawns imported from Cataclysm 4.3.4 whose XY has no
-- matching Wrath 3.3.5a row, leaving them 26.21 units underground (Sentinel
-- Hill Riverpaw Bandit 275256) or 18.41 units airborne outside the Wrath
-- Stormwind WMO wall (Stormwind Rabbit 9006772). Align position_z to the
-- verified build-54261 GridMap terrain surface (0000_51_29.map = 66.9870,
-- client landing 66.9881, and 0000_47_30.map = 59.4562, flat-plane client
-- landing 59.4572, with zero VMap floors at either XY). Keep local placement
-- edits.
UPDATE creature c
JOIN (
    SELECT 275256 AS guid, 452 AS entry, 0 AS map_id, -10487.7998 AS x, 1214.8700 AS y, 40.77840 AS old_z, 66.9870 AS wrath_z  -- Riverpaw Bandit
    UNION ALL SELECT 9006772, 721, 0, -8314.4502, 710.3090, 77.86780, 59.4562  -- Rabbit
) p ON p.guid = c.guid AND p.entry = c.id AND p.map_id = c.map
SET c.position_z = p.wrath_z
WHERE ABS(c.position_x - p.x) < 0.01 AND ABS(c.position_y - p.y) < 0.01
  AND ABS(c.position_z - p.old_z) < 0.001
  AND c.PhaseId = 0 AND c.PhaseGroup = 0 AND c.terrainSwapMap = -1;

COMMIT;
