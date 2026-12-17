import json
import unittest
from datetime import datetime
from decimal import Decimal
from enum import Enum
from pathlib import Path
from uuid import UUID

from pockettrace_capture import encode_value, is_sensitive_name, is_sensitive_value


class Color(Enum):
    RED = 1


metaclass_calls = []


class RecordingMeta(type):
    def __eq__(cls, other):
        metaclass_calls.append("eq")
        return False

    def __hash__(cls):
        metaclass_calls.append("hash")
        return 1

    def __getattribute__(cls, name):
        if name in ("__module__", "__qualname__", "__mro__", "__bases__", "__dict__"):
            metaclass_calls.append(name)
        return type.__getattribute__(cls, name)


class MetaclassHostile(metaclass=RecordingMeta):
    pass


class Hostile:
    def __repr__(self):
        raise AssertionError("repr ran")

    def __getattr__(self, name):
        raise AssertionError("getattr ran")


class HostileList(list):
    def __iter__(self):
        raise AssertionError("iter ran")

    def __len__(self):
        raise AssertionError("len ran")


class HostileDict(dict):
    def items(self):
        raise AssertionError("items ran")

    def __iter__(self):
        raise AssertionError("iter ran")


class HostileString(str):
    def __str__(self):
        raise AssertionError("str ran")

    def __len__(self):
        raise AssertionError("len ran")


class HostileDecimal(Decimal):
    def __str__(self):
        raise AssertionError("str ran")


