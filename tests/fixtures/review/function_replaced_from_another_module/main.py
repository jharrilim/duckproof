import appmod
appmod.load = lambda conn: "rows"
print(appmod.run(None))
