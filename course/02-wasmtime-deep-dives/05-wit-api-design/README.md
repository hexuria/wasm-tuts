# WIT API design

> Grounded rewrite, validated on 2026-12-14 with wasmtime 51.0.1, wasm-tools 1.264.0, wit-bindgen 0.64.1 and rustc 1.97.1. The original interactive page is at https://claude.ai/artifact/HgtZrvYoWWLQBbdeDBbj95; the version matrix, resource host and CI-target examples are in `course/02-wasmtime-deep-dives/05-wit-api-design/`.

*Rust and WebAssembly, deep dive 5 of 5*

Once another team builds a component against your WIT, every change you make is a question: will their binary still link? This part answers it with runs instead of rules of thumb. One small interface in nine versions, three guests, a Wasmtime host for each version, and all 27 pairs tried. Then resources, where the question is who owns what.

wasmtime 51.0.1, wasmtime-wasi 51.0.1, wit-bindgen 0.64.1, wasm-tools 1.264, rustc 1.97, guests built for wasm32-wasip2.

Reproduce the core evidence with:

```sh
cd course/02-wasmtime-deep-dives/05-wit-api-design
cargo build --release -p kv_guest_0_2_0 --target wasm32-wasip2
cargo build --release -p kv_guest_1_0_0 --target wasm32-wasip2
cargo build --release -p kv_guest_1_1_0 --target wasm32-wasip2
cp target/wasm32-wasip2/release/kv_guest_0_2_0.wasm guest-0.2.0.wasm
cp target/wasm32-wasip2/release/kv_guest_1_0_0.wasm guest-1.0.0.wasm
cp target/wasm32-wasip2/release/kv_guest_1_1_0.wasm guest-1.1.0.wasm
cargo build --release -p kv-host
./target/release/kv-host 1.1.0 guest-1.0.0.wasm
wasm-tools component targets ci-world guest-1.0.0.wasm
wasm-tools component targets --semver-compatible ci-world-0.2.12 guest-1.0.0.wasm
```

The complete captured matrix is checked in as `course/02-wasmtime-deep-dives/05-wit-api-design/matrix-results.tsv` and `matrix-output.txt`.

**Addition — re-run the whole matrix.** `scripts/wit-matrix.sh` runs all 27 pairs with `kv-host` and diffs the result against `matrix-results.tsv`; CI runs it too. A second validation run on a different machine produced an identical file:

```text
$ ./scripts/wit-matrix.sh
27 pairs, 6 link
matrix matches matrix-results.tsv
```

## The experiment

A key-value store interface, `acme:kv`. Version 1.0.0:

```wit
package acme:kv@1.0.0;

interface store {
  enum error {
    not-found,
    denied,
  }
  get: func(key: string) -> result<string, error>;
  set: func(key: string, value: string) -> result<_, error>;
}

world app {
  import store;
  export run: func() -> string;
}
```

The other eight versions change one thing each:

| Version             | Change from 1.0.0                               |
|---------------------|-------------------------------------------------|
| 1.0.1               | A doc comment on `get`                          |
| 1.1.0               | Adds `delete`, marked `@since(version = 1.1.0)` |
| 1.1.0, enum case    | Adds `quota-exceeded` to `error`                |
| 1.1.0, parameter    | `set` gains `ttl-secs: option<u32>`             |
| 2.0.0               | Same functions as 1.1.0, new major version      |
| 0.2.0, 0.2.1, 0.3.0 | 1.0.0's contents with pre-1.0 version numbers   |

Three guests call it: one built against 1.0.0, one against 1.1.0 (it also calls `delete`), one against 0.2.0. The host binary contains nine implementations, each from `bindgen!` over one version's files, and picks one from the command line:

