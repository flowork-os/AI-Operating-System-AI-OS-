import importlib.util
import json
import os
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch


SCRIPT_PATH = (
    Path(__file__).resolve().parents[1]
    / "scripts"
    / "crypto_prices_update.py"
)
SPEC = importlib.util.spec_from_file_location("crypto_prices_update", SCRIPT_PATH)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError(f"could not load updater module from {SCRIPT_PATH}")
UPDATER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(UPDATER)


COINS = [
    {
        "id": f"coin-{rank}",
        "symbol": f"c{rank}",
        "name": f"Coin {rank}",
        "market_cap": 6000 - rank * 1000,
        "market_cap_rank": rank,
        "current_price": 100.0 - rank,
        "change_24h": None if rank == 5 else float(rank),
    }
    for rank in range(1, 6)
]


class CryptoPriceUpdateTests(unittest.TestCase):
    def test_orders_top_coins_by_market_cap(self):
        response = json.dumps(list(reversed(COINS)))

        coins = UPDATER.parse_market_data(response)

        self.assertEqual(len(coins), 5)
        self.assertEqual(coins[0]["id"], "coin-1")
        self.assertEqual(coins[-1]["id"], "coin-5")
        self.assertIsNone(coins[-1]["change_24h"])

    def test_missing_json_fetches_and_persists_hourly_snapshot(self):
        with TemporaryDirectory() as temporary_directory:
            cache_path = Path(temporary_directory) / "new-install" / "crypto.json"
            environment = {"FLOWORK_CRYPTO_PRICES_OUTPUT": str(cache_path)}
            with patch.dict(os.environ, environment):
                with patch.object(UPDATER, "fetch_market_data", return_value=COINS) as fetch:
                    self.assertEqual(UPDATER.main(), 0)
                    fetch.assert_called_once_with()

                saved = json.loads(cache_path.read_text(encoding="utf-8"))
                self.assertEqual(saved["coins"], COINS)
                self.assertEqual(saved["next_update_epoch"] - saved["attempted_at_epoch"], 3600)
                self.assertIsNone(saved["last_error"])

                with patch.object(
                    UPDATER,
                    "fetch_market_data",
                    side_effect=AssertionError("hourly update must wait for its deadline"),
                ):
                    self.assertEqual(UPDATER.main(), 0)

    def test_failed_hourly_fetch_keeps_last_prices_and_sets_next_attempt(self):
        with TemporaryDirectory() as temporary_directory:
            cache_path = Path(temporary_directory) / "crypto.json"
            previous = {
                "attempted_at_epoch": 100,
                "next_update_epoch": 0,
                "updated_at": "2026-12-11T19:00:00+00:00",
                "last_error": None,
                "coins": COINS,
            }
            cache_path.write_text(json.dumps(previous), encoding="utf-8")
            environment = {"FLOWORK_CRYPTO_PRICES_OUTPUT": str(cache_path)}
            with patch.dict(os.environ, environment):
                with patch.object(UPDATER.time, "time", return_value=2000):
                    with patch.object(
                        UPDATER,
                        "fetch_market_data",
                        side_effect=OSError("network unavailable"),
                    ):
                        self.assertEqual(UPDATER.main(), 1)

            saved = json.loads(cache_path.read_text(encoding="utf-8"))
            self.assertEqual(saved["coins"], COINS)
            self.assertEqual(saved["updated_at"], previous["updated_at"])
            self.assertEqual(saved["last_error"], "network unavailable")
            self.assertEqual(saved["next_update_epoch"], 5600)


if __name__ == "__main__":
    unittest.main()
