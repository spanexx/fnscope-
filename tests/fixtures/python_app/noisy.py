"""Noisy target: every common stdout path must stay out of the JSON envelope."""

import os
import sys


def shout(value):
    print("noise from print")
    sys.stdout.write("noise from sys.stdout\n")
    sys.stdout.flush()
    os.write(1, b"noise from fd 1\n")
    return value.upper()
