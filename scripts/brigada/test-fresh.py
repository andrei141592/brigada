"""Regression tests for the launch window and interrupted transfers."""
import os
from pathlib import Path
import unittest
from unittest.mock import patch

import fresh


class FreshTest(unittest.TestCase):
    def setUp(self):
        self.project = Path.cwd()
        self.old = dict(workspace_id="w", tab_id="t1", pane_id="p1", terminal_id="a",
                        agent_session=dict(kind="id", value="old"), agent_status="idle")
        self.boot = dict(workspace_id="w", tab_id="t2", pane_id="p2", terminal_id="b")
        self.new = dict(self.boot, cwd=str(self.project), agent="codex", agent_status="idle")
        self.screen = "› Ask Codex to do anything\n  Context 0% used"

    def test_wait_for_optional_fields(self):
        stages = [self.boot, dict(self.new, cwd=None), self.new]
        with patch.object(fresh, "api", return_value={"root_pane": self.boot}), \
             patch.object(fresh, "pane", side_effect=stages) as get, \
             patch.object(fresh.time, "sleep"), \
             patch.object(fresh, "screen_tail", return_value=self.screen):
            self.assertEqual(fresh.start(self.old, self.project, "codex"), self.new)
            self.assertEqual(get.call_count, 3)

    def test_claude_requires_idle_empty_input_and_correct_agent(self):
        target = dict(self.new, agent="claude")
        with patch.object(fresh, "screen_tail", return_value="──────\n❯\xa0\n──────") as read:
            self.assertTrue(fresh.ready(target, self.project, self.old, "claude"))
            self.assertFalse(fresh.ready(self.new, self.project, self.old, "claude"))
            self.assertFalse(fresh.ready(dict(target, agent_status="blocked"),
                                         self.project, self.old, "claude"))
            for screen in ("❯", "──────\n❯ draft\n──────", "❯ 1. Yes"):
                read.return_value = screen
                self.assertFalse(fresh.ready(target, self.project, self.old, "claude"))

    def test_setup_waits_past_initial_timeout_without_stealing_focus(self):
        target = dict(self.new, agent="claude")
        for focused in (True, False):
            with self.subTest(focused=focused), \
                 patch.object(fresh, "api", return_value={"root_pane": self.boot}) as api, \
                 patch.object(fresh, "pane", return_value=target), \
                 patch.object(fresh, "origin", return_value=dict(self.old, focused=focused)), \
                 patch.object(fresh.time, "sleep"), \
                 patch.object(fresh.time, "monotonic", side_effect=[0, 1, 1, 45, 50]), \
                 patch.object(fresh, "screen_tail", side_effect=[
                     "❯ ✔ Auto (match terminal)", "❯ No, exit", "──────\n❯\n──────"]):
                self.assertEqual(fresh.start(self.old, self.project, "claude"), target)
                self.assertEqual(api.call_count, 1 + focused)
                if focused:
                    api.assert_called_with("tab", "focus", "t2")

    def test_cancelled_setup_retains_source(self):
        with patch.object(fresh, "api", return_value={"root_pane": self.boot}) as api, \
             patch.object(fresh, "pane", side_effect=[dict(self.new, agent="claude"), self.boot]), \
             patch.object(fresh, "origin", return_value=dict(self.old, focused=True)), \
             patch.object(fresh.time, "sleep"), \
             patch.object(fresh, "screen_tail", return_value="❯ No, exit"):
            with self.assertRaisesRegex(RuntimeError, "Sursa rămâne deschisă"):
                fresh.start(self.old, self.project, "claude")
            self.assertEqual(api.call_count, 2)
            api.assert_called_with("tab", "focus", "t2")

    def test_origin_accepts_each_agent_by_its_own_id(self):
        base = dict(HERDR_SESSION="brigada", HERDR_PANE_ID="p1", HERDR_WORKSPACE_ID="w", HERDR_TAB_ID="t1")
        for agent, name, other in (("codex", "CODEX_THREAD_ID", "CLAUDE_CODE_SESSION_ID"),
                                   ("claude", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID")):
            info = dict(self.old, agent=agent)
            with self.subTest(agent=agent), patch.object(fresh, "pane", return_value=info):
                for env, ok in (({name: "old"}, True), ({name: "old", other: "x"}, True),
                                ({name: "wrong"}, False), ({other: "old"}, False), ({}, False)):
                    with patch.dict(os.environ, {**base, **env}, clear=True):
                        if ok:
                            self.assertEqual(fresh.origin(), info)
                        else:
                            self.assertRaises(RuntimeError, fresh.origin)
        with patch.object(fresh, "pane", return_value=dict(self.old, agent=None, agent_session=None)), \
             patch.dict(os.environ, dict(base, CLAUDE_CODE_SESSION_ID="old"), clear=True):
            self.assertRaises(RuntimeError, fresh.origin)

    def test_claude_draft_differs_from_suggestion(self):
        rule = "\x1b[0m\x1b[38;2;136;136;136m" + "─"*20 + "\x1b[0m\r\n"
        gray = "\x1b[0m\x1b[38;2;168;168;168m❯\xa0\x1b[0m"
        for body, empty in (("", True), ("\x1b[7m \x1b[0m", True),
                            ("\x1b[2msuggestion\x1b[0m", True),
                            ("\x1b[7ms\x1b[0m\x1b[2muggestion\x1b[0m", True),
                            ("draft", False), ("\x1b[7md\x1b[0mraft", False), ("d", False),
                            ("\x1b[38;2;2;2;2mdraft\x1b[0m", False), ("\x1b[2ma\x1b[22mb", False),
                            ("\r\n  second line", False)):
            with self.subTest(body=body):
                self.assertIs(fresh.empty_claude_prompt("old\r\n" + rule + gray + body + "\r\n" + rule), empty)
        for screen in ("", "❯", rule + "❯ 1. Yes", gray + "\r\n" + rule):
            self.assertFalse(fresh.empty_claude_prompt(screen))

    def test_claude_source_closes_only_without_draft(self):
        old = dict(self.old, agent="claude", focused=False)
        rule = "─"*20 + "\n"
        for prompt, closed in (("❯\xa0\n", True), ("❯ draft\n", False)):
            def run(*args):
                return rule + prompt + rule if args[2] == "p1" else self.screen
            with self.subTest(prompt=prompt), patch.object(fresh, "origin", return_value=old), \
                 patch.object(fresh, "pane", return_value=self.new), patch.object(fresh, "run", side_effect=run), \
                 patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
                if closed:
                    fresh.finish(old, self.new, self.project)
                    api.assert_called_once_with("pane", "close", "p1")
                else:
                    self.assertRaises(RuntimeError, fresh.finish, old, self.new, self.project)
                    api.assert_not_called()

    def test_late_prompt_and_focus_do_not_abandon_handoff(self):
        old = dict(self.old, focused=True)
        target = dict(self.new, focused=False)
        with patch.object(fresh, "origin", return_value=old), \
             patch.object(fresh, "pane", side_effect=[target, target, dict(target, focused=True)]), \
             patch.object(fresh, "source_empty", side_effect=[False, True, False, True, True, True, True, True]), \
             patch.object(fresh, "screen_tail", return_value=self.screen), \
             patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
            fresh.finish(old, target, self.project)
            self.assertEqual([c.args for c in api.call_args_list],
                             [("tab", "focus", "t2"), ("pane", "close", "p1")])

    def test_new_work_while_waiting_cancels_handoff(self):
        old = dict(self.old, focused=True)
        with patch.object(fresh, "origin", side_effect=[old, old, dict(old, agent_status="working")]), \
             patch.object(fresh, "source_empty", return_value=True), \
             patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
            with self.assertRaisesRegex(RuntimeError, "sarcină nouă"):
                fresh.finish(old, self.new, self.project)
            api.assert_not_called()

    def test_target_replaced_during_focus_preserves_source(self):
        old = dict(self.old, focused=True)
        with patch.object(fresh, "source_empty", return_value=True), \
             patch.object(fresh, "origin", return_value=old), \
             patch.object(fresh, "pane", side_effect=[self.new, dict(self.new, terminal_id="changed")]), \
             patch.object(fresh, "screen_tail", return_value=self.screen), \
             patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
            with self.assertRaisesRegex(RuntimeError, "destinație s-a schimbat"):
                fresh.finish(old, self.new, self.project)
            api.assert_called_once_with("tab", "focus", "t2")

    def test_background_footer_recovers_after_more_than_two_seconds(self):
        old = dict(self.old, focused=False)
        with patch.object(fresh, "origin", return_value=old), \
             patch.object(fresh, "pane", return_value=self.new), \
             patch.object(fresh, "source_empty", return_value=True), \
             patch.object(fresh, "screen_tail", side_effect=[""]*5 + ["› Ask Codex to do anything"]*12 + [self.screen]), \
             patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
            fresh.finish(old, self.new, self.project)
            api.assert_called_once_with("pane", "close", "p1")

    def test_missing_footer_never_authorizes_close(self):
        with patch.object(fresh, "origin", return_value=dict(self.old, focused=False)), \
             patch.object(fresh, "pane", return_value=self.new), \
             patch.object(fresh, "source_empty", return_value=True), \
             patch.object(fresh, "screen_tail", return_value="› Ask Codex to do anything"), \
             patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
            with self.assertRaisesRegex(RuntimeError, "Procentul de context"):
                fresh.finish(self.old, self.new, self.project)
            api.assert_not_called()

    def test_target_wait_cancels_on_work_or_draft(self):
        for screen, status, reason in [("› draft", "idle", "conține text"),
                                       (self.screen.replace("0%", "4%"), "idle", "0%"),
                                       (self.screen, "working", "sarcină nouă")]:
            with self.subTest(reason=reason), \
                 patch.object(fresh, "origin", return_value=dict(self.old, agent_status=status)), \
                 patch.object(fresh, "pane", return_value=self.new), \
                 patch.object(fresh, "source_empty", return_value=True), \
                 patch.object(fresh, "screen_tail", side_effect=["", screen, self.screen]), \
                 patch.object(fresh.time, "sleep"):
                with self.assertRaisesRegex(RuntimeError, reason):
                    fresh.checked_target(self.old, self.new, self.project)

    def test_codex_source_typed_placeholder_is_a_draft(self):
        for prompt, expected in [("› Ask Codex to do anything", False),
                                 ("› \x1b[2mAsk Codex to do anything\x1b[0m", True),
                                 ("› draft", False)]:
            with patch.object(fresh, "run", return_value=prompt):
                self.assertEqual(fresh.source_empty(self.old), expected)

    def test_created_target_keeps_unsent_text_but_requires_own_zero_footer(self):
        for screen, closes in [("› draft\n  Context 0% used", True),
                               ("  Context 0% used\n› draft", False),
                               ("› draft\n  Context 1% used", False)]:
            with patch.object(fresh, "pane", return_value=self.new), \
                 patch.object(fresh, "origin", return_value=dict(self.old, focused=False)), \
                 patch.object(fresh, "source_empty", return_value=True), \
                 patch.object(fresh, "screen_tail", return_value=screen), \
                 patch.object(fresh.time, "sleep"), patch.object(fresh, "api") as api:
                if closes:
                    fresh.finish(self.old, self.new, self.project, created=True)
                    api.assert_called_once_with("pane", "close", "p1")
                else:
                    self.assertRaises(RuntimeError, fresh.finish, self.old, self.new, self.project, created=True)
                    api.assert_not_called()

    def test_recover_without_a_third_tab(self):
        with patch.object(fresh, "source_empty", return_value=True), \
             patch.object(fresh, "pane", return_value=self.new), \
             patch.object(fresh, "origin", return_value=dict(self.old, focused=False)), \
             patch.object(fresh, "api") as api, patch.object(fresh.time, "sleep"), \
             patch.object(fresh, "screen_tail", return_value=self.screen) as read:
            with self.assertRaises(RuntimeError):
                fresh.resume(self.old, self.project, "p2", "different")
            new = fresh.resume(self.old, self.project, "p2", "b")
            read.return_value = "› draft\n  Context 0% used"
            with self.assertRaises(RuntimeError):
                fresh.resume(self.old, self.project, "p2", "b")
            with self.assertRaises(RuntimeError):
                fresh.finish(self.old, new, self.project)
            api.assert_not_called()
            read.return_value = self.screen
            fresh.finish(self.old, new, self.project)
            api.assert_called_once_with("pane", "close", "p1")


if __name__ == "__main__":
    unittest.main()
