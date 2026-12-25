---
title: Bugs in releases
description: The bugs duckproof found in current releases, how to make each one crash, and which errors were wrong.
---

What the front page says was found, on 2026-12-25 with duckproof at `8fda085`. Each package was
installed from PyPI on Python 3.13 and its code called. When the numbers on the front page are
measured again, this page is to be as well.

| Package | Where | What makes it crash | Raises |
| --- | --- | --- | --- |
| NLTK 3.10.4 | `nltk/cluster/util.py:157` | `Dendrogram.groups(n)`, with more groups than items | `AttributeError`: `list` has no `push` |
| NLTK 3.10.4 | `nltk/ccg/combinator.py:298` | `UndirectedTypeRaise().can_combine(...)` on nested functions | `NameError`: `left` |
| NLTK 3.10.4 | `nltk/app/wordnet_app.py:912` | `get_static_page_by_path("wx_help.html")` | `NameError` |
| NLTK 3.10.4 | `nltk/inference/mace.py:296`, `:342` | `test_model_found`, `test_transform_output`, given assumptions | `NameError`: `lp` |
| NLTK 3.10.4 | `nltk/featstruct.py:2635` | `display_unification` when a variable is bound | `AttributeError` |
| NLTK 3.10.4 | `nltk/draw/cfg.py:181` | `CFGEditor(parent)` without a grammar | `ValueError` |
| CherryPy 18.10.0 | `cherrypy/lib/covercp.py:377` | `covercp.serve()` | `UnboundLocalError` |
| Pyramid 2.1 | `pyramid/authentication.py:244` | `RepozeWho1AuthenticationPolicy` with `debug`, and an identity whose user id is `None` | `TypeError` |
| NetworkX 3.7 | `networkx/algorithms/isomorphism/ismags.py:871` | `ISMAGS(g, g, cache={}).find_isomorphisms()` | `NameError`: `node_partition` |
| SymPy 1.14.0 | `sympy/core/expr.py:4180` | `ExprBuilder.search_element` with an `ExprBuilder` inside another | `AttributeError` |
| kombu 5.7.0 | `kombu/asynchronous/aws/sqs/message.py:29`, `:31` | `AsyncMessage(body="x")["ReceiptHandle"]`, or `["Body"]` | `AttributeError` |

NLTK's ninth error, `nltk/ccg/lexicon.py:212`, is raised on purpose: it reads `None.groups` to keep
the exception that malformed input always gave. Two of the nine are on the one line in `combinator.py`.

## Errors that were wrong

18 of the 53 in these six packages. Python runs the code without failing:

- **NetworkX, 9:** `nx.community` and `nx.tree` are taken for modules of the same name imported
  elsewhere in the package, not the ones a later `import *` puts there.
- **NetworkX, 4:** `None` is thought to reach `threshold.py` and `nonisomorphic_trees.py` from
  functions that do not return it for those arguments.
- **SymPy, 5:** in `utilities/iterables.py`, an inner function reads `take`, which the function around it
  assigns further down; it is taken for the module's function `take`.

## The other tools

pyright 1.1.414, mypy and ruff ran on the same source, with default settings, with the packages
installed; mypy also had `--ignore-missing-imports`. A tool is marked as reporting a bug if it has a
finding on that line that is about it. For kombu the line is 29, and for NLTK it is `util.py:157`.
