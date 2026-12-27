# Proofs

margay proves one property of its parallel executor: no message arrives late, that is, with a timestamp that its receiver has already passed. [Verus](https://github.com/verus-lang/verus) proves it for the functions that run (`src/kernel/bounds.rs`), for all 64-bit values. CI repeats the proof on every change.

```console
$ proofs/verify.sh
25 verified, 0 errors
```

Building or using margay does not need Verus.

## What a result rests on

The table lists what has to hold for a parallel run to be right, and why we believe it.

| Property | Basis |
| --- | --- |
| No message arrives late in `Parallel` | proved, for edges that pass a check before the run |
| A pass covers the time that a message is scheduled for, and no message stays in the timing wheel beyond it | the times are proved, and that no number of a pass overflows. The loops that use them are tested, and the wheel against an ordered map |
| `Parallel` gives the events, trace and checksum of `Sequential` | tested: every test runs on `Sequential` and on `Parallel` with 1, 2 and 3 threads |
| `Sequential` delivers every event once and in order | by reading its 190 lines |
| Switch ports that run as nodes behave like a whole switch | tested on 3 networks: every flow, loss and counter |
| A message respects the minimum delay and the order of its edge | checked on every send |
| The input is well formed | checked before the first event |
| A handler depends only on the state of its node and the event | assumed. Lints forbid the wall clock, the environment, thread-local state and hash maps with random order |
| A model follows its specification or its hardware | measured in the [reproductions](../reproductions/README.md) |

## The argument

`Parallel` advances nodes in passes. Some nodes are sources, enough of them that every cycle of edges contains one. In a network these are the hosts. The reach of a node is the minimum delay from a source to it. The lookahead L is the minimum delay from a source to another or back to itself.

After p passes a source has executed its events before (p - 1) × L, and any other node its events before that time plus its reach. The first nodes of each cluster run one pass behind. Call this time run(p). In the next pass a node executes events from run(p) on, so a message over an edge with delay d arrives at run(p) + d or later. By then its receiver has had p passes, or p + 1 if a pass visits it before the sender. The edge is safe if run(p) + d of the sender is not less than what the receiver has run. From the third pass on, both sides grow by L per pass, so 3 passes decide for all.

`Parallel` compares these 3 passes for every edge before a run and refuses a plan that fails. The code that makes the plan is long, and it does not have to be trusted: an error in it stops the run or slows it down, but cannot make it wrong.

This is conservative synchronization as Chandy and Misra describe it ([Misra's survey](https://doi.org/10.1145/6462.6485), 1986). After 2 literature searches we know of no earlier machine-checked proof of a parallel simulation kernel.

## Trust in Verus

The proof relies on Verus and the Z3 solver. Verus is young, and its tracker has open reports of unsoundness ([3088](https://github.com/verus-lang/verus/issues/3088), [3035](https://github.com/verus-lang/verus/issues/3035), [3029](https://github.com/verus-lang/verus/issues/3029)). The proof is integer arithmetic without recursion, collections or traits, and does not use the features in these reports. The pinned release has the fix for [3766](https://github.com/verus-lang/verus/issues/3766), a flaw around `Ord::max` that allowed a proof of `false`.

There are 2 checks against a prover that accepts too much. The script replaces the claim of the theorem by `false` and requires Verus to reject it. Unit tests check the same statements by enumeration for small numbers, without Verus.
