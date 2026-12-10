# A module first imported inside a function call, or inside a loop: its body runs there, once,
# and what the program does to it afterwards persists. infer/imports.rs `load_module` runs a
# module only at module level on the reporting pass (`can_run`); anywhere else the module is
# unknown "until it has been" run, and it is then run, from scratch, at the next module-level
# import, so everything done to it in the meantime is lost. In a loop, the silent passes see
# no module and the reported pass runs it once, so the loop's effect is one iteration.
#
# was: reveal_type `None` at line 28 and error[type::missing-attribute] at line 29
#          ("`None` has no attribute `commit`"); reveal_type `Literal[0]` at line 33 and
#          `Literal[1]` at line 38.
# Python:  reveals a Session, prints "committed", reveals 2 and 3.
#
# now: a module first imported in a call being followed runs there, as Python runs it (see
#      tests/fixtures/spec/import_system); in a loop's silent passes it is still not run, and
#      the reported pass's run of it holds nothing known.


def setup():
    # Imported here rather than at the top, to avoid an import cycle.
    import db
    db.connect()


def bump_twice():
    import counter
    counter.bump()
    counter.bump()


setup()
import db
reveal_type(db.current)            # Session
print(db.current.commit())         # committed

bump_twice()
import counter
reveal_type(counter.count)         # Literal[2]

for _ in range(3):
    import tally
    tally.bump()
reveal_type(tally.count)           # Literal[3]
