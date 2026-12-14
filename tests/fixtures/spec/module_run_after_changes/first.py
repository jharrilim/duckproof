# A program of its own that imports the models into an empty registry.
import models
from registry import REGISTRY

reveal_type(len(REGISTRY.models))  # expect: Literal[1]
