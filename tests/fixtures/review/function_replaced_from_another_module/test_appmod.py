from unittest import mock
import appmod
with mock.patch("appmod.load", return_value="rows"):
    print(appmod.run(None))
@mock.patch.object(appmod, "load", return_value="rows2")
def test(m):
    return appmod.run(None)
print(test())
