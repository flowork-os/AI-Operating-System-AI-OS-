import importlib.util
import json
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch


SCRIPT_PATH = (
    Path(__file__).resolve().parents[1]
    / "scripts"
    / "github_trending_update.py"
)
SPEC = importlib.util.spec_from_file_location("github_trending_update", SCRIPT_PATH)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError(f"could not load scraper module from {SCRIPT_PATH}")
SCRAPER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SCRAPER)


class TrendingUpdateTests(unittest.TestCase):
    def test_missing_cache_is_created_and_scraped_only_once_per_day(self):
        repository = {
            "full_name": "octocat/hello-world",
            "url": "https://github.com/octocat/hello-world",
            "description": "A test repository",
            "language": "Rust",
            "stars_today": 12,
        }
        with TemporaryDirectory() as temporary_directory:
            cache_path = Path(temporary_directory) / "new-install" / "trending.json"
            arguments = [str(SCRIPT_PATH), str(cache_path)]
            with patch.object(SCRAPER, "fetch_trending", return_value=[repository]) as fetch:
                with patch.object(SCRAPER.sys, "argv", arguments):
                    self.assertEqual(SCRAPER.main(), 0)
                fetch.assert_called_once_with()

            saved_cache = json.loads(cache_path.read_text(encoding="utf-8"))
            self.assertEqual(saved_cache["repositories"], [repository])
            self.assertIsNone(saved_cache["last_error"])

            with patch.object(
                SCRAPER,
                "fetch_trending",
                side_effect=AssertionError("same-day update must not scrape again"),
            ):
                with patch.object(SCRAPER.sys, "argv", arguments):
                    self.assertEqual(SCRAPER.main(), 0)

    def test_parses_repository_cards_from_trending_html(self):
        page = """
        <article class="Box-row">
          <h2><a href="/octocat/hello-world">hello-world</a></h2>
          <p>A sample repository &amp; description.</p>
          <span itemprop="programmingLanguage">Rust</span>
          <span>1,234 stars today</span>
        </article>
        """

        parser = SCRAPER.TrendingParser()
        parser.feed(page)

        self.assertEqual(
            parser.repositories,
            [
                {
                    "full_name": "octocat/hello-world",
                    "url": "https://github.com/octocat/hello-world",
                    "description": "A sample repository & description.",
                    "language": "Rust",
                    "stars_today": 1234,
                }
            ],
        )


if __name__ == "__main__":
    unittest.main()
