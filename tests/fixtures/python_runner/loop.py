"""A target that never returns; the server deadline must kill it."""


def spin():
    while True:
        pass
