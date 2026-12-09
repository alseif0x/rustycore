"""Unit tests for `tools/qa/verify_milestones_live.py` (#1464)."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

import verify_milestones_live as vml  # noqa: E402


class VerifyMilestonesLiveTests(unittest.TestCase):
    def test_chat_veto_and_control_evaluators(self) -> None:
        veto_report = {
            "results": [
                {
                    "character_guid": 15,
                    "player_login_verified": True,
                    "chat_received": [
                        {"msg_type": 0, "sender_guid_low": 0, "sender": "", "text": "Welcome back, Lfgheal!"},
                        {"msg_type": 1, "sender_guid_low": 15, "sender": "Lfgheal", "text": "milestones live hello"},
                    ],
                    "chat_say": {
                        "said": ["milestones live hello"],
                        "said_blocked": ["this contains a forbidden word"],
                        "echoed": ["milestones live hello"],
                        "blocked_echoed": [],
                        "expected_system": ["Welcome"],
                        "missing_system": [],
                        "passed": True,
                    },
                }
            ]
        }
        verdict = vml.evaluate_chat_report(
            veto_report,
            expect_allowed="milestones live hello",
            expect_blocked="this contains a forbidden word",
            expect_system=["Welcome"],
        )
        self.assertTrue(verdict.passed)
        self.assertEqual(verdict.phase, "chat-veto")

        control_report = {
            "results": [
                {
                    "character_guid": 15,
                    "player_login_verified": True,
                    "chat_received": [
                        {"msg_type": 0, "sender_guid_low": 0, "sender": "", "text": "Welcome back, Lfgheal!"},
                        {"msg_type": 1, "sender_guid_low": 15, "sender": "Lfgheal", "text": "this contains a forbidden word"},
                    ],
                    "chat_say": {
                        "said": ["this contains a forbidden word"],
                        "said_blocked": [],
                        "echoed": ["this contains a forbidden word"],
                        "blocked_echoed": [],
                        "expected_system": ["Welcome"],
                        "missing_system": [],
                        "passed": True,
                    },
                }
            ]
        }
        control_verdict = vml.evaluate_chat_report(
            control_report,
            expect_allowed="this contains a forbidden word",
            expect_blocked=None,
            expect_system=["Welcome"],
        )
        self.assertTrue(control_verdict.passed)
        self.assertEqual(control_verdict.phase, "chat-control")

    def test_quest_levelup_evaluator_checks_both_hooks_and_restore(self) -> None:
        good_report = {
            "results": [
                {
                    "character_guid": 15,
                    "player_login_verified": True,
                    "quest_smoke_passed": True,
                    "quest_complete_sent": True,
                    "quest_offer_reward_seen": True,
                    "quest_choose_reward_sent": True,
                    "quest_reward_complete_seen": True,
                    "quest_rewarded_db_verified": True,
                    "quest_reward_xp_seen": 40,
                    "quest_level_up_seen": 2,
                    "quest_db_level_after": 2,
                    "quest_character_restored": True,
                    "quest_ids_seen": [783],
                    "chat_received": [
                        {"msg_type": 0, "sender_guid_low": 0, "text": "Milestone reached: level 2!"},
                        {"msg_type": 0, "sender_guid_low": 0, "text": "Quest 783 done: 1 this session."},
                    ],
                    "chat_say": {
                        "expected_system": [
                            "Quest 783 done: 1 this session.",
                            "Milestone reached: level 2!",
                        ],
                        "missing_system": [],
                        "passed": True,
                    },
                }
            ]
        }
        verdict = vml.evaluate_quest_levelup_report(
            good_report,
            quest_id=783,
            expected_level=2,
            expected_system=[
                "Quest 783 done: 1 this session.",
                "Milestone reached: level 2!",
            ],
        )
        self.assertTrue(verdict.passed)

        # Unrestored character must fail even when quest and level-up passed.
        unrestored = dict(good_report)
        unrestored["results"] = [{**good_report["results"][0], "quest_character_restored": False}]
        self.assertFalse(
            vml.evaluate_quest_levelup_report(
                unrestored,
                quest_id=783,
                expected_level=2,
                expected_system=[
                    "Quest 783 done: 1 this session.",
                    "Milestone reached: level 2!",
                ],
            ).passed
        )


if __name__ == "__main__":
    unittest.main()
