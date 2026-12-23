import abc, threading, enum, collections, functools, html.parser, logging, unittest, typing, dataclasses, argparse, json, queue, socketserver
class P:
    __slots__ = ("_v", "__m")
    @property
    def v(self): return self._v
    @v.setter
    def v(self, n): self._v = n
    def __init__(self): self.v = 1; self.__m = 2
    def go(self): return self.v + self.__m
P().go()
class A1:
    __slots__ = "one"
    def put(self): self.two = 2; return self.two
class B1(A1):
    __slots__ = ("two",)
B1().put()
class D1(A1): pass
D1().put()
class Des:
    def __set__(self, o, v): pass
    def __get__(self, o, t=None): return 1
class H:
    __slots__ = ()
    d = Des()
    def go(self): self.d = 3; return self.d
H().go()
class G:
    __slots__ = ("x", "__dict__")
    def go(self): self.y = 3; return self.y
G().go()
class T:
    __slots__ = ("x",)
    def go(self):
        try: self.y = 1
        except AttributeError: return 0
T().go()
class Ab(abc.ABC):
    __slots__ = ("q",)
    def go(self): self.q = 1; return self.q
class Ab2(Ab):
    def go(self): self.zz = 1; return self.zz
Ab2().go()
class Th(threading.Thread):
    def run(self): self.out = self.name, self.daemon, self.ident
t = Th(); t.start(); t.join(); t.out
class Er(Exception):
    def go(self): return self.args, self.with_traceback, self.__cause__
Er(1).go()
class Os(OSError):
    def go(self): return self.errno, self.strerror, self.filename
Os(1, "a").go()
class Od(collections.OrderedDict):
    def go(self): self.update(a=1); return self.items(), self.move_to_end
Od().go()
class Hp(html.parser.HTMLParser):
    def handle_starttag(self, tag, attrs): self.t = tag, self.rawdata, self.offset, self.lasttag
h = Hp(); h.feed("<a>"); h.t
class Lh(logging.Handler):
    def emit(self, r): self.r = self.formatter, self.level, self.filters, self.lock
Lh().emit(None)
class Co(enum.Enum):
    R = 1
    def go(self): return self.name, self.value, self.R
Co.R.go()
class Nt(typing.NamedTuple):
    a: int
    def go(self): return self.a, self._fields
Nt(1).go()
class Q(queue.Queue):
    def _init(self, m): self.queue = []; self.mm = self.maxsize
    def go(self): return self.queue, self.mutex, self.unfinished_tasks, self.mm
Q().go()
class Ac(argparse.Action):
    def __call__(self, p, ns, v, o=None): return self.dest, self.nargs, self.option_strings
Ac(["-a"], "a")(None, None, None)
class Js(json.JSONEncoder):
    def default(self, o): return self.indent, self.skipkeys, self.item_separator
Js().default(1)
class Pr(property):
    def go(self): return self.fget, self.fset
Pr().go()
class Pa(functools.partial):
    def go(self): return self.func, self.args, self.keywords
Pa(len).go()
class St(str):
    def go(self): return self.upper(), self.isascii()
St("a").go()
class Tc(unittest.TestCase):
    def test_a(self): self.assertEqual(1, 1); self.id(); self.maxDiff; self.failureException
Tc("test_a").test_a()
class Bc(threading.local):
    def go(self): self.kk = 1; return self.kk
Bc().go()
class Meta(type):
    def go(cls): return cls.mro(), cls.reg
class W(metaclass=Meta): reg = 1
W.go()
@dataclasses.dataclass
class Dc:
    __slots__ = ("a",)
    a: int
    def go(self): return self.a
Dc(1).go()
