# Coverage

This file has moved into the docs site, under
[Coverage](https://jharrilim.github.io/duckproof/docs/coverage/): which Python features and
checks duckproof handles, and how far. The pages are Markdown in
[`site/src/content/docs/docs/coverage/`](site/src/content/docs/docs/coverage/); edit them there.

| Page | What it covers | Source |
| ---- | -------------- | ------ |
| [Overview](https://jharrilim.github.io/duckproof/docs/coverage/) | What the statuses mean | [`index.md`](site/src/content/docs/docs/coverage/index.md) |
| [Language features](https://jharrilim.github.io/duckproof/docs/coverage/language/) | Statements, expressions, functions and calls, classes, values and collections, narrowing, modules and builtins | [`language.md`](site/src/content/docs/docs/coverage/language.md) |
| [Inference and checks](https://jharrilim.github.io/duckproof/docs/coverage/checking/) | How objects are tracked, type annotations, duck constraints, checks, tooling | [`checking.md`](site/src/content/docs/docs/coverage/checking.md) |

How the checker is measured and worked on is under
[Contributing](https://jharrilim.github.io/duckproof/docs/contributing/architecture/), in
[`site/src/content/docs/docs/contributing/`](site/src/content/docs/docs/contributing/):

| Page | What it covers | Source |
| ---- | -------------- | ------ |
| [Testing](https://jharrilim.github.io/duckproof/docs/contributing/testing/) | Snapshot tests, ground truth, and the mutation runs and how to repeat them | [`testing.md`](site/src/content/docs/docs/contributing/testing.md) |
| [Yardsticks](https://jharrilim.github.io/duckproof/docs/contributing/yardsticks/) | toolz, Django, peewee, bottle, Flask, the Django app, Ansible | [`yardsticks.md`](site/src/content/docs/docs/contributing/yardsticks.md) |
| [Known hazards](https://jharrilim.github.io/duckproof/docs/contributing/hazards/) | What each review found, and what the checker does now | [`hazards.md`](site/src/content/docs/docs/contributing/hazards.md) |
| [Beside ruff and pyright](https://jharrilim.github.io/duckproof/docs/contributing/comparison/) | The same mistakes given to ruff and pyright; what pyright reports on code that works | [`comparison.md`](site/src/content/docs/docs/contributing/comparison.md) |
| [Performance](https://jharrilim.github.io/duckproof/docs/contributing/performance/) | How to time and profile, and what the speed work learned | [`performance.md`](site/src/content/docs/docs/contributing/performance.md) |
| [What to work on next](https://jharrilim.github.io/duckproof/docs/contributing/next/) | What is still missed and why, what is open, and what is settled | [`next.md`](site/src/content/docs/docs/contributing/next.md) |
| [History of rounds](https://jharrilim.github.io/duckproof/docs/contributing/history/unbound-none-stubs/) | Each round of work, with its results, the newest in [The 68](https://jharrilim.github.io/duckproof/docs/contributing/history/the-68/) | [`history/`](site/src/content/docs/docs/contributing/history/) |
