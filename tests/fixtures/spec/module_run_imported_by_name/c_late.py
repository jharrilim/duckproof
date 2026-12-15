# A program that imports `user.py` before it configures the settings: `loader.py` reads them
# from the module the environment names, as in `a_first.py`.
from config import settings

import user

settings.configure(storage="cookie")
reveal_type(settings.storage)  # expect: Literal["cookie"]
