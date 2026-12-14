# Primer: WIT API design

A WIT package becomes an API contract the moment another team builds a component against it. From then on, changing the file is not merely editing text: it decides whether existing binaries still link. Good WIT design is therefore compatibility engineering.

## Version matching is not the whole story

Wasmtime uses semantic-version rules when matching package versions, but the WIT type structure still has to fit. A minor version bump cannot make an incompatible function shape compatible. Adding an enum case can break exhaustive handling. Adding a parameter changes the function type. Neither version numbers nor good intentions erase the canonical ABI.

The correct mental model has two layers:

1. the version gate asks whether the host may consider this package version;
2. structural type checking asks whether the actual import and export shapes fit.

Both must pass.

## Design for addition, not modification

Interfaces survive when new capabilities can be added without changing old meanings. Stable functions should keep their signatures. New operations can be added behind `@since` where appropriate, while explicitly experimental surfaces can use `@unstable`. Neither annotation magically solves compatibility, but both communicate and enforce expectations in the toolchain.

A CI target check is the practical complement. `wasm-tools component targets` verifies whether a component satisfies a world without needing to run the whole host. Its exact-version default and semver-compatible mode answer different questions, so the CI command must match the compatibility policy you actually promise.

## Resources make ownership part of the API

A resource type says more than “there is a thing.” It says who owns it, who may borrow it, when it is dropped, and whether ownership can move across the boundary. `own<T>` and `borrow<T>` are different contracts. If a host takes ownership of a guest resource or a guest takes ownership of a host resource, the destructor and lifetime behavior must be unambiguous.

Small WIT interfaces are easier to version than broad worlds. Capabilities that evolve at different rates belong in separate packages or interfaces so one experimental addition does not destabilize the whole API.

## Common misconceptions

- **“Semver means any minor change is safe.”** The ABI still has to match structurally.
- **“A successful compile proves binary compatibility.”** Your guest compiling today does not prove an old binary links tomorrow.
- **“Resources are opaque references and nothing more.”** Their ownership, drop order and transfer rules are part of the public contract.
