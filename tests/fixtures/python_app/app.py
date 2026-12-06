"""Small Python fixture for the live runner tests.

Every function stays deliberately simple; the runner, not the target, is under test.
"""

import os


def add(a, b):
    return a + b


async def greet(name):
    return f"hi {name}"


def raises():
    raise ValueError("boom")


def unserializable():
    return object()


def read_env(key):
    return os.environ.get(key)


class Greeter:
    def __init__(self):
        self.prefix = "hi"

    def hello(self, name):
        return f"{self.prefix} {name}"

    @staticmethod
    def static_add(a, b):
        return a + b

    @classmethod
    def class_name(cls):
        return cls.__name__
