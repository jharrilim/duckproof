Run: duckproof check .          (from this directory)
     cd b && python3 main.py  (with reveal_type defined)
b/main.py imports its sibling b/util.py (value = "b"); duckproof resolves `util` to a/util.py
(value = 1) because both files get the module name `util` and the first one wins.
duckproof: Literal[1]     python: 'b'
