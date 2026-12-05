import importlib.util
import unittest
from pathlib import Path


MODULE_PATH = Path(__file__).with_name("flowork-wallpaper-settings.py")
SPEC = importlib.util.spec_from_file_location("flowork_wallpaper_settings", MODULE_PATH)
wallpaper_settings = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(wallpaper_settings)


class XfceWallpaperPropertiesTests(unittest.TestCase):
    def test_uses_existing_xfce_workspace_properties(self):
        configured = [
            "/backdrop/screen0/monitorHDMI-0/workspace0/last-image",
            "/backdrop/screen0/monitorHDMI-0/workspace1/last-image",
            "/backdrop/screen0/monitorHDMI-0/workspace0/image-style",
        ]

        self.assertEqual(
            wallpaper_settings.xfce_wallpaper_properties(configured, ""),
            [
                "/backdrop/screen0/monitorHDMI-0/workspace0/last-image",
                "/backdrop/screen0/monitorHDMI-0/workspace1/last-image",
            ],
        )

    def test_creates_properties_for_connected_monitors_when_unconfigured(self):
        xrandr_output = """\
DP-0 disconnected
HDMI-0 connected 2560x1080+0+0
DP-1 connected 1920x1080+2560+0
"""

        self.assertEqual(
            wallpaper_settings.xfce_wallpaper_properties([], xrandr_output),
            [
                "/backdrop/screen0/monitorHDMI-0/workspace0/last-image",
                "/backdrop/screen0/monitorDP-1/workspace0/last-image",
            ],
        )


if __name__ == "__main__":
    unittest.main()
