import builtins
import gettext

setattr(builtins, "SETTINGS_LOADED", True)
gettext.install("demo", names=["ngettext"])
builtins.__dict__["PROJECT_ROOT"] = "/srv/app"
