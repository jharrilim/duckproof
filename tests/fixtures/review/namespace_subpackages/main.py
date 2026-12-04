# A subpackage without `__init__.py` (a namespace package, valid since Python 3.3).
# duckproof takes a module's name from its path starting at the nearest directory without an
# `__init__.py` (the docs, "Getting started"; the project index), so `app/handlers/email.py` becomes the
# top-level module `email`. Since the fifth set of checks (missing names and attributes of
# project modules) this is a false error in three ways:
#
# was: error[import::missing-name] at app/mailer.py:2 and main.py:13 (`app` does not
#          define `handlers`); error[type::missing-attribute] at app/mailer.py:7
#          (`module[email]` has no attribute `message_from_string`: the project file shadows
#          the standard library); error[type::missing-attribute] at main.py:18 (`module[app]`
#          has no attribute `handlers`).
# Python:  prints "hi", ('sent hi', 'sent again'), 'sent x'.
from app import handlers
import app.handlers.email
from app import mailer
print(mailer.parse("Subject: hi\n\nbody")["Subject"])
print(mailer.notify())
print(app.handlers.email.send("x"))
