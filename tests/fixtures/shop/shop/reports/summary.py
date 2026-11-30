from .. import pricing
from ..models import Order


def describe(order):
    return pricing.total(order)


def empty_total():
    return pricing.total(Order())
