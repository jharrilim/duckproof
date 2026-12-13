# Hands what the registry holds to the standard library as it is imported.
import pickle

from registry import box

box.settings = "archived"
archived = pickle.dumps(box)
