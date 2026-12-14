use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::Result as AnyResult;
use wasmtime::component::{Component, Func, HasSelf, Linker, Resource, ResourceTable, Val};
use wasmtime::{Engine, Store};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

wasmtime::component::bindgen!({
    world: "plugin-world",
    path: "../wit",
    with: { "demo:host/kv.bucket": BucketHandle },
    imports: { default: trappable },
});

use demo::host::kv::{Error as KvError, HostBucket};
use demo::host::logging::Level;

/// What one entry in the host's ResourceTable holds for a `bucket`.
pub struct BucketHandle {
    name: String,
}

/// The `T` in `Store<T>`: everything host functions can reach.
struct Host {
    table: ResourceTable,
    wasi: WasiCtx,
    buckets: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    quota: u64,
}

impl Host {
    fn new(wasi: WasiCtx) -> Self {
        let mut buckets = BTreeMap::new();
        buckets.insert("stats".to_string(), BTreeMap::new());
        Host {
            table: ResourceTable::new(),
            wasi,
            buckets,
            quota: 1024,
        }
    }
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl demo::host::logging::Host for Host {
    fn log(&mut self, level: Level, msg: String) -> wasmtime::Result<()> {
        println!("  [guest log {level:?}] {msg}");
        Ok(())
    }
}

impl demo::host::kv::Host for Host {}

impl HostBucket for Host {
    fn open(&mut self, name: String) -> wasmtime::Result<std::result::Result<Resource<BucketHandle>, KvError>> {
        if !self.buckets.contains_key(&name) {
            return Ok(Err(KvError::NoSuchBucket(name)));
        }
        let res = self.table.push(BucketHandle { name: name.clone() })?;
        println!("  [host] open({name:?}) -> table rep {}", res.rep());
        Ok(Ok(res))
    }

    fn get(&mut self, this: Resource<BucketHandle>, key: String) -> wasmtime::Result<Option<Vec<u8>>> {
        let name = &self.table.get(&this)?.name;
        Ok(self.buckets[name].get(&key).cloned())
    }

    fn set(
        &mut self,
        this: Resource<BucketHandle>,
        key: String,
        value: Vec<u8>,
    ) -> wasmtime::Result<std::result::Result<(), KvError>> {
        if key.contains('\0') {
            wasmtime::bail!("bucket key contains a NUL byte");
        }
        if value.len() as u64 > self.quota {
            return Ok(Err(KvError::QuotaExceeded(self.quota)));
        }
        let name = self.table.get(&this)?.name.clone();
        self.buckets.get_mut(&name).unwrap().insert(key, value);
        Ok(Ok(()))
    }

    fn keys(&mut self, this: Resource<BucketHandle>) -> wasmtime::Result<Vec<String>> {
        println!(
            "  [host] keys() on rep {}, owned: {}",
            this.rep(),
            this.owned()
        );
        let name = &self.table.get(&this)?.name;
        Ok(self.buckets[name].keys().cloned().collect())
    }

    fn drop(&mut self, this: Resource<BucketHandle>) -> wasmtime::Result<()> {
        let rep = this.rep();
        let b = self.table.delete(this)?;
        println!("  [host] drop bucket {:?} (table rep {rep})", b.name);
        Ok(())
    }
}

fn print_live_table(table: &mut ResourceTable) {
    for rep in 0..16 {
        if let Ok(entry) = table.get_any_mut(rep) {
            println!("  live rep {rep}: {}", std::any::type_name_of_val(entry));
        }
    }
}

fn run() -> AnyResult<()> {
    let mut dynamic = false;
    let mut with_wasi = false;
    let mut bare = false;
    let mut positional = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--dynamic" => dynamic = true,
            "--wasi" => with_wasi = true,
            "--wasi-bare" => bare = true,
            _ => positional.push(arg),
        }
    }
    if positional.len() < 2 {
        eprintln!("usage: host [--dynamic] [--wasi|--wasi-bare] <plugin.wasm> <event>...");
        std::process::exit(2);
    }
    let path = positional.remove(0);
    let events = positional;

    let engine = Engine::default();
    let t = Instant::now();
    let component = Component::from_file(&engine, &path)?;
    println!("compiled {path} in {:?}", t.elapsed());

    let mut linker = Linker::new(&engine);
    PluginWorld::add_to_linker::<Host, HasSelf<Host>>(&mut linker, |h| h)?;

    let stdout = MemoryOutputPipe::new(4096);
    let mut b = WasiCtxBuilder::new();
    if bare {
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    }
    if with_wasi {
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
        b.stdout(stdout.clone())
            .inherit_stderr()
            .env("PLUGIN_USER", "ada");
    }
    let mut store = Store::new(&engine, Host::new(b.build()));

    if dynamic {
        let ty = component.component_type();
        for (name, _) in ty.imports(&engine) {
            println!("import {name}");
        }
        for (name, _) in ty.exports(&engine) {
            println!("export {name}");
        }
        let instance = linker.instantiate(&mut store, &component)?;
        let iface = instance
            .get_export_index(&mut store, None, "demo:host/plugin@0.1.0")
            .expect("plugin interface");
        let idx = instance
            .get_export_index(&mut store, Some(&iface), "handle")
            .unwrap();
        let func: Func = instance.get_func(&mut store, idx).unwrap();
        for event in &events {
            let mut results = [Val::Bool(false)];
            match func.call(&mut store, &[Val::String(event.clone())], &mut results) {
                Ok(()) => println!("handle({event:?}) -> {:?}", results[0]),
                Err(e) => println!("handle({event:?}) -> trap: {e:?}"),
            }
        }
        return Ok(());
    }

    let t = Instant::now();
    let plugin = PluginWorld::instantiate(&mut store, &component, &linker)?;
    println!("instantiated in {:?}", t.elapsed());

    for event in &events {
        println!("handle({event:?})");
        match plugin.demo_host_plugin().call_handle(&mut store, event) {
            Ok(Ok(s)) => println!("  -> Ok({s:?})"),
            Ok(Err(e)) => println!("  -> Err({e:?})"),
            Err(trap) => println!("  -> trap: {trap:?}"),
        }
        println!("  host table: {} live entries", store.data().table.len());
    }
    if std::env::var_os("SHOW_TABLE").is_some() {
        print_live_table(&mut store.data_mut().table);
    }
    if with_wasi {
        println!("captured stdout: {:?}", String::from_utf8_lossy(&stdout.contents()));
    }
    Ok(())
}

fn main() -> AnyResult<()> {
    run()
}
