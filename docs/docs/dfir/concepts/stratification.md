---
sidebar_position: 3
---

# Streaming and Blocking Operators

Many DFIR operators (e.g. `map`, `filter` and `join`) work in a streaming fashion. Streaming operators process data as it arrives, generating outputs in the midst of processing inputs. If you restrict yourself to operators that work in this streaming fashion, then your process may start sending data across the network mid-tick, even while it is still consuming the data in the input batch.

But some operators are blocking, and must wait for all their input data to arrive before they can produce any output data. For example, a `sort` operator must wait for all its input data to arrive before it can produce a single output value. After all, the lowest value may be the last to arrive!

## Examples of Blocking Operators
The discussion above should raise questions in your mind. What do we mean by "all the input data" in a long-running service? We don't want to wait until the end of time—this is one reason we break time up into discrete "ticks" at each process. So when we say that a blocking operator waits for "all the input data", we mean "all the input data in the current tick".

Consider the simple statement below, which receives data from a network source each tick, sorts that tick's worth of data, and prints it to stdout:
```rust,ignore
source_stream(inbound) -> sort() -> for_each(|x| println!("{:?}", x));
```
Each tick, `source_stream` yields the items waiting in the `inbound` channel and then reports that it has no more items for this tick; items that arrive later are left for the next tick. `sort` pulls from `source_stream` until that point, collecting the items into a `Vec`, and only then sorts the `Vec` and emits its items to `for_each`.

You can see the mermaid graph for the statement above just below this paragraph. All three operators are inside one gray box, a *subgraph*, which DFIR compiles into a single straight-line block of code. `sort` needs no buffer in front of it, because it drains its input before it emits anything.

```mermaid
%%{init:{'theme':'base','themeVariables':{'clusterBkg':'#ddd','clusterBorder':'#888'}}}%%
flowchart TD
classDef pullClass fill:#8af,stroke:#000,text-align:left,white-space:pre
classDef pushClass fill:#ff8,stroke:#000,text-align:left,white-space:pre
classDef otherClass fill:#fdc,stroke:#000,text-align:left,white-space:pre
linkStyle default stroke:#aaa
1v1[\"(1v1) <code>source_stream(inbound)</code>"/]:::pullClass
2v1[\"(2v1) <code>sort()</code>"/]:::pullClass
3v1[/"(3v1) <code>for_each(|x| println!(&quot;{:?}&quot;, x))</code>"\]:::pushClass
2v1-->3v1
1v1-->2v1
subgraph sg_1v1 ["sg_1v1"]
    1v1
    2v1
    3v1
end
```

Here `sort` is a *pull* operator (blue): it pulls items from its input. A blocking operator can also be a *push* operator (yellow), which has items pushed into it, for example when it is downstream of a `tee()`. As a push operator, `sort` buffers the items pushed into it and emits them, sorted, once its subgraph has pushed the last item of the tick.

