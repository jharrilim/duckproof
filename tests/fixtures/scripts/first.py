import shared

# Checking this file with the others does not mean it runs before them.
shared.value = "set by first"
shared.items.append("added by first")
reveal_type(shared.value)
