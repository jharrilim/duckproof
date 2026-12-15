# Uses the functions of `makers`, as it is imported: what they close over is changed where
# they declare it `nonlocal`, or is an object they change.
import json

import makers

makers.make()
makers.add("one")
makers.use()
makers.switch.flip()
makers.read_twice()
makers.text("Text")


# Handed to code not followed, which may call it at any time.
def describe(value):
    return makers.handler(value)


json.dumps({}, default=makers.handler)
json.dumps({}, default=makers.known_to_outside)
json.dumps({}, default=describe)
