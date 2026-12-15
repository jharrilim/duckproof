# An exception ends whatever raised it, as the language reference defines it (4.3, 6.16, 7, 8.4):
# where evaluating an expression raises, nothing after it in the statement runs. What is written
# to its right is not evaluated, nothing is assigned, a compound statement's body is not entered,
# and the `else` of a `try` is skipped. What was done before it in the statement stays done.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
class R(object):
    def get(self, app, name):
        raise LookupError("no")

    def one(self, app):
        raise LookupError("no")


def raises(*args, **kwargs):
    raise LookupError("no")


def two(a, b):
    raise LookupError("no")


r = R()
pair = ("a", "b")


def star_method(log):
    got = r.get(*pair)
    log.append("x")


def star_function(log):
    got = two(*pair)
    log.append("x")


def star_expr(log):
    two(*pair)
    log.append("x")


def star_param(log, key=pair):
    got = two(*key)
    log.append("x")


def kw(log):
    got = two(**{"a": 1, "b": 2})
    log.append("x")


def plain(log):
    got = r.get("a", "b")
    log.append("x")


def star_else(log):
    try:
        got = two(*pair)
    except LookupError:
        pass
    else:
        log.append("x")


def star_args(log):
    got = raises(*pair)
    log.append("x")


def in_if(log):
    if raises():
        log.append("in if")
    log.append("x")


def in_not(log):
    if not raises():
        log.append("in if")
    log.append("x")


def in_while(log):
    while raises():
        log.append("in while")
    log.append("x")


def in_for(log):
    for item in raises():
        log.append("in for")
    log.append("x")


def in_with(log):
    with raises():
        log.append("in with")
    log.append("x")


def in_return(log):
    try:
        return raises()
    finally:
        log.append("finally")


def in_assert(log):
    assert raises()
    log.append("x")


def in_and(log):
    raises() and log.append("and")
    log.append("x")


def in_cond(log):
    got = 1 if raises() else 2
    log.append("x")


def in_comp(log):
    got = [1 for x in raises()]
    log.append("x")


def in_comp_if(log):
    got = [1 for x in [1] if raises()]
    log.append("x")


def in_sub(log):
    log[raises()] = 1
    log.append("x")


def in_aug(log):
    n = 1
    n += raises()
    log.append("x")


def in_del(log):
    del log[raises()]
    log.append("x")


def in_binop(log):
    got = 1 + raises()
    log.append("x")


def in_compare(log):
    got = raises() == 1
    log.append("x")


def in_unpack(log):
    a, b = raises()
    log.append("x")


def in_attr(log):
    got = raises().name
    log.append("x")


def in_fstring(log):
    got = "%s" % raises()
    log.append("x")


def in_list(log):
    got = [raises()]
    log.append("x")


def in_raise(log):
    raise raises()
    log.append("x")


def in_default(log):
    def inner(a=raises()):
        pass
    log.append("x")


def in_lambda_call(log):
    got = (lambda: raises())()
    log.append("x")


class Raising(object):
    @property
    def prop(self):
        raise LookupError("no")

    def __getitem__(self, key):
        raise LookupError("no")

    def __add__(self, other):
        raise LookupError("no")

    def __neg__(self):
        raise LookupError("no")

    def __eq__(self, other):
        raise LookupError("no")

    def __lt__(self, other):
        raise LookupError("no")

    def __enter__(self):
        raise LookupError("no")

    def __exit__(self, *exc):
        return True

    def __init__(self, fails=False):
        if fails:
            raise LookupError("no")


raising = Raising()


def by_property(log):
    got = raising.prop
    log.append("x")


def by_getitem(log):
    got = raising["key"]
    log.append("x")


def by_add(log):
    got = raising + 1
    log.append("x")


def by_neg(log):
    got = -raising
    log.append("x")


def by_eq(log):
    if raising == 1:
        log.append("in if")
    log.append("x")


def by_lt(log):
    if raising < 1:
        log.append("in if")
    log.append("x")


def by_enter(log):
    with raising:
        log.append("in with")
    log.append("x")


def by_init(log):
    got = Raising(True)
    log.append("x")


def later_argument(log):
    two(raises(), log.append("later"))


def later_item(log):
    got = (raises(), log.append("later"))


def later_key(log):
    got = {raises(): log.append("later")}


def later_operand(log):
    got = raises() + log.append("later")


def as_item(log):
    log.append((1, raises()))


def in_class_body(log):
    class Made(object):
        field = raises()
        log.append("in class")

    log.append("x")


def in_bases(log):
    class Made(raises()):
        log.append("in class")

    log.append("x")


def in_decorator(log):
    @raises()
    def inner():
        pass

    log.append("x")


