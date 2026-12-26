import unittest
from worker import total


class Sales(unittest.TestCase):
    def test_sales(self):
        self.assertEqual(total([20, 22]), 42)
