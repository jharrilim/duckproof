import shop
import shop.pricing as pricing
from shop import Item, VERSION
from shop.models import Coupon, Order
from shop.pricing import add_discount, discounts, with_tax
from shop.reports import summary
from elsewhere import unknown_helper

# Names imported from the project's own files have the types they have there.
reveal_type(VERSION)
reveal_type(Item)
reveal_type(shop)
reveal_type(shop.VERSION)
reveal_type(pricing.TAX_RATE)
reveal_type(unknown_helper)

# A function from another file runs in its own module's scope.
book = Item("book", 12)
reveal_type(with_tax(book))
reveal_type(pricing.sample().name)

# Its requirements are checked here, and the error points back into its file.
with_tax(Coupon("SAVE"))
pricing.total(book)
with_tax()

# An object changed by code in another file is the same object.
order = Order()
order.add(book)
reveal_type(order.items)
reveal_type(pricing.total(order))
reveal_type(summary.describe(order))
reveal_type(summary.empty_total())

# So is a module's own state.
add_discount(Coupon("SAVE"))
reveal_type(pricing.discounts)
reveal_type(discounts)
