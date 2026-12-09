---
title: Lazy joins (tried)
description: Joining two paths' stores without merging what nothing reads. Designed, built, measured slower, and taken out.
---

Designed, built as a prototype and measured on peewee: it was slower, and it is not in the
checker. This page keeps the design and why it did not pay, for whoever thinks of it next.

## The idea

Joining the states of two paths is half of peewee's time (see
[Performance](../performance/#where-to-go-next)). A join merges every slot of the store that
either path wrote since they split: it joins the two values, folds objects together where a
union names two of one kind, and gives up on objects the merged value no longer names. Measured
on peewee, almost none of what is merged is read before it changes again:

| What happened next to a slot a join merged | Share of 7.5 million |
| --- | --- |
| Merged again by a later join, before anything read it | 77% |
| Overwritten, before anything read it | 21% |
| Read | 1.5% |
| Never touched again | 0.3% |

A lazy join keeps, in the slot, *this or that*: the two slots it would have merged, merged when
something reads it.

## What can be lazy, and what cannot

Merging a slot is not always a function of its two sides alone:

- **Folding** changes the store: where the merged value is a union naming two objects of one
  kind, they are folded into a summary object, which is made or rewritten. A read cannot do
  that.
- **Dropping** gives up at once on objects the merged value no longer names (`Heap::loses`),
  which soundness needs then, not later.
- **Loops** settle when a pass leaves the state as it found it, which a pair not yet merged
  cannot be compared for without merging it; and a loop's join widens strings.

A slot whose two sides **name no object** can neither fold nor drop anything: merging it is
`a.join(b)`, a pure function. Of the slots merged on peewee, 61% name no object, and 53% name
none and are not a loop's.

## What was built

Stage 1, lazy only where it is pure:

- A slot's contents are `Known(Ty)` or `Either { this, that, depth, widening, merged:
  OnceCell<Ty> }`, merged on first read under the string widening the join was made with.
  Flags are joined at once.
- `Heap::merge` keeps the pair when the join is not a loop's, neither side is lost, neither
  names an object, and the pair is less than 8 deep; otherwise it merges as before.
- Inside a join, a pending slot counts as different from the other side, without merging it.
  Everywhere else equality merges.
- A pair keeps its kind and whether a side may hold a function, so that searches by kind and
  for functions do not merge it.
- A pair that merges to what one path already had counts as no write, for remembered calls'
  records of what changed.

It gave the same results: the tests, ground truth and the yardsticks' findings were unchanged.

## What it measured

| peewee | Eager | Lazy |
| --- | --- | --- |
| Time (three runs each, interleaved) | 30.0 to 31.7 s | 32.7 to 35.0 s |
| Instructions | 476.6 billion | 492.4 billion |
| Of the profile: merging values (`merge_different`) | 5,928 | 5,225 |
| Of the profile: merging pairs when read (`Slot::ty`) | | 699 |
| Of the profile: the join as a whole (`Heap::merge`) | 14,450 | 14,577 |

Of 4.5 million pairs kept, 3.1 million were merged later anyway; 0.8 million of those by
searches by kind and for functions, which the final version answers without merging.

## Why it did not pay

- **"Merged again" is not work saved.** The read rate counted a slot merged again before being
  read as merged for nothing. But a lazy slot merged again nests: join(join(join(a, b), c), d).
  When the last one is read, every join in it is done. Laziness saves only chains of joins that
  end without a read, by being overwritten or never touched, and those are fewer than they
  looked. What was saved in merging (700 samples) was spent merging pairs when read (699).
- **The slots it can make lazy are the cheap ones.** A slot that names no object holds plain
  values; merging it was about 2% of peewee's time. The join's time is in slots that name
  objects: folding them (`compact_at`, about 5,200 samples of the join's 14,500), giving up on
  what they no longer name (`loses`, 1,550), and merging instances whose attributes name
  objects. Those are exactly the slots a join cannot leave for later.
- **Laziness has its own costs.** More writes (a pair is written where an equal value would
  have been skipped), asking each side whether it names an object, working out kinds and
  functions for each pair, deciding which pairs were no write at all, and keeping old slots
  alive until the pair is dropped. Together they cost more than was saved.

## What would have to change for it to pay

Since then, most of the folding turned out to be repeated work on dead dicts, and is gone (see
[Performance](../performance/#what-made-it-faster)): joining is now about a quarter of peewee,
not half. What follows was written before that.

The time is in folding and dropping, so a join would have to be able to leave those for later.
Folding writes the store; done later, it would happen on a store that has changed since, and
could give a different result. Dropping is needed when the join is made for the checker to stay
sound. Neither looks possible without changing what the checker finds. Cheaper folding (fewer
objects to fold, or folding without copying) is the more likely way to make joins faster.
