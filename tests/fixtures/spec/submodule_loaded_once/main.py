# 5.4.2: loading a submodule binds it in its package. Importing it again finds it in `sys.modules` and
# binds nothing there, so a name the package has given to something else since stays that.
import kit

reveal_type(kit.part.made)  # expect: Literal["part"]
reveal_type(kit.part.whose)  # expect: Literal["part"]
reveal_type(kit.part.tools)  # expect: Literal["kit's"]
