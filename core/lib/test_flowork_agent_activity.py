import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "theme"))
import flowork_neural_bridge
from flowork_agent_runner import FloworkAgentRunner, _tool_activity_payload


class ToolActivityPayloadTests(unittest.TestCase):
    def test_replace_preview_is_classified_and_secrets_are_redacted(self):
        payload = _tool_activity_payload(
            {
                "tool_name": "replace_file_content",
                "parameters": {
                    "file_path": "/workspace/settings.py",
                    "target": "api_key = old-secret-value",
                    "replacement": "api_key = new-secret-value",
                },
            },
            "running",
        )

        self.assertEqual(payload["action"], "REPLACE")
        self.assertEqual(payload["morphology"], "morph-diff")
        self.assertEqual(payload["command"], "settings.py")
        self.assertEqual(payload["logs"], ["- api_key = [REDACTED]", "+ api_key = [REDACTED]"])

    def test_read_preview_comes_from_the_tool_result_and_is_bounded(self):
        payload = _tool_activity_payload(
            {
                "tool_name": "view_file",
                "parameters": {"AbsolutePath": "/workspace/main.rs"},
            },
            "done",
            {
                "type": "tool_result",
                "content": [{"type": "text", "text": "fn main() {}\nlet a = 1;\nlet b = 2;\nlet c = 3;"}],
            },
        )

        self.assertEqual(payload["action"], "READ")
        self.assertEqual(payload["morphology"], "morph-laser")
        self.assertEqual(payload["command"], "main.rs")
        self.assertEqual(
            payload["logs"],
            ["fn main() {}", "let a = 1;", "let b = 2;", "let c = 3;"],
        )
        self.assertEqual(payload["agent_activity"]["status"], "done")

    def test_edit_preview_keeps_code_indentation_and_redacts_values(self):
        payload = _tool_activity_payload(
            {
                "tool_name": "write_file",
                "parameters": {
                    "file_path": "/workspace/app.py",
                    "content": "def run():\n    api_key = hidden-secret\n    return True",
                },
            },
            "running",
        )

        self.assertEqual(
            payload["agent_activity"]["logs"],
            [
                "+ def run():",
                "+     api_key = [REDACTED]",
                "+     return True",
            ],
        )

    def test_last_activity_survives_idle_neural_state_updates(self):
        tool_event = {
            "type": "tool_use",
            "tool_name": "view_file",
            "parameters": {"file_path": "/workspace/main.rs"},
        }
        tool_result = {
            "type": "tool_result",
            "output": "fn main() {\n    println!(\"ready\");\n}",
        }

        with tempfile.TemporaryDirectory() as directory:
            state_path = Path(directory) / "neural-state.json"
            with patch.object(flowork_neural_bridge, "STATE_FILE", str(state_path)):
                runner = FloworkAgentRunner()
                runner.begin_tool_activity(tool_event)
                runner.complete_tool_activity(tool_result)
                self.assertTrue(flowork_neural_bridge.set_neural_state("idle", status="idle"))

            state = json.loads(state_path.read_text(encoding="utf-8"))
            self.assertEqual(state["state"], "idle")
            self.assertEqual(state["agent_activity"]["status"], "done")
            self.assertEqual(
                state["agent_activity"]["logs"],
                ['fn main() {', '    println!("ready");', "}"],
            )

    def test_screenshot_running_state_uses_camera_activity(self):
        payload = _tool_activity_payload(
            {
                "tool_name": "take_screenshot",
                "parameters": {"target": "active"},
            },
            "running",
        )

        self.assertEqual(payload["action"], "SCREENSHOT")
        self.assertEqual(payload["morphology"], "morph-camera")
        self.assertEqual(payload["logs"], ["CAPTURING ACTIVE"])
        self.assertEqual(payload["status"], "running")


if __name__ == "__main__":
    unittest.main()
