"""Sandbox probes: these functions only assert the container boundary in tests."""

import os
import socket


def write_tmp():
    with open("/tmp/fnscope-sandbox-probe", "w", encoding="utf-8") as handle:
        handle.write("ok")
    return "wrote"


def write_project():
    path = os.path.join(os.path.dirname(__file__), "sandbox-write.txt")
    try:
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("should not land")
        return "wrote"
    except OSError as error:
        return type(error).__name__


def network():
    try:
        socket.create_connection(("1.1.1.1", 80), timeout=1)
        return "connected"
    except OSError as error:
        return type(error).__name__