```rust
macro_rules! host_version {
    ($m:ident, $path:literal, { $($extra:tt)* }) => {
        mod $m {
            wasmtime::component::bindgen!({ world: "app", path: $path });
        }
        impl $m::acme::kv::store::Host for Kv {
            fn get(&mut self, key: String) -> Result<String, $m::acme::kv::store::Error> {
                self.map.get(&key).cloned().ok_or($m::acme::kv::store::Error::NotFound)
            }
            $($extra)*
        }
    };
}

macro_rules! plain_set {
    ($m:ident) => {
        fn set(&mut self, key: String, value: String) -> Result<(), $m::acme::kv::store::Error> {
            self.map.insert(key, value);
            Ok(())
        }
    };
}
macro_rules! delete {
    ($m:ident) => {
        fn delete(&mut self, key: String) -> Result<(), $m::acme::kv::store::Error> {
            self.map.remove(&key).map(|_| ()).ok_or($m::acme::kv::store::Error::NotFound)
        }
    };
}

host_version!(h100, "../wit/v1.0.0", { plain_set!(h100); });
host_version!(h101, "../wit/v1.0.1", { plain_set!(h101); });
host_version!(h110, "../wit/v1.1.0", { plain_set!(h110); delete!(h110); });
host_version!(h110_enum, "../wit/v1.1.0-enum", { plain_set!(h110_enum); });
host_version!(h110_param, "../wit/v1.1.0-param", {
    fn set(&mut self, key: String, value: String, _ttl_secs: Option<u32>)
        -> Result<(), h110_param::acme::kv::store::Error> {
        self.map.insert(key, value);
        Ok(())
    }
});
host_version!(h200, "../wit/v2.0.0", { plain_set!(h200); delete!(h200); });
host_version!(h020, "../wit/v0.2.0", { plain_set!(h020); });
host_version!(h021, "../wit/v0.2.1", { plain_set!(h021); });
host_version!(h030, "../wit/v0.3.0", { plain_set!(h030); });
```

```rust
fn run(host: &str, guest: &str) -> Result<String> {
    let engine = Engine::default();
    let component = Component::from_file(&engine, guest)?;
    let mut linker: Linker<Kv> = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    let data = Kv { map: HashMap::new(), wasi: WasiCtx::builder().build(), table: ResourceTable::new() };
    let mut store = Store::new(&engine, data);

    macro_rules! go {
        ($m:ident) => {{
            $m::App::add_to_linker::<_, HasSelf<Kv>>(&mut linker, |s| s)?;
            let app = $m::App::instantiate(&mut store, &component, &linker)?;
            app.call_run(&mut store)
        }};
    }
    match host {
        "1.0.0" => go!(h100),
        "1.0.1" => go!(h101),
        "1.1.0" => go!(h110),
        "1.1.0-enum" => go!(h110_enum),
        "1.1.0-param" => go!(h110_param),
        "2.0.0" => go!(h200),
        "0.2.0" => go!(h020),
        "0.2.1" => go!(h021),
        "0.3.0" => go!(h030),
        h => panic!("unknown host {h}"),
    }
}
```

## 1. How Wasmtime matches versions

```text
$ ./target/release/kv-host 1.0.0 guest-1.0.0.wasm
guest built against acme:kv@1.0.0
set greeting: Ok(())
get greeting: Ok("hello")
get missing: Err(Error { code: 0, name: "not-found", message: "" })

$ ./target/release/kv-host 1.1.0 guest-1.0.0.wasm
guest built against acme:kv@1.0.0
set greeting: Ok(())
get greeting: Ok("hello")
get missing: Err(Error { code: 0, name: "not-found", message: "" })

$ ./target/release/kv-host 2.0.0 guest-1.0.0.wasm
Error: component imports instance `acme:kv/store@1.0.0`, but a matching implementation was not found in the linker
  0: instance export `get` has the wrong type
  1: function implementation is missing

$ ./target/release/kv-host 0.2.1 guest-0.2.0.wasm
guest built against acme:kv@0.2.0
set greeting: Ok(())
get greeting: Ok("hello")
get missing: Err(Error { code: 0, name: "not-found", message: "" })

$ ./target/release/kv-host 0.3.0 guest-0.2.0.wasm
Error: component imports instance `acme:kv/store@0.2.0`, but a matching implementation was not found in the linker
  0: instance export `get` has the wrong type
  1: function implementation is missing
```

The guest imports `acme:kv/store@1.0.0` by that exact name, but the host's linker has `@1.1.0`, and it links. Wasmtime's linker treats versions as semver: an import is satisfied by a definition with the same major version (for 1.x and above) or the same minor version (for 0.x). So 1.1.0 serves a 1.0.0 import, 0.2.1 serves 0.2.0, and neither 2.0.0 nor 0.3.0 is even considered.

Read the 2.0.0 error carefully. "`get` has the wrong type, function implementation is missing" sounds like a type problem, but no instance was matched at all, so every function counts as missing. When you see that line for every function of an interface, suspect the version, not the signatures.

