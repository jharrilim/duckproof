class Item:
    def __init__(self, name, price):
        self.name = name
        self.price = price


class Order:
    def __init__(self):
        self.items = []

    def add(self, item):
        self.items.append(item)


class Coupon:
    def __init__(self, code):
        self.code = code
