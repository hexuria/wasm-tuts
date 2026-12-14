# Primer: Multi-tenant hardening

WebAssembly's sandbox is necessary but not sufficient for multi-tenant execution. It prevents a guest from directly reading host memory, but it does not stop that guest from consuming all the CPU time, memory, table entries or file access you chose to give it. Hardening is the discipline of making every one of those gifts explicit and bounded.

## Isolation units matter

The practical unit of isolation is the `Store`. A tenant's instances, memories, tables and host state live there. If two tenants share a store, a trap or runaway resource pattern in one can affect the other. If each tenant has its own store, dropping it after a trap is clean and complete.

The engine and compiled component can be shared safely because they are immutable or centrally managed. Sharing them saves compile time without sharing mutable guest state.

## Denial of service is the default threat

A tenant does not need to escape the sandbox to hurt the host. It can loop forever, allocate until memory is exhausted, recurse until the stack limit is hit, hoard resources, or open enough instances to exhaust allocator capacity. Wasmtime provides different controls because no single limit covers all of these:

- fuel charges execution inside the engine;
- epoch interruption lets an external ticker interrupt execution;
- resource limiting controls memory and table growth;
- store limits shape allocation behavior;
- the pooling allocator preallocates instance slots with fixed totals;
- WASI preopens define exactly which filesystem subtrees exist.

Each control has a different failure mode and operational cost. Measure them rather than assuming the strongest-sounding control is fastest or sufficient.

## Deadlines have ordering rules

Interrupt-driven systems often fail because of setup order rather than because the mechanism is absent. If instantiation itself runs tenant-controlled or heavyweight code, a deadline must already be active before instantiation begins. Setting it only after instantiation leaves exactly the window you meant to close.

## Filesystem access is a constructed world

A WASI guest has no ambient filesystem in a carefully configured host. If it can see `/data`, that is because the host preopened a directory and mapped it there. Path traversal out of that preopen should fail. Tenants sharing mutable host state through files are not isolated merely because they have separate wasm stores.

## Common misconceptions

- **“The sandbox prevents denial of service.”** It prevents direct memory escape, not resource exhaustion.
- **“One global limit is enough.”** CPU, memory, handles, stack, instance count and I/O need separate thought.
- **“Reusing stores is always an optimization.”** Reuse can also carry contamination and failure across tenants.
