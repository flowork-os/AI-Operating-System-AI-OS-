import runpy
import tempfile
import unittest
from pathlib import Path


MODULE_PATH = Path(__file__).parents[1] / "bin" / "flowork-theme-engine"
theme_engine = runpy.run_path(str(MODULE_PATH))


class WallpaperResolutionTests(unittest.TestCase):
    def test_selected_wallpaper_overrides_theme_default(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            selected = Path(temp_dir) / "selected.png"
            user_config = Path(temp_dir) / "wallpaper.conf"
            selected.touch()
            user_config.write_text(f"current={selected}\n", encoding="utf-8")

            self.assertEqual(
                theme_engine["resolve_wallpaper_path"](
                    "/theme/default.png",
                    user_config_file=str(user_config),
                ),
                str(selected),
            )

    def test_missing_selected_image_falls_back_to_theme_default(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            state = Path(temp_dir) / "current-wallpaper.path"
            state.write_text("/missing/selected.png\n", encoding="utf-8")

            self.assertEqual(
                theme_engine["resolve_wallpaper_path"](
                    "/theme/default.png",
                    state_file=str(state),
                    user_config_file=str(Path(temp_dir) / "missing-wallpaper.conf"),
                ),
                "/theme/default.png",
            )

    def test_system_state_is_used_when_user_config_is_missing(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            selected = Path(temp_dir) / "selected.png"
            state = Path(temp_dir) / "current-wallpaper.path"
            selected.touch()
            state.write_text(f"{selected}\n", encoding="utf-8")

            self.assertEqual(
                theme_engine["resolve_wallpaper_path"](
                    "/theme/default.png",
                    state_file=str(state),
                    user_config_file=str(Path(temp_dir) / "missing-wallpaper.conf"),
                ),
                str(selected),
            )


if __name__ == "__main__":
    unittest.main()
