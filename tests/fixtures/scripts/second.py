import shared

# This file never imports `first`, so it cannot rely on what `first` did to `shared`.
reveal_type(shared.value)
reveal_type(shared.items)
shared.value + 1
