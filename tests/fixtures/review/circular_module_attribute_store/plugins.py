import app

app.registry = {}
app.registry["csv"] = object()
ALL = sorted(app.registry)
