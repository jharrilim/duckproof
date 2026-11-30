count = 1


def bump():
    try:
        global count
        count = "s"
    finally:
        pass


bump()
reveal_type(count)
