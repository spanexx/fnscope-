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


class NeedsFactor:
    """A receiver whose constructor needs an argument; live calls must say so."""

    def __init__(self, factor):
        self.factor = factor

    def scale(self, value):
        return value * self.factor


class Alpha:
    """Shares the method name `run` with Beta; class_name disambiguates."""

    def run(self):
        return "alpha"


class Beta:
    """Shares the method name `run` with Alpha; class_name disambiguates."""

    def run(self):
        return "beta"


from dataclasses import dataclass


@dataclass
class Box:
    value: int


def make_box(value):
    return Box(value)


class Counter:
    """Stateful fixture for workspace.invokeFn method sequences."""

    def __init__(self, start=0):
        self.value = start

    def add(self, amount):
        self.value += amount
        return self.value

    def read(self):
        return self.value