Matching is the first step. The second, for whatever it matched, is a full structural type check of every function the guest imports. That's where the next lesson's failures happen.

## 2. What breaks, whatever the version says

```text
$ ./target/release/kv-host 1.1.0-enum guest-1.0.0.wasm
Error: component imports instance `acme:kv/store@1.0.0`, but a matching implementation was not found in the linker
  0: instance export `get` has the wrong type
  1: type mismatch with results
  2: expected enum of 3 names, found 2 names

$ ./target/release/kv-host 1.1.0-param guest-1.0.0.wasm
Error: component imports instance `acme:kv/store@1.0.0`, but a matching implementation was not found in the linker
  0: instance export `set` has the wrong type
  1: type mismatch with parameters
  2: expected 3-tuple, found 2-tuple

$ ./target/release/kv-host 1.0.0 guest-1.1.0.wasm
Error: component imports instance `acme:kv/store@1.1.0`, but a matching implementation was not found in the linker
  0: instance export `delete` has the wrong type
  1: function implementation is missing
```

| Change                            | Old guest on new host | New guest on old host |
|-----------------------------------|-----------------------|-----------------------|
| Doc comment (1.0.1)               | runs                  | not built             |
| Add a function (1.1.0)            | runs                  | fails if it calls it  |
| Add an enum case                  | fails                 | fails                 |
| Add a parameter, even an `option` | fails                 | fails                 |

The version number is a promise the author makes; the type check is what Wasmtime enforces. Both enum and parameter changes were published as 1.1.0, so the linker matched them and then refused them: an enum has an exact list of names, and a function an exact parameter list. `option<u32>` doesn't make a parameter optional to the caller; it's still a third value the old guest never passes.

Extra items are fine. The 1.1.0 host offers `delete`, which the 1.0.0 guest never imported, so nothing checks it. The reverse fails: the 1.1.0 guest on a 1.0.0 host is matched (same major) and then finds `delete` missing. Semver matching lets an older import use a newer host, not the other way round.

The rule that falls out: under the same major version, you can add functions, interfaces and resource methods, and change docs. You can't change the type of anything that already exists, and an enum or variant is one type, so adding a case changes it. I tested enums and parameters; records follow from the same check, but I didn't run a record case.

## 3. `@since` and `@unstable`

Neither gate changes the binary. They're for people and tools reading the WIT. `@since` records when an item appeared, and the WIT parser checks it against the package version:

```text
$ wasm-tools component wit since-1.2.0-in-1.1.0/
error: feature gate cannot reference unreleased version 1.2.0 of package [acme:kv@1.1.0] (current version 1.1.0)
     --> since-1.2.0-in-1.1.0/kv.wit:11:3
      |
   11 |   delete: func(key: string) -> result<_, error>;
      |   ^-----
```

`@unstable(feature = …)` hides an item unless a tool is told to enable that feature. Here 1.1.0 gains a gated `get-many`:

```text
$ wasm-tools component wit kv-unstable/ | grep -A1 -E "delete|unstable"
  delete: func(key: string) -> result<_, error>;
}

$ wasm-tools component wit --features batch kv-unstable/ | grep -A1 -E "delete|unstable"
  delete: func(key: string) -> result<_, error>;

  @unstable(feature = batch)
  get-many: func(keys: list<string>) -> list<option<string>>;
```

That lets you ship an experiment inside a released package: consumers who don't opt in don't see it, so their bindings, and their imports, don't include it. wit-bindgen and Wasmtime's `bindgen!` both have a `features` option for the same purpose. When the item stabilises, swap `@unstable` for `@since` with the version it lands in. I didn't build a guest with the feature enabled.

## 4. Checking a component in CI

`wasm-tools component targets <wit> <component>` checks that a component fits a world: it imports nothing the world doesn't, and exports what the world requires. It's the check to run on every component a team hands you.

```text
$ cat ci-world/kv.wit   # v1.0.0 plus the WASI imports Rust std needs
package acme:kv@1.0.0;

interface store {
  enum error {
    not-found,
    denied,
  }
  get: func(key: string) -> result<string, error>;
  set: func(key: string, value: string) -> result<_, error>;
}

world app {
  include wasi:cli/imports@0.2.9;
  import store;
  export run: func() -> string;
}

$ wasm-tools component targets ci-world guest-1.0.0.wasm   # deps at wasi 0.2.9
exit status 0

$ wasm-tools component targets ci-world-0.2.12 guest-1.0.0.wasm \
  # same world, deps at wasi 0.2.12
error: failed to validate encoded bytes

Caused by:
    0: type mismatch for import `app`
       missing import named `wasi:io/poll@0.2.9` (at offset 0x12b51)
```

