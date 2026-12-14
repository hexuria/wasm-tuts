# Primer: Crossing the boundary

The boundary between Rust and JavaScript looks simple in application code because generated glue does the boring work. This lesson opens that glue. The important question is not “can JavaScript call Rust?” but “exactly which bits cross, in which direction, under which conversion rules?”

## Two boundaries are involved

There is the core wasm boundary, where every value is numeric. Then there is the JavaScript boundary, where values have JavaScript semantics. wasm-bindgen connects them by generating JavaScript that knows how to encode strings, pass pointers and lengths, decode results, and manage Rust-owned objects.

That layering explains otherwise surprising behavior. A negative JavaScript number passed to a Rust `u32` does not arrive as a Rust signed value; JavaScript numeric conversion wraps it into the `u32` bit pattern first. Separately, generated glue may use `>>> 0` to present a returned `u32` as an unsigned JavaScript number. Those are different operations in different directions.

## Ownership does not disappear at the boundary

An exported Rust struct is not copied into JavaScript as a plain object. JavaScript receives a handle-like wrapper around memory owned by the wasm instance. Methods operate through that wrapper. When the object is finished, the glue calls the destructor entry point. Calling methods after disposal can therefore fail even though the JavaScript wrapper object still exists.

## Errors and panics are different species

A `Result` can be represented across the boundary because it is part of the designed interface. A panic is not ordinary control flow. On `wasm32-unknown-unknown` it becomes a trap-like failure in typical configurations. The instance may still answer later pure calls if its memory was not corrupted, but panic-hook installation and other runtime operations can fail afterward. Do not design a host API around catching panics as if they were ordinary `Result` errors.

## Components add a typed contract

WIT describes interfaces independent of Rust and JavaScript. The canonical ABI then defines exactly how WIT strings, variants, results, resources and lists flatten into core wasm values. This is the bridge from ad hoc glue to composable components.

## Common misconceptions

- **“The generated glue validates ranges.”** Often it only converts bits; semantic range checks belong in Rust.
- **“A JavaScript wrapper is the Rust object.”** It is a reference to state owned elsewhere.
- **“WIT is documentation.”** It is the interface contract from which bindings and component metadata are generated.
