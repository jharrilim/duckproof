# A class named through its module in an annotation is the one the module has (6.3.1), whatever
# `typing` has under the name; one of the standard library is what its stub says.
import asyncio
import typing as t

import nodes


def project(node: nodes.List, several: t.List[nodes.Node]):
    reveal_type(node)
    node.visit(1)
    reveal_type(several)
    for each in several:
        each.visit(1)


def library(writer: asyncio.StreamWriter, later: "t.Optional[asyncio.StreamWriter]" = None):
    reveal_type(writer)
    writer.wrte(b"a")
    if later is None:
        later = writer
    later.write(b"a")


async def dropped(writer: asyncio.StreamWriter):
    writer.drain()
    await writer.drain()


project(nodes.List([]), [nodes.Node()])
