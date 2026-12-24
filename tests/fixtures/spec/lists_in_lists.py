# A list holds references to objects (3.1, "Objects, values and types"; 3.2.5.2, "Mutable sequences"): the
# lists in a list are objects like any other. Changing one is seen through every name and place that holds
# it, and making a list out of another copies the references, not what they refer to.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.

# --- Each item is its own.
table = [[1, "a"], [2, "b"]]
reveal_type(table[0][0])  # expect: Literal[1]
reveal_type(table[1][1])  # expect: Literal["b"]
reveal_type(table[-1])  # expect: list[Literal[2] | Literal["b"]]
reveal_type(len(table))  # expect: Literal[2]
first, second = table
reveal_type(second[0])  # expect: Literal[2]
[[a, b], [c, d]] = table
reveal_type(c)  # expect: Literal[2]
reveal_type([[[1]], [[2]]][1][0][0])  # expect: Literal[2]

# --- Changed through one name, seen through the other.
row = [1]
rows = [row, row, [1]]
row.append(5)
reveal_type(rows[0][1])  # expect: Literal[5]
rows[1][0] = 7
reveal_type(row[0])  # expect: Literal[7]
reveal_type(rows[0][0])  # expect: Literal[7]
reveal_type(rows[2][0])  # expect: Literal[1]
reveal_type(len(rows[2]))  # expect: Literal[1]

# --- `*` repeats the reference.
shared = [[0]] * 2
shared[0][0] = 1
reveal_type(shared[1][0])  # expect: Literal[1]
own = [[0] for _ in range(2)]
own[0][0] = 1
reveal_type(own[0][0])  # expect: Literal[1]
reveal_type(own[1][0])  # expect: Literal[0]

# --- A copy is shallow.
original = [[1], [2]]
sliced = original[:]
listed = list(original)
copied = original.copy()
added = original + [[3]]
original[0][0] = 9
reveal_type(sliced[0][0])  # expect: Literal[9]
reveal_type(listed[0][0])  # expect: Literal[9]
reveal_type(copied[0][0])  # expect: Literal[9]
reveal_type(added[0][0])  # expect: Literal[9]
reveal_type(added[2][0])  # expect: Literal[3]
original[1] = [8]
reveal_type(sliced[1][0])  # expect: Literal[2]
reveal_type(original[1][0])  # expect: Literal[8]

# --- Growing and shrinking.
stack = [[]]
stack[-1].append(1)
stack.append([2])
reveal_type(stack.pop()[0])  # expect: Literal[2]
reveal_type(stack[0][0])  # expect: Literal[1]
reveal_type(len(stack))  # expect: Literal[1]
stack.insert(0, [3])
reveal_type(stack[0][0])  # expect: Literal[3]
stack.reverse()
reveal_type(stack[0][0])  # expect: Literal[1]
stack.extend([[4]])
reveal_type(stack[2][0])  # expect: Literal[4]
del stack[0]
reveal_type(stack[0][0])  # expect: Literal[3]


# --- Changed by a function, and in a loop.
def fill(grid):
    for line in grid:
        line.append(0)


grid = [[], [1]]
fill(grid)
reveal_type(grid[0][0])  # expect: Literal[0]
reveal_type(len(grid[1]))  # expect: Literal[2]

# --- One that holds itself.
loop = [1]
loop.append(loop)
loop[1][1][0] = 2
reveal_type(loop[0])  # expect: Literal[2]


# --- Taking what is not there.
outcome = "went on"
try:
    [[1]][4]
except IndexError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    a, b, c = [[1], [2]]
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    [[1], [2]].remove([3])
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
a, b, c = [[1], [2], []]
reveal_type(b[0])  # expect: Literal[2]
