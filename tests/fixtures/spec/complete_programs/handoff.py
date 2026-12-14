# Hands `stamp` to code not followed in whichever program imports it.
import json

from registry import stamp

json.dumps({}, default=stamp)