def in_elif(log):
    if not pair:
        pass
    elif raises():
        log.append("in elif")
    log.append("x")


class RaisingMore(object):
    @property
    def prop(self):
        return 1

    @prop.setter
    def prop(self, value):
        raise LookupError("no")

    @prop.deleter
    def prop(self):
        raise LookupError("no")

    def __setitem__(self, key, value):
        raise LookupError("no")

    def __delitem__(self, key):
        raise LookupError("no")

    def __contains__(self, item):
        raise LookupError("no")

    def __bool__(self):
        raise LookupError("no")

    __nonzero__ = __bool__

    def __len__(self):
        raise LookupError("no")

    def __call__(self):
        raise LookupError("no")

    def __iter__(self):
        raise LookupError("no")

    def __iadd__(self, other):
        raise LookupError("no")

    def __str__(self):
        raise LookupError("no")


class RaisingMeta(type):
    def __new__(mcs, name, bases, namespace):
        raise LookupError("no")


more = RaisingMore()


def by_setter(log):
    more.prop = 1
    log.append("x")


def by_deleter(log):
    del more.prop
    log.append("x")


def by_setitem(log):
    more["key"] = 1
    log.append("x")


def by_delitem(log):
    del more["key"]
    log.append("x")


def by_contains(log):
    got = 1 in more
    log.append("x")


def by_bool(log):
    if more:
        log.append("in if")
    log.append("x")


def by_not(log):
    got = not more
    log.append("x")


def by_len(log):
    got = len(more)
    log.append("x")


def by_call(log):
    got = more()
    log.append("x")


def by_iter(log):
    for item in more:
        log.append("in for")
    log.append("x")


def by_list(log):
    got = list(more)
    log.append("x")


def by_unpacking(log):
    a, b = more
    log.append("x")


def by_iadd(log):
    got = more
    got += 1
    log.append("x")


def by_str(log):
    got = str(more)
    log.append("x")


def by_decorator(log):
    @raises
    def inner():
        pass

    log.append("x")


def by_class_decorator(log):
    @raises
    class Made(object):
        pass

    log.append("x")


def by_metaclass(log):
    class Made(metaclass=RaisingMeta):
        pass

    log.append("x")


def by_getattr(log):
    got = getattr(raising, "prop")
    log.append("x")


def by_next_function(log):
    got = next(iter(more))
    log.append("x")


def by_map_key(log):
    got = sorted([2, 1], key=raises)
    log.append("x")


def run(function):
    log = []
    try:
        function(log)
    except LookupError:
        pass
    return len(log)


reveal_type(run(star_method))  # expect: Literal[0]
reveal_type(run(star_function))  # expect: Literal[0]
reveal_type(run(star_expr))  # expect: Literal[0]
reveal_type(run(star_param))  # expect: Literal[0]
reveal_type(run(kw))  # expect: Literal[0]
reveal_type(run(plain))  # expect: Literal[0]
reveal_type(run(star_else))  # expect: Literal[0]
reveal_type(run(star_args))  # expect: Literal[0]
reveal_type(run(in_if))  # expect: Literal[0]
reveal_type(run(in_not))  # expect: Literal[0]
reveal_type(run(in_while))  # expect: Literal[0]
reveal_type(run(in_for))  # expect: Literal[0]
reveal_type(run(in_with))  # expect: Literal[0]
reveal_type(run(in_return))  # expect: Literal[1]
reveal_type(run(in_assert))  # expect: Literal[0]
reveal_type(run(in_and))  # expect: Literal[0]
reveal_type(run(in_cond))  # expect: Literal[0]
reveal_type(run(in_comp))  # expect: Literal[0]
reveal_type(run(in_comp_if))  # expect: Literal[0]
reveal_type(run(in_sub))  # expect: Literal[0]
reveal_type(run(in_aug))  # expect: Literal[0]
reveal_type(run(in_del))  # expect: Literal[0]
reveal_type(run(in_binop))  # expect: Literal[0]
reveal_type(run(in_compare))  # expect: Literal[0]
reveal_type(run(in_unpack))  # expect: Literal[0]
reveal_type(run(in_attr))  # expect: Literal[0]
reveal_type(run(in_fstring))  # expect: Literal[0]
reveal_type(run(in_list))  # expect: Literal[0]
reveal_type(run(in_raise))  # expect: Literal[0]
reveal_type(run(in_default))  # expect: Literal[0]
reveal_type(run(in_lambda_call))  # expect: Literal[0]
reveal_type(run(by_property))  # expect: Literal[0]
reveal_type(run(by_getitem))  # expect: Literal[0]
reveal_type(run(by_add))  # expect: Literal[0]
reveal_type(run(by_neg))  # expect: Literal[0]
reveal_type(run(by_eq))  # expect: Literal[0]
reveal_type(run(by_lt))  # expect: Literal[0]
reveal_type(run(by_enter))  # expect: Literal[0]
reveal_type(run(by_init))  # expect: Literal[0]
reveal_type(run(later_argument))  # expect: Literal[0]
reveal_type(run(later_item))  # expect: Literal[0]
reveal_type(run(later_key))  # expect: Literal[0]
reveal_type(run(later_operand))  # expect: Literal[0]
reveal_type(run(as_item))  # expect: Literal[0]
reveal_type(run(in_class_body))  # expect: Literal[0]
reveal_type(run(in_bases))  # expect: Literal[0]
reveal_type(run(in_decorator))  # expect: Literal[0]
reveal_type(run(in_elif))  # expect: Literal[0]
reveal_type(run(by_setter))  # expect: Literal[0]
reveal_type(run(by_deleter))  # expect: Literal[0]
reveal_type(run(by_setitem))  # expect: Literal[0]
reveal_type(run(by_delitem))  # expect: Literal[0]
reveal_type(run(by_contains))  # expect: Literal[0]
reveal_type(run(by_bool))  # expect: Literal[0]
reveal_type(run(by_not))  # expect: Literal[0]
reveal_type(run(by_len))  # expect: Literal[0]
reveal_type(run(by_call))  # expect: Literal[0]
reveal_type(run(by_iter))  # expect: Literal[0]
reveal_type(run(by_list))  # expect: Literal[0]
reveal_type(run(by_unpacking))  # expect: Literal[0]
reveal_type(run(by_iadd))  # expect: Literal[0]
reveal_type(run(by_str))  # expect: Literal[0]
reveal_type(run(by_decorator))  # expect: Literal[0]
reveal_type(run(by_class_decorator))  # expect: Literal[0]
reveal_type(run(by_metaclass))  # expect: Literal[0]
reveal_type(run(by_getattr))  # expect: Literal[0]
reveal_type(run(by_next_function))  # expect: Literal[0]
reveal_type(run(by_map_key))  # expect: Literal[0]


