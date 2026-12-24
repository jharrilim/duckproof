# What a list of lists holds, followed as what a list of anything else holds.
def cell(table, row, column):
    return table[row][column]


cell([[1, 2], [3, 4]], 1, 1)
cell([[1, 2], [3, 4]], 2, 0)
cell([[1, 2], [3, 4]], 0, 2)


def pairs():
    for name, value in [["a", 1], ["b"]]:
        print(name, value)


def three():
    a, b, c = [[1], [2]]
    return a


def added():
    rows = [[1], ["2"]]
    return rows[0][0] + rows[1][0]


def grown():
    rows = [[]]
    rows[0].append(1)
    return rows[0][1]