Let's look back at the [`difference`](../syntax/surface_ops_gen.md#difference) operator as used in the [Graph Unreachability example](../quickstart/example_6_unreachability.mdx). The statements below find the vertices that have no incoming edges: all vertices (`pos`) minus the vertices that are the destination of some edge (`neg`).
```rust,ignore
edges = source_iter([(0, 1), (2, 4), (3, 4), (1, 2), (0, 3)]) -> tee();
edges -> flat_map(|(src, dst)| [src, dst]) -> unique() -> [pos]roots;
edges -> map(|(_src, dst)| dst) -> [neg]roots;
roots = difference() -> for_each(|v| println!("no incoming edges: {}", v));
```
```mermaid
%%{init:{'theme':'base','themeVariables':{'clusterBkg':'#ddd','clusterBorder':'#888'}}}%%
flowchart TD
classDef pullClass fill:#8af,stroke:#000,text-align:left,white-space:pre
classDef pushClass fill:#ff8,stroke:#000,text-align:left,white-space:pre
classDef otherClass fill:#fdc,stroke:#000,text-align:left,white-space:pre
linkStyle default stroke:#aaa
1v1[\"(1v1) <code>source_iter([(0, 1), (2, 4), (3, 4), (1, 2), (0, 3)])</code>"/]:::pullClass
2v1[/"(2v1) <code>tee()</code>"\]:::pushClass
3v1[\"(3v1) <code>flat_map(|(src, dst)| [src, dst])</code>"/]:::pullClass
4v1[\"(4v1) <code>unique()</code>"/]:::pullClass
5v1[\"(5v1) <code>map(|(_src, dst)| dst)</code>"/]:::pullClass
6v1[\"(6v1) <code>difference()</code>"/]:::pullClass
7v1[/"(7v1) <code>for_each(|v| println!(&quot;no incoming edges: {}&quot;, v))</code>"\]:::pushClass
8v1["(8v1) <code>handoff</code>"]:::otherClass
9v1["(9v1) <code>handoff</code>"]:::otherClass
1v1-->2v1
4v1-->|pos|6v1
3v1-->4v1
2v1-->8v1
5v1-->|neg|6v1
2v1-->9v1
6v1-->7v1
8v1-->3v1
9v1-->5v1
subgraph sg_1v1 ["sg_1v1"]
    subgraph sg_1v1_var_edges ["var <tt>edges</tt>"]
        1v1
        2v1
    end
end
subgraph sg_2v1 ["sg_2v1"]
    5v1
    3v1
    4v1
    subgraph sg_2v1_var_roots ["var <tt>roots</tt>"]
        6v1
        7v1
    end
end
```
The `difference` operator is one with inputs of two different types. It is supposed to output all the items from its `pos` input that do not appear in its `neg` input. To achieve that, the `neg` input must be blocking, but the `pos` input can stream. Blocking on the `neg` input ensures that if the operator streams an output from the `pos` input, it will never need to retract that output. So `difference` first drains its entire `neg` input into a hash set, and only then pulls from its `pos` input, emitting each item that is not in the set.

This graph has two subgraphs connected by two *handoffs*, buffers which one subgraph fills and a later subgraph drains. Neither handoff is there because of the blocking `neg` input: `tee()` pushes each item into its outputs, `difference()` pulls from its inputs, and a push operator cannot feed a pull operator directly, so the graph is split on the edges between them. The `neg` edge itself connects two operators in the same subgraph, `sg_2v1`.

Given these examples, we can refine our diagram of the DFIR process loop to show what happens within each tick:
```mermaid
%%{init: {'theme':'neutral'}}%%
flowchart LR
    subgraph external[External]
        network>"messages\n& events"\nfa:fa-telegram]-->buffer[[buffer]]
    end
    subgraph process[Process Loop]
         buffer-->ingest>"ingest a batch\nof data"]-->loop((("run each subgraph\nonce, in\ntopological order\nfa:fa-cog")))-->stream[stream out\nmsgs & events\nfa:fa-telegram]-->clock((advance\nclock\nfa:fa-clock-o))-- new tick! -->ingest
    end
    style stream fill:#0fa,stroke:#aaa,stroke-width:2px,stroke-dasharray: 5 5
    style loop fill:#0fa
    style clock fill:#f00
    style ingest fill:#f00
    linkStyle 5 stroke:red,stroke-width:4px,color:red;
```



## Technical Details