Two things surprised me. First, the world has to list the WASI imports Rust's std brings in, so I included `wasi:cli/imports`. Second, unlike the runtime, `targets` compares version names exactly: the guest imports WASI 0.2.9, and a world built from the 0.2.12 WIT that ships with Wasmtime fails, although Wasmtime itself links those happily. The same happens with `acme:kv`: checking the 1.0.0 guest against the 1.1.0 WIT reports "missing import named `acme:kv/store@1.0.0`".

The exact-version part is only the default. In wasm-tools 1.264.0 there **is** an opt-in `--semver-compatible` flag, and it changes both results above:

```text
$ wasm-tools component targets ci-world-0.2.12 guest-1.0.0.wasm
error: failed to validate encoded bytes
...
missing import named `wasi:io/poll@0.2.9`

$ wasm-tools component targets --semver-compatible ci-world-0.2.12 guest-1.0.0.wasm
exit status 0

$ wasm-tools component targets ci-world-kv11 guest-1.0.0.wasm
error: ... missing import named `acme:kv/store@1.0.0`

$ wasm-tools component targets --semver-compatible ci-world-kv11 guest-1.0.0.wasm
exit status 0
```

So the original claim "`targets` only accepts exact versions" is wrong for wasm-tools 1.264.0. The accurate rule is: exact matching is the default, `--semver-compatible` performs canonical-name semver matching, and runtime compatibility should still be tested by instantiating against the host you'll ship.

## 5. Resources: own and borrow

A resource is a handle to something that lives on the other side. The design question for each function is whether it borrows the handle for the call or takes ownership of it.

```wit
package acme:blob@1.0.0;

interface store {
  enum error {
    not-found,
  }

  /// A named bucket of string entries, owned by the host.
  resource bucket {
    constructor(name: string);
    get: func(key: string) -> result<string, error>;
    set: func(key: string, value: string);
    len: func() -> u32;
  }

  /// Copy every entry of `src` into `dst`. Both are only borrowed for the call.
  copy-into: func(src: borrow<bucket>, dst: borrow<bucket>);

  /// Take the bucket away from the caller and archive it. Returns its entry count.
  archive: func(b: bucket) -> u32;
}

interface debug {
  log: func(msg: string);
  live-buckets: func() -> u32;
}

world app {
  import store;
  import debug;
  export run: func();
}
```

Methods borrow `self` implicitly. `copy-into` borrows both buckets, so the caller still has them afterwards. `archive` takes a plain `bucket`, which means `own<bucket>`: after the call the caller has nothing. The guest:

```rust
wit_bindgen::generate!({ world: "app", path: "../wit-res" });

use acme::blob::debug::{live_buckets, log};
use acme::blob::store::{Bucket, archive, copy_into};

struct App;

impl Guest for App {
    fn run() {
        let a = Bucket::new("a");
        let b = Bucket::new("b");
        a.set("k1", "v1");
        a.set("k2", "v2");
        log(&format!("guest: made a and b, live buckets = {}", live_buckets()));

        copy_into(&a, &b); // both borrowed: we still own them afterwards
        log(&format!("guest: after copy-into, b.len() = {}, live = {}", b.len(), live_buckets()));

        let n = archive(b); // b is moved: the host owns it now
        log(&format!("guest: archived {n} entries, live = {}", live_buckets()));
        #[cfg(feature = "misuse")]
        log(&format!("{}", b.len()));

        drop(a); // calls the host's drop for a
        log(&format!("guest: dropped a, live = {}", live_buckets()));
    }
}

export!(App);
```

And the host, which logs whether each handle it receives is owned:

