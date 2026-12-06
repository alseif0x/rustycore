"""Offline regression tests for the #47 periodic-save-under-load QA verifier."""

from pathlib import Path
import sys
import unittest

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

import verify_periodic_save_under_load as verifier


def _sample_inputs():
    targets = {guid: verifier.target_position(guid) for guid in verifier.CHARACTERS}
    log_lines = [
        "2026-11-30T23:00:00.000Z  INFO world_server::runtime::map::update_loop: Instance soak command queue totals command_full=0 command_disconnected=0 command_stale=0 retry_full=0",
        "2026-11-30T23:00:08.500Z  INFO wow_world_lifecycle::player_save: Player::SaveToDB represented save committed in one CharacterDatabase transaction guid=15 statement_count=18",
        "2026-11-30T23:00:11.200Z  INFO wow_world_lifecycle::player_save: Player::SaveToDB represented save committed in one CharacterDatabase transaction guid=16 statement_count=18",
        "2026-11-30T23:00:15.400Z  INFO wow_world_lifecycle::player_save: Player::SaveToDB represented save committed in one CharacterDatabase transaction guid=17 statement_count=18",
        "2026-11-30T23:00:19.800Z  INFO wow_world_lifecycle::player_save: Player::SaveToDB represented save committed in one CharacterDatabase transaction guid=18 statement_count=18",
        "2026-11-30T23:00:23.500Z  INFO wow_world_lifecycle::player_save: Player::SaveToDB represented save committed in one CharacterDatabase transaction guid=15 statement_count=18",
        "2026-11-30T23:00:30.000Z  INFO world_server::runtime::map::update_loop: Instance soak command queue totals command_full=0 command_disconnected=0 command_stale=0 retry_full=0",
    ]
    baseline_db = {
        guid: {
            "online": 1,
            "position_x": verifier.NORTHSHIRE_ORIGIN[0],
            "position_y": verifier.NORTHSHIRE_ORIGIN[1],
            "position_z": verifier.NORTHSHIRE_ORIGIN[2],
            "totaltime": 1000,
        }
        for guid in verifier.CHARACTERS
    }
    pre_restart_db = {
        guid: {
            "online": 1,
            "position_x": pos[0],
            "position_y": pos[1],
            "position_z": pos[2],
            "totaltime": 1025,
        }
        for guid, pos in targets.items()
    }
    return {
        "log_text": "\n".join(log_lines),
        "interval_ms": 15_000,
        "login_completed_utc": "2026-11-30T23:00:00.000Z",
        "restart_utc": "2026-11-30T23:00:35.000Z",
        "baseline_db": baseline_db,
        "pre_restart_db": pre_restart_db,
        "post_restart_login_positions": dict(targets),
        "expected_targets": targets,
    }


class PeriodicSaveUnderLoadVerifierTests(unittest.TestCase):
    def test_plans_hold_online_without_logout_then_verify_after_restart(self):
        for guid in verifier.CHARACTERS:
            phase1 = verifier.build_online_periodic_save_plan(guid, 15_000)
            self.assertEqual(phase1["finish_policy"], "disconnect")
            waits = [a["milliseconds"] for a in phase1["actions"] if a["action"] == "wait"]
            self.assertGreaterEqual(sum(waits), 37_500)
            moves = [a for a in phase1["actions"] if a["action"] == "movement"]
            self.assertEqual(len(moves), 1)
            self.assertEqual(moves[0]["kind"], "heartbeat")
            self.assertEqual(phase1["expect"][0]["opcode"], verifier.INSTANCE_INFO)

            target = verifier.target_position(guid)
            phase2 = verifier.build_post_restart_verify_plan(guid, target)
            self.assertEqual(phase2["finish_policy"], "logout")
            self.assertEqual(phase2["expect"][0]["event"], "packet")
            self.assertEqual(phase2["expect"][0]["opcode"], verifier.LOGOUT_COMPLETE)
            self.assertEqual(phase2["expect"][0]["body_hex"], "")

    def test_valid_staggered_four_client_run_passes(self):
        result = verifier.verify_periodic_save_run(**_sample_inputs())
        self.assertTrue(result["passed"])
        self.assertEqual(result["online_save_counts"][15], 2)
        self.assertEqual(result["online_save_counts"][18], 1)
        self.assertEqual(result["queue_sample_count"], 2)
        self.assertEqual(result["abandoned_ticks"], 0)

    def test_rejects_missing_online_periodic_save(self):
        data = _sample_inputs()
        data["log_text"] = "\n".join(
            line for line in data["log_text"].splitlines() if "guid=18" not in line
        )
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data)

    def test_rejects_offline_pre_restart_row_indicating_logout_save(self):
        data = _sample_inputs()
        data["pre_restart_db"][16]["online"] = 0
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data)

    def test_rejects_reverted_position_after_abrupt_restart(self):
        data = _sample_inputs()
        data["post_restart_login_positions"][17] = verifier.NORTHSHIRE_ORIGIN
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data)

    def test_rejects_zero_stagger_synchronized_save_storm(self):
        data = _sample_inputs()
        data["log_text"] = "\n".join(
            [
                "2026-11-30T23:00:00.000Z INFO world_server: command queue totals command_full=0 command_disconnected=0 command_stale=0 retry_full=0",
                "2026-11-30T23:00:15.000Z INFO wow_world_lifecycle: guid=15 statement_count=18 Player::SaveToDB represented save committed in one CharacterDatabase transaction",
                "2026-11-30T23:00:15.000Z INFO wow_world_lifecycle: guid=16 statement_count=18 Player::SaveToDB represented save committed in one CharacterDatabase transaction",
                "2026-11-30T23:00:15.000Z INFO wow_world_lifecycle: guid=17 statement_count=18 Player::SaveToDB represented save committed in one CharacterDatabase transaction",
                "2026-11-30T23:00:15.000Z INFO wow_world_lifecycle: guid=18 statement_count=18 Player::SaveToDB represented save committed in one CharacterDatabase transaction",
            ]
        )
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data)

    def test_rejects_nonzero_queue_counter_or_abandoned_map_tick(self):
        data = _sample_inputs()
        data["log_text"] += (
            "\n2026-11-30T23:00:31.000Z ERROR world_server: "
            "Abandoning the canonical map tick: an admitted Player recovery pass left live effects"
        )
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data)

        data2 = _sample_inputs()
        data2["log_text"] = data2["log_text"].replace("retry_full=0", "retry_full=1", 1)
        with self.assertRaises(verifier.PeriodicSaveVerificationError):
            verifier.verify_periodic_save_run(**data2)


if __name__ == "__main__":
    unittest.main()
