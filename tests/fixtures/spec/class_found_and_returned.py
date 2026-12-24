# Every object has a type, which does not change (3.1), whatever name it is held under. What `isinstance` finds
# of an object is true of it where it is handed back to.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.
import decimal
import fractions
import inspect
import json


def signature_of(given):
    if isinstance(given, inspect.Signature):
        return given, None
    return None, "none"


def described(given):
    signature, why = signature_of(given)
    if signature is None:
        return why
    return isinstance(signature, inspect.Signature)


reveal_type(described(1))  # expect: Literal["none"]
reveal_type(described(json.loads))  # expect: Literal["none"]
reveal_type(described(inspect.signature(described)))  # expect: Literal[True]


def exact(number):
    if isinstance(number, decimal.Decimal):
        return number
    return None


reveal_type(exact(3))  # expect: None
reveal_type(isinstance(exact(decimal.Decimal(1)), decimal.Decimal))  # expect: Literal[True]
reveal_type(exact(fractions.Fraction(1, 2)))  # expect: None