```rust
// The generated Bucket is only a marker type in wasmtime 51. ResourceTable
// stores our BucketData, while the generated trait passes Resource<Bucket>.
fn bucket_data<'a>(table: &'a mut ResourceTable, r: &Resource<Bucket>) -> &'a mut BucketData {
    table.get_any_mut(r.rep()).unwrap().downcast_mut::<BucketData>().unwrap()
}

impl acme::blob::store::HostBucket for Host {
    fn new(&mut self, name: String) -> Resource<Bucket> {
        let r = self.table.push(BucketData { name, entries: HashMap::new() }).unwrap();
        Resource::<Bucket>::new_own(r.rep())
    }

    fn len(&mut self, self_: Resource<Bucket>) -> u32 {
        bucket_data(&mut self.table, &self_).entries.len() as u32
    }

    fn drop(&mut self, rep: Resource<Bucket>) -> wasmtime::Result<()> {
        // Re-tag the same raw table slot as the concrete type stored there.
        let d: BucketData = self.table.delete(Resource::<BucketData>::new_own(rep.rep()))?;
        println!("host:  drop called for bucket {:?}", d.name);
        Ok(())
    }
}

impl acme::blob::store::Host for Host {
    fn copy_into(&mut self, src: Resource<Bucket>, dst: Resource<Bucket>) {
        println!("host:  copy-into got src as {} (rep {}), dst as {} (rep {})",
            kind(&src), src.rep(), kind(&dst), dst.rep());
        let entries = bucket_data(&mut self.table, &src).entries.clone();
        bucket_data(&mut self.table, &dst).entries.extend(entries);
    }

    fn archive(&mut self, b: Resource<Bucket>) -> u32 {
        println!("host:  archive got b as {} (rep {})", kind(&b), b.rep());
        let d: BucketData = self.table.delete(Resource::<BucketData>::new_own(b.rep())).unwrap();
        let n = d.entries.len() as u32;
        self.archived.push((d.name, n));
        n
    }
}
```

This is a real version pitfall found during validation: the original draft showed direct typed access through `Resource<BucketData>`, which does not compile against wasmtime 51's generated resource marker. The complete working implementation is `course/02-wasmtime-deep-dives/05-wit-api-design/res-host/src/main.rs`.

```text
$ ./target/release/res-host blob.wasm
host:  bucket constructor -> rep 0
host:  bucket constructor -> rep 1
guest: made a and b, live buckets = 2
host:  copy-into got src as borrow (rep 0), dst as borrow (rep 1)
guest: after copy-into, b.len() = 2, live = 2
host:  archive got b as own (rep 1)
guest: archived 2 entries, live = 1
host:  drop called for bucket "a"
guest: dropped a, live = 0
host:  after run: archived = [("b", 2)]
```

Ownership shows up differently on each side.

- **In the guest,** wit-bindgen maps borrow to `&Bucket` and own to `Bucket`, so Rust's move rules enforce it. Turning on the `misuse` feature, which uses `b` after `archive(b)`, doesn't compile:

```text
$ cargo build -p res-guest --features misuse --target wasm32-wasip2
error[E0382]: borrow of moved value: `b`
  --> res-guest/src/lib.rs:22:28
   |
11 |         let b = Bucket::new("b");
   |             - move occurs because `b` has type `Bucket`, which does not implement the `Copy` trait
...
19 |         let n = archive(b); // b is moved: the host owns it now
   |                         - value moved here
...
22 |         log(&format!("{}", b.len()));
   |                            ^ value borrowed here after move
   |
```

- **On the host,** both arrive as the same type, `Resource<Bucket>`. From the generated trait:

```rust
            pub trait HostBucket {
                fn new(
                    &mut self,
                    name: wasmtime::component::__internal::String,
                ) -> wasmtime::component::Resource<Bucket>;
                fn get(
                    &mut self,
                    self_: wasmtime::component::Resource<Bucket>,
                    key: wasmtime::component::__internal::String,
                ) -> Result<wasmtime::component::__internal::String, Error>;
                fn set(
                    &mut self,
                    self_: wasmtime::component::Resource<Bucket>,
                    key: wasmtime::component::__internal::String,
                    value: wasmtime::component::__internal::String,
                ) -> ();
                fn len(&mut self, self_: wasmtime::component::Resource<Bucket>) -> u32;
                fn drop(
                    &mut self,
                    rep: wasmtime::component::Resource<Bucket>,
                ) -> wasmtime::Result<()>;
            }
            pub trait Host: HostBucket {
                /// Copy every entry of `src` into `dst`. Both are only borrowed for the call.
                fn copy_into(
                    &mut self,
                    src: wasmtime::component::Resource<Bucket>,
                    dst: wasmtime::component::Resource<Bucket>,
                ) -> ();
                /// Take the bucket away from the caller and archive it. Returns its entry count.
                fn archive(&mut self, b: wasmtime::component::Resource<Bucket>) -> u32;
            }
```

