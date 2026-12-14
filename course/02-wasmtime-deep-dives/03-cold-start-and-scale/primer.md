# Primer: Cold start and scale

Cold-start time is not one number. It is a pipeline: read or receive the binary, compile or deserialize machine code, resolve imports, allocate memories and tables, instantiate, then run whatever initialization the guest itself needs before the first useful answer. Optimizing the wrong stage produces impressive-looking but irrelevant benchmarks.

## Separate engine work from guest work

Wasmtime can compile a component once and keep the compiled artifact. It can resolve imports once with `InstancePre`. But it cannot know that your guest's first request builds a cache, parses configuration or computes a large table. To the host, that is just a slow first call. Guest initialization needs a different tool: snapshot the initialized state with Wizer.

This explains the shape of a real optimization pipeline:

1. compile once, possibly ahead of time;
2. link once with `InstancePre`;
3. initialize once with Wizer;
4. instantiate many times from the snapshot;
5. choose an allocation strategy appropriate for your concurrency pattern.

## Snapshots trade size for time

A Wizer snapshot contains the post-initialization memory image. It can make first-use initialization nearly disappear because the work already happened at build time. The cost is a larger artifact and a need to treat initialization as reproducible build behavior. If initialization depends on secrets, time, network state or machine-specific randomness, snapshotting it may be wrong or dangerous.

## Memory layout is a scaling issue

Fresh instances need real memory. Large initialized memories can be represented copy-on-write, so instances share read-only pages until one writes. That is why artifact size, first instantiation cost and steady-state instantiation cost can move independently. Allocator configuration also matters. A pooling allocator can reduce repeated setup cost, but its fixed totals cap concurrency.

## Throughput is not linear in threads

Even when each instance is independent, threads share memory bandwidth, page tables, allocator structures and CPU cores. Fresh-instance workloads stress the operating system as well as Wasmtime. A result that does not scale linearly from one to four threads is not automatically a bug in the guest or runtime. Measure reuse separately from fresh instantiation and report hardware.

## Common misconceptions

- **“Precompiling solves cold start.”** It removes compile time, not guest initialization.
- **“A snapshot makes everything free.”** It moves work earlier and increases artifact size.
- **“One benchmark mode represents production.”** Reused instances, fresh instances and pre-linked instances are different deployment shapes.
