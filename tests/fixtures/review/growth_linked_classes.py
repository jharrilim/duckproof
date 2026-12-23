from typing import List, Optional, Union


# The elements of a tree, each declared to have several others, any of which may be of several
# classes. As many objects as attributes and classes multiplied, at each step from one to the next:
# what one is declared to be has to stay of a size that can be worked with, and joining two paths
# has to fold each group of them once, not once for every path of attributes that leads to it.
class Element:
    parent: Optional["Tag"]
    next_element: "OneElement"
    previous_element: "OneElement"
    next_sibling: "OneElement"
    previous_sibling: "OneElement"
    first_child: "OneElement"
    last_child: "OneElement"

    def insert(self, child: "OneElement"):
        # What an object itself is declared to have is known, however much there is of it.
        reveal_type(self.parent)
        reveal_type(self.next_element)
        reveal_type(child.next_sibling)
        # Not what those have in turn, where that is too much.
        reveal_type(child.next_sibling.next_sibling)
        if child.previous_element is not None:
            child.previous_element.next_element = child
        last = child.last(self.next_sibling)
        last.next_element = self.previous_sibling
        if last.next_element is not None:
            last.next_element.previous_element = last
        for element in child.last(last).contents:
            element.last(child).parent = self.parent

    def last(self, among: "OneElement") -> "OneElement":
        return self.next_element.last(among)


class Tag(Element):
    contents: List["OneElement"]


class Text(Element):
    text: str


class Comment(Text):
    pass


OneElement = Union[Element, Tag, Text, Comment, None]


# With less to it, what is inside is known too.
class Node:
    next: Optional["Node"]
    value: int

    def third(self):
        reveal_type(self.next.next.next)
        reveal_type(self.next.next.value)