The only difference at runtime is `Resource::owned()`, as the log shows: `borrow` for `copy-into`, `own` for `archive`. The host must honour it itself. On an owned handle it's responsible for the entry: `archive` deletes it from the table and keeps the data. On a borrowed one it must not keep or delete anything after the call returns. And `drop` runs when the guest drops a handle it still owns, which is how `a` ended.

A guest that isn't written in Rust has no compiler to stop it using `b` after `archive`. The component model catches that at runtime instead: the handle is gone from the guest's table, so the call traps. I didn't build a guest to show that trap.

## 6. Designing for change

What follows from lessons 1 to 5, as rules for an interface other teams build against. Each is tied to what was shown above; the advice beyond that is my judgement.

1.  **Give errors room to grow from day one.** Adding an enum case is breaking (lesson 2). So the first version should have a catch-all, for example `variant error { not-found, denied, other(string) }`. A later host can report a new failure as `other("quota exceeded")` without changing the type, and add a proper case at the next major.
2.  **Add functions, never parameters.** A new parameter breaks every caller, even as an `option`. Add `set-with-ttl` beside `set` instead, marked `@since`.
3.  **Prefer a resource with methods over a record when the shape may grow.** Adding a field to a record changes its type; adding a method to a resource adds a function. (The record case follows from the same type check; I didn't run it.)
4.  **Borrow by default, own only to transfer.** Borrowing leaves the caller in charge of lifetime and is what methods do. Take `own` only when the callee really keeps the thing, like `archive`, and say so in the doc comment, because on the host side the type won't remind anyone.
5.  **Hand out resources, not ids, for things with a lifetime.** A string id can be forged, guessed or used after it's gone. A handle can't be forged, is scoped to one instance's table, and gets a `drop` when the owner lets go.
6.  **Keep interfaces small and let consumers build worlds.** Matching and type checking are per interface. A host can add an interface without touching the others, and a consumer imports only what it calls.
7.  **Experiment behind `@unstable`,** and promote with `@since`.
8.  **Bump the major when you must, and serve both for a while.** 2.0.0 shares no matching with 1.x (lesson 1). A host can define `@1.x` and `@2.0.0` side by side so old and new components both run during a migration. I didn't run a host with two major versions linked at once.
9.  **Test the matrix, not the version number.** Instantiate every supported guest version against the host you're about to ship. That is what caught both of lesson 2's "minor" breaks.

## 7. Lab: will it link?

Pick a host version and a guest. The diff shows the guest's WIT (red, removed) against the host's (green, added). Predict, then see the real run. All 27 results were captured from `kv-host` on Wasmtime 51; nothing here is simulated.

> ▶ **Interactive: 7. Lab: will it link?** — this runs live in the browser on the [original page](https://claude.ai/artifact/HgtZrvYoWWLQBbdeDBbj95#lab) (controls: “It links”, “It fails”).

<details><summary>Show all 27 results (try predicting first)</summary>

Results of all 27 runs captured on the page (rows: host provides; columns: guest built against):

| host \\ guest | 1.0.0 | 1.1.0 | 0.2.0 |
|---|---|---|---|
| 1.0.0 | ✓ links | ✗ fails | ✗ fails |
| 1.0.1 | ✓ links | ✗ fails | ✗ fails |
| 1.1.0 | ✓ links | ✓ links | ✗ fails |
| 1.1.0-enum | ✗ fails | ✗ fails | ✗ fails |
| 1.1.0-param | ✗ fails | ✗ fails | ✗ fails |
| 2.0.0 | ✗ fails | ✗ fails | ✗ fails |
| 0.2.0 | ✗ fails | ✗ fails | ✓ links |
| 0.2.1 | ✗ fails | ✗ fails | ✓ links |
| 0.3.0 | ✗ fails | ✗ fails | ✗ fails |

</details>

Things to notice:

- The diff alone doesn't decide it. 1.1.0 against the 1.0.0 guest has more green than 1.0.1, and both run; the enum change is one green line, and it fails.
- Same diff, different direction: the 1.0.0 host with the 1.1.0 guest is the 1.1.0 host with the 1.0.0 guest reversed, and only one of them runs.
- Only 6 of 27 pairs run.

## Quiz

Eight questions.

**1.** A guest imports `acme:kv/store@1.0.0`; the host defines `@1.1.0`. What happens first?

- (a) Instantiation fails: the names differ
- (b) Wasmtime matches them by semver, then type-checks each imported function
- (c) Wasmtime renames the import
- (d) Only a warning

<details><summary>Answer</summary>

**(b)** Wasmtime matches them by semver, then type-checks each imported function

Same major version, so it matches. The type check decides the rest.

</details>

**2.** Which change, published as 1.1.0, still let the 1.0.0 guest run?

- (a) Adding a case to the error enum
- (b) Adding `ttl-secs: option<u32>` to set
- (c) Adding a new delete function
- (d) All three

<details><summary>Answer</summary>

**(c)** Adding a new delete function

Extra functions aren't checked because the guest never imported them. The other two change existing types.

</details>

**3.** The 2.0.0 host says '`get` has the wrong type: function implementation is missing'. What's the real cause?

- (a) get's signature changed
- (b) No instance matched: 2.0.0 isn't semver-compatible with a 1.0.0 import
- (c) The guest is corrupted
- (d) WASI is missing

<details><summary>Answer</summary>

**(b)** No instance matched: 2.0.0 isn't semver-compatible with a 1.0.0 import

When every function reports missing, suspect the version.

</details>

**4.** Which pairs match for a 0.2.0 import?

- (a) 0.2.1 and 0.3.0
- (b) 0.2.1 only
- (c) Any 0.x
- (d) Only 0.2.0 exactly

<details><summary>Answer</summary>

**(b)** 0.2.1 only

For 0.x, the minor version acts as the major.

</details>

**5.** What does `@since(version = 1.2.0)` inside a 1.1.0 package do?

- (a) Hides the item
- (b) The WIT parser rejects it: the gate references an unreleased version
- (c) Nothing
- (d) Makes the item optional at runtime

<details><summary>Answer</summary>

**(b)** The WIT parser rejects it: the gate references an unreleased version

Gates are checked against the package version, but never change the binary.

</details>

**6.** `wasm-tools component targets` rejected the guest against a world built from WASI 0.2.12. Why?

- (a) The guest is broken
- (b) targets compares import versions exactly; the guest imports 0.2.9
- (c) targets ignores WASI
- (d) It needs --features

<details><summary>Answer</summary>

**(b)** targets compares import versions exactly; the guest imports 0.2.9

The runtime links 0.2.9 to 0.2.12 by semver; targets doesn't.

</details>

**7.** On the host, how do you tell an `own` handle from a `borrow`?

- (a) Different Rust types
- (b) Resource::owned()
- (c) The rep number
- (d) You can't

<details><summary>Answer</summary>

**(b)** Resource::owned()

Both are Resource\<T\>. In the guest, Rust's types (&Bucket and Bucket) enforce it at compile time.

</details>

**8.** You'll need new error kinds later. What should version 1.0.0 do?

- (a) Use a string for errors
- (b) Include a catch-all case like other(string) in the error variant
- (c) Leave errors out
- (d) Add cases in minor versions

<details><summary>Answer</summary>

**(b)** Include a catch-all case like other(string) in the error variant

New cases change the type. A catch-all lets new failures fit the existing type until the next major.

</details>

## What I couldn't check

- I tested enum cases and parameters. Records, variants, flags, result payloads and resource methods follow from the same structural check, but I didn't run each.
- I didn't run a host with two major versions linked at once, a guest built with an `@unstable` feature enabled, or a non-Rust guest using a moved handle.
- `wasm-tools component targets` may have options I missed; I only found that it compares versions exactly in 1.264.
- All of this is Wasmtime's behaviour. jco and other runtimes may match versions differently; I didn't compare.
- Publishing WIT packages to a registry (`wkg`, OCI) isn't covered.
- I ran the lab in Node with jsdom, not in a browser.

## End of the series

Five deep dives: embedding Wasmtime, hardening it for many tenants, making fresh instances cheap, async with WASI 0.3, and the interfaces that hold it all together. The common thread is that the component model's guarantees are real, but they're checked at specific moments, and knowing those moments is most of the design work.

Code blocks are excerpts of the source that was compiled; transcripts are pasted unedited from the runs, except where two runs are shown together. The lab's results are the captured output of all 27 host and guest pairs.
