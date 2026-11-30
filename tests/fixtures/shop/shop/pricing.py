from shop.models import Item

TAX_RATE = 2
discounts = []


def total(order):
    amount = 0
    for item in order.items:
        amount += item.price
    return amount


def with_tax(item):
    return item.price * TAX_RATE


def add_discount(coupon):
    discounts.append(coupon)


def sample():
    return Item("sample", 5)