# --- What the statement did before it raised stays done.
def earlier_argument(log):
    two(log.append("earlier"), raises())
    log.append("x")


def earlier_kept(log):
    state = {"at": "start"}

    def reach(at):
        state["at"] = at

    try:
        got = [reach("earlier"), raises(), reach("later")]
    finally:
        log.append(state["at"])


def earlier_item(log):
    got = [log.append("earlier"), raises(), log.append("later")]
    log.append("x")


reveal_type(run(earlier_argument))  # expect: Literal[1]
reveal_type(run(earlier_item))  # expect: Literal[1]

seen = []
try:
    earlier_kept(seen)
except LookupError:
    reveal_type(seen[0])  # expect: Literal["earlier"]


# --- An operand that is not evaluated raises nothing (6.11, 6.13, 6.14).
def finish(function):
    log = []
    function(log)
    return len(log)


def not_reached_and(log):
    got = pair == () and raises()
    log.append("x")


def not_reached_or(log):
    got = pair or raises()
    log.append("x")


def not_reached_cond(log):
    got = 1 if pair else raises()
    log.append("x")


def not_reached_lambda(log):
    got = lambda: raises()
    log.append("x")


def not_reached_generator(log):
    got = (raises() for item in pair)
    log.append("x")


def not_reached_empty(log):
    got = [raises() for item in ()]
    log.append("x")


reveal_type(finish(not_reached_and))  # expect: Literal[1]
reveal_type(finish(not_reached_or))  # expect: Literal[1]
reveal_type(finish(not_reached_cond))  # expect: Literal[1]
reveal_type(finish(not_reached_lambda))  # expect: Literal[1]
reveal_type(finish(not_reached_generator))  # expect: Literal[1]
reveal_type(finish(not_reached_empty))  # expect: Literal[1]


# --- A name is not bound by the statement whose value raised: it keeps what it held (7.2).
kept = "before"
try:
    kept = two(*pair)
except LookupError:
    pass
reveal_type(kept)  # expect: Literal["before"]

try:
    kept, other = [raises(), 1]
except LookupError:
    kept = kept + " and handled"
else:
    kept = "else"
reveal_type(kept)  # expect: Literal["before and handled"]


# --- Raised on some paths only: the statement goes on, on the others.
def maybe(flag):
    if flag:
        raise LookupError("no")
    return "went on"


def asked(flag):
    try:
        got = [maybe(flag)]
    except LookupError:
        return "raised"
    else:
        return got[0]


reveal_type(asked(True))  # expect: Literal["raised"]
reveal_type(asked(False))  # expect: Literal["went on"]
