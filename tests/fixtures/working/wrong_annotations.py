# the annotation is wrong
from __future__ import annotations
import http.client
class Headers:
    def __init__(self): self.d = {}
    def __getattr__(self, n): return 1
class Resp: headers = Headers()
def f(r: http.client.HTTPResponse): return r.headers.lowerr_items
f(Resp())
def g(v: dict): return v.iterrowz
g(Headers())