class CaptureValuesTests(unittest.TestCase):
    def test_pass_through_and_containers(self):
        data = {"a": [None, True, 2, 1.5, "x"], "b": ("y",)}
        self.assertEqual(encode_value(data), {"a": [None, True, 2, 1.5, "x"], "b": ["y"]})

    def test_tags_and_limits(self):
        self.assertEqual(encode_value("x" * 257)["$pt"], "str")
        encoded_set = encode_value(set((1,)))
        encoded_frozenset = encode_value(frozenset((1,)))
        encoded_bytes = encode_value(b"x")
        self.assertEqual((encoded_set["type"], encoded_set["len"]), ("builtins.set", 1))
        self.assertEqual((encoded_frozenset["type"], encoded_frozenset["len"]), ("builtins.frozenset", 1))
        self.assertEqual((encoded_bytes["type"], encoded_bytes["len"]), ("builtins.bytes", 1))
        self.assertTrue(encode_value(Path("/tmp/x"))["type"].endswith("Path"))
        self.assertNotIn("text", encode_value(Path("/tmp/x")))
        self.assertEqual(encode_value([*range(21)])[-1], {"$pt": "more", "n": 1})
        self.assertEqual(encode_value({1: "x"})["$pt"], "map")
        self.assertEqual(encode_value({"$pt": "x"})["$pt"], "map")
        self.assertEqual(encode_value([[[[[1]]]]])[0][0][0][0], {"$pt": "depth"})

    def test_allowlisted_text_and_utf8(self):
        for value in (Decimal("10.00"), datetime(2020, 1, 1), UUID(int=1), Color.RED, float("inf"), 2**60):
            self.assertIn("text", encode_value(value))
        self.assertEqual(encode_value(2**60 + 1)["$pt"], "obj")
        json.dumps(encode_value("\ud800"), ensure_ascii=False).encode("utf-8")
        json.dumps(encode_value(10**5000), ensure_ascii=False).encode("utf-8")

    def test_hostile_and_sensitive(self):
        self.assertEqual(encode_value(Hostile())["$pt"], "obj")
        for key in ("api_key", "Password", "X-Auth", "ssn", "access key", "passphrase"):
            self.assertTrue(is_sensitive_name(key), key)
        for key in ("author", "class_name"):
            self.assertFalse(is_sensitive_name(key), key)
        for text in ("Bearer x", "Authorization: x", "postgres://u:p@h/db"):
            self.assertTrue(is_sensitive_value(text), text)
        self.assertFalse(is_sensitive_value("https://example.com/a@b"))

    def test_hostile_builtin_subclasses_are_not_read(self):
        for value in (HostileList([1]), HostileDict(a=1), HostileString("x"), HostileDecimal("1.0")):
            self.assertEqual(encode_value(value)["$pt"], "obj")

    def test_full_redaction_lists_and_nested_keys(self):
        for key in ("password", "passwd", "pwd", "token", "secret", "apikey", "authorization",
                    "cookie", "email", "bearer", "credential", "privatekey", "session", "jwt",
                    "passphrase", "accesskey", "auth", "xauth", "ssn"):
            self.assertTrue(is_sensitive_name(key), key)
        self.assertEqual(encode_value({"Password": "hidden"}), {"Password": {"$pt": "redacted"}})

    def test_type_names_and_integer_text_limit(self):
        for value, expected in ((10**39, True), (10**40, False)):
            encoded = encode_value(value)
            self.assertEqual("text" in encoded, expected)
        self.assertEqual(encode_value(1.0), 1.0)
        self.assertEqual(encode_value(set())["type"], "builtins.set")
        self.assertEqual(encode_value(1 << 54)["type"], "builtins.int")
        self.assertEqual(encode_value(datetime(2020, 1, 1))["type"], "datetime.datetime")
        self.assertEqual(encode_value(Decimal("1"))["type"], "decimal.Decimal")
        self.assertEqual(encode_value(UUID(int=1))["type"], "uuid.UUID")

    def test_metaclass_hooks_do_not_run(self):
        metaclass_calls.clear()
        self.assertEqual(encode_value(MetaclassHostile())["$pt"], "obj")
        self.assertEqual(metaclass_calls, [])

    def test_surrogate_dictionary_keys_are_json_safe(self):
        value = encode_value({"\ud800": 1})
        json.dumps(value, ensure_ascii=False).encode("utf-8")

    def test_field_budget_keeps_useful_values_and_marks_remainder(self):
        matrix = {"m": [[column + row for column in range(20)] for row in range(20)]}
        encoded_matrix = encode_value(matrix)
        self.assertEqual(encoded_matrix, matrix)
        order = {"order": {"items": [{"sku": f"s{i}", "qty": i} for i in range(5)],
                           "customer": {"name": "Ana", "vip": True, "address": "a" * 197,
                                        "note": "b" * 200, "city": "Ottawa", "country": "Canada"}}}
        self.assertEqual(len(json.dumps(order, separators=(",", ":")).encode("utf-8")), 618)
        encoded_order = encode_value(order)
        self.assertEqual(encoded_order, order)
        for encoded in (encoded_matrix, encoded_order):
            packed = json.dumps(encoded, ensure_ascii=False).encode("utf-8")
            self.assertLessEqual(len(packed), 16 * 1024)

        params = {f"p{i}": "v" * 1000 for i in range(40)}
        encoded_params = encode_value(params)
        self.assertGreaterEqual(len(encoded_params["items"]), 15)
        self.assertLessEqual(len(encoded_params["items"]), 20)
        self.assertEqual(encoded_params["more"], 40 - len(encoded_params["items"]))
        large_kwargs = {f"key{i}": "x" * 500 for i in range(100)}
        encoded_kwargs = encode_value(large_kwargs)
        self.assertEqual(len(encoded_kwargs["items"]), 20)
        self.assertEqual([pair[0] for pair in encoded_kwargs["items"]],
                         [f"key{i}" for i in range(20)])
        self.assertEqual(encoded_kwargs["more"], 80)
        for encoded in (encoded_params, encoded_kwargs):
            packed = json.dumps(encoded, ensure_ascii=False).encode("utf-8")
            self.assertLessEqual(len(packed), 16 * 1024)


if __name__ == "__main__":
    unittest.main()