### Subgraphs and handoffs
At compile time, DFIR partitions the flow into subgraphs. Within a subgraph, operators pull from their inputs up to a single pivot operator and push into their outputs after it (see [In-Out Trees](../architecture/in-out_trees.md)). The compiler inserts a handoff on an edge only when:
- a push operator feeds a pull operator, like `tee()` feeding `flat_map()` and `map()` in the example above;
- the edge enters or leaves a `loop { }` block;
- the edge feeds a [`defer_tick()`](../syntax/surface_ops_gen.md#defer_tick) or [`defer_tick_lazy()`](../syntax/surface_ops_gen.md#defer_tick_lazy). These handoffs are double-buffered, so the items sent during one tick are received in the next tick. Mermaid graphs draw these edges in red, ending in a circle;
- an operator reads another operator's state through a `#name` reference, which places the reader in a later subgraph; or
- merging the two operators' subgraphs would create a cycle between subgraphs.

Blocking inputs are not on this list. `fold`, `reduce`, `sort`, `difference` and the other blocking operators share a subgraph with their input whenever the push/pull rules allow, as `sort` does in the first example.

### Running a tick
The subgraphs are sorted in topological order, ignoring the `defer_tick()` and `defer_tick_lazy()` edges. `dfir_syntax!` emits a single tick closure that contains the code of every subgraph in that order, with each handoff as a local `Vec` buffer, so each tick runs every subgraph once. (Subgraphs inside a `loop { }` block are the exception: they run only when the loop has input, and a nested loop can run several iterations within one tick.) At the end of the tick, the `defer_tick()` and `defer_tick_lazy()` buffers are swapped so that their consumers receive this tick's items in the next tick. If a `defer_tick()` buffer holds items, another tick is scheduled; a `defer_tick_lazy()` buffer waits for some other reason to run a tick.

A subgraph runs only after every subgraph upstream of it has finished, so by the time a blocking operator runs, all of its input for the tick has been produced. A blocking pull operator drains its blocking input before it emits anything, as `sort` and `difference` do above; a blocking push operator buffers its input until its subgraph has pushed the last item of the tick.

### Cycles
A cycle that does not pass through `defer_tick()` or `defer_tick_lazy()` has no topological order, so the compiler rejects it:
```rust,ignore
diff = difference();
source_iter([1]) -> [pos]diff;
diff -> [neg]diff;
```
```text
error: Cyclical dataflow within a tick is not supported. Use `defer_tick()` or `defer_tick_lazy()` to break the cycle across ticks. Cycle: ["difference()"]
```
This applies to every cycle within a tick, not only cycles through a blocking input. A cycle through a blocking input could not run in any case: the blocking operator would wait for the rest of its input, which depends on its own output. To feed a result back, send it through `defer_tick()`, which delivers it in the next tick. For example, the following flow emits each item that it did not emit in the previous tick:
```rust,ignore
a = difference();
source_stream(inp_recv) -> [pos]a;
b = a -> tee();
b[0] -> defer_tick() -> [neg]a;
b[1] -> for_each(|x| println!("{}", x));
```

### Stratification in older material
Older DFIR material, including papers, design docs and CHANGELOGs, describes a *stratified* scheduler, after stratified negation in the [Datalog](https://en.wikipedia.org/wiki/Datalog) language. That scheduler inserted a handoff in front of every blocking input, numbered the resulting subgraphs into *strata*, and ran each tick's strata in ascending order. The topological order of subgraphs now gives blocking inputs the same guarantee, so there are no stratum numbers, no `next_stratum()` operator, and no handoff in front of a blocking input unless one of the rules above requires it.

### Determining whether an operator should block: Monotonicity
Why are some inputs to operators streaming, and others blocking? Intuitively, the blocking operators must hold off on emitting outputs early because they may receive another input that would change their output. For example, a `difference` operator on integers cannot emit the number 4 from its `pos` input if it may subsequently receive a 4  within the same tick on the `neg` input. More generally, it cannot output anything until it has received all the `neg` input data. 

By contrast, streaming operators like `filter` have the property that they can always emit an output, *regardless of what other data they will receive later in the tick*. 

Mathematically, we can think of a dataflow operator as a function *f(in) → out* from one batch of data to another. We call a function [monotone](https://en.wikipedia.org/wiki/Monotonic_function#In_order_theory) if its output is a growing function of its input. That is, *f* is classified as a monotone function if *f(B) ⊆ f(C)* whenever *B ⊆ C*.

By contrast, consider the output of a blocking operator like `difference`. The output of `difference` is a function of both its inputs, but it is *non-monotone* with respect to its `neg` input. That is, it is *not* the case that *(A — B) ⊆ (A — C)* whenever *B ⊆ C*. 

DFIR is designed to use the monotonicity property to determine whether an operator should block. If an operator is monotone with respect to an input, that input is streaming. If an operator is non-monotone, it is blocking.

Monotonicity turns out to be particularly important for distributed systems. In particular, if all your processes are fully monotone across ticks, then they can run in parallel without any coordination—they will always stream correct prefixes of the final outputs, and eventually will deliver the complete output. This is the positive direction of the [CALM Theorem](https://cacm.acm.org/magazines/2020/9/246941-keeping-calm/fulltext).

> In future versions of DFIR, the type system will represent monotonicity explicitly and reason about it automatically.
