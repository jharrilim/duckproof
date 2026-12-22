import shared_state

ran = "imported"
if __name__ == "__main__":
    ran = "as a script"
    # Run as the program, this module changes another; imported, it does not.
    shared_state.flag = "set by the script"
