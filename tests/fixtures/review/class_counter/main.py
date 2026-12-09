from fields import Counted, Guarded

reveal_type(Counted(1).n)  # Literal[1]
reveal_type(Guarded(2).n)  # Unknown
