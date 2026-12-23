import unittest
from score_discovery import score


class TestScore(unittest.TestCase):
    def test_missing_data_and_errors(self):
        rows = [
            dict(
                id=str(i),
                domain="test",
                status="ok",
                preferred="model",
                useful=True,
                preserved=2,
                constraints=2,
                reversal=False,
                fabrication=False,
                repeat=False,
                irrelevant=False,
                false_confirmation=False,
                missed_question=False,
            )
            for i in range(40)
        ]
        self.assertTrue(score(rows)["numeric_targets_met"])
        self.assertFalse(score(rows[1:])["numeric_targets_met"])
        rows[1]["status"] = "timeout"
        self.assertEqual(score(rows)["totals"]["useful"], 39)
        rows[2]["reversal"] = True
        self.assertFalse(score(rows)["numeric_targets_met"])
        with self.assertRaises(ValueError):
            score(rows + [rows[0]])


if __name__ == "__main__":
    unittest.main()
