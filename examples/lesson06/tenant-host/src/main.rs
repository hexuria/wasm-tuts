use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::Result as AnyResult;
use wasmtime::component::{Component, HasSelf, Linker, Resource, ResourceTable};
use wasmtime::{
    Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig, ResourceLimiter, Store,
    StoreLimits, StoreLimitsBuilder, UpdateDeadline,
};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

wasmtime::component::bindgen!({
    world: "plugin-world",
    path: "../wit",
    with: { "demo:host/kv.bucket": BucketHandle },
    imports: { default: trappable },
});

use demo::host::kv::{Error as KvError, HostBucket};
use demo::host::logging::Level;

pub struct BucketHandle {
    name: String,
}

struct Limits {
    inner: StoreLimits,
    verbose: bool,
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        max: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let ok = self.inner.memory_growing(current, desired, max)?;
        if self.verbose {
            println!(
                "  [limiter] memory {} KiB -> {} KiB: {}",
                current >> 10,
                desired >> 10,
                if ok { "allowed" } else { "refused" }
            );
        }
        Ok(ok)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        max: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.inner.table_growing(current, desired, max)
    }

    fn instances(&self) -> usize {
        self.inner.instances()
    }

    fn memories(&self) -> usize {
        self.inner.memories()
    }

    fn tables(&self) -> usize {
        self.inner.tables()
    }
}

struct Host {
    table: ResourceTable,
    wasi: WasiCtx,
    buckets: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    quota: u64,
    limits: Limits,
}

impl Host {
    fn new(wasi: WasiCtx, limits: StoreLimits, verbose: bool) -> Self {
        let mut buckets = BTreeMap::new();
        buckets.insert("stats".to_string(), BTreeMap::new());
        Host {
            table: ResourceTable::new(),
            wasi,
            buckets,
            quota: 1024,
            limits: Limits {
                inner: limits,
                verbose,
            },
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
        let name = &self.table.get(&this)?.name;
        Ok(self.buckets[name].keys().cloned().collect())
    }

    fn drop(&mut self, this: Resource<BucketHandle>) -> wasmtime::Result<()> {
        self.table.delete(this)?;
        Ok(())
    }
}

fn component(engine: &Engine) -> AnyResult<Component> {
    Ok(Component::from_file(engine, "tenant.wasm")?)
}

fn linker(engine: &Engine) -> AnyResult<Linker<Host>> {
    let mut linker = Linker::new(engine);
    PluginWorld::add_to_linker::<Host, HasSelf<Host>>(&mut linker, |h| h)?;
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Ok(linker)
}

fn store(engine: &Engine, limits: StoreLimits, verbose: bool) -> Store<Host> {
    let wasi = WasiCtxBuilder::new().build();
    let mut s = Store::new(engine, Host::new(wasi, limits, verbose));
    s.limiter(|h| &mut h.limits);
    s
}

fn describe_error(e: &wasmtime::Error) -> String {
    let text = format!("{e:?}");
    if text.contains("all fuel consumed") {
        format!("Trap::OutOfFuel ({text})")
    } else if text.contains("interrupt") {
        format!("Trap::Interrupt ({text})")
    } else if text.contains("cannot enter component instance") {
        format!("Trap::CannotEnterComponent ({text})")
    } else if text.contains("unreachable") {
        format!("Trap::UnreachableCodeReached ({text})")
    } else if text.contains("call stack exhausted") {
        format!("Trap::StackOverflow ({text})")
    } else {
        format!("host error: {text}")
    }
}

fn run(s: &mut Store<Host>, p: &PluginWorld, events: &[String], fuel: bool) {
    for ev in events {
        let before = if fuel { s.get_fuel().ok() } else { None };
        let t = Instant::now();
        let result = p.demo_host_plugin().call_handle(&mut *s, ev);
        let elapsed = t.elapsed();
        match result {
            Ok(Ok(v)) => println!("{ev:?} -> Ok({v:?}) in {elapsed:.2?}"),
            Ok(Err(e)) => println!("{ev:?} -> Err({e:?}) in {elapsed:.2?}"),
            Err(e) => println!("{ev:?} -> {} after {elapsed:.2?}", describe_error(&e)),
        }
        if let Some(before) = before {
            if let Ok(after) = s.get_fuel() {
                println!("  fuel used {}", before.saturating_sub(after));
            }
        }
    }
}

fn tenant_store(engine: &Engine, name: &str) -> AnyResult<Store<Host>> {
    let dir = format!("tenants/{name}");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(format!("{dir}/secret.txt"), format!("{name}'s secret"))?;
    let wasi = WasiCtxBuilder::new()
        .env("TENANT", name)
        .preopened_dir(&dir, "/data", FsPerms::ReadWrite)?
        .build();
    let mut s = Store::new(
        engine,
        Host::new(
            wasi,
            StoreLimitsBuilder::new().memory_size(64 << 20).build(),
            false,
        ),
    );
    s.limiter(|h| &mut h.limits);
    s.data_mut().table.set_max_capacity(1000);
    s.epoch_deadline_trap();
    s.set_epoch_deadline(20);
    Ok(s)
}

fn main() -> AnyResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(mode) = args.first().map(String::as_str) else {
        eprintln!("usage: tenant-host <fuel|epoch|bench|memory|table|stack|pool|isolate> ...");
        std::process::exit(2);
    };
    let rest = &args[1..];
    match mode {
        "fuel" => {
            let mut config = Config::new();
            config.consume_fuel(true);
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, StoreLimits::default(), false);
            s.set_fuel(rest[0].parse()?)?;
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            println!("fuel left after instantiation: {}", s.get_fuel()?);
            run(&mut s, &p, &rest[1..], true);
        }
        "epoch" => {
            let mut config = Config::new();
            config.epoch_interruption(true);
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let ticks: u64 = rest[0].parse()?;
            let tick_ms: u64 = rest[1].parse()?;
            let mut extensions: u32 = rest[2].parse()?;
            let e = engine.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(tick_ms));
                e.increment_epoch();
            });
            let mut s = store(&engine, StoreLimits::default(), false);
            if std::env::var_os("SKIP_DEADLINE_FIX").is_none() {
                s.set_epoch_deadline(ticks);
            }
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            let start = Instant::now();
            s.epoch_deadline_callback(move |_| {
                if extensions == 0 {
                    println!("  [deadline] reached at {:.0?}, interrupting", start.elapsed());
                    return Ok(UpdateDeadline::Interrupt);
                }
                extensions -= 1;
                println!("  [deadline] reached at {:.0?}, granting {ticks} more ticks", start.elapsed());
                Ok(UpdateDeadline::Continue(ticks))
            });
            for ev in &rest[3..] {
                s.set_epoch_deadline(ticks);
                run(&mut s, &p, std::slice::from_ref(ev), false);
            }
        }
        "bench" => {
            let n: u64 = rest.first().map(|x| x.parse()).transpose()?.unwrap_or(50_000_000);
            for (label, fuel, epoch) in [("no interruption", false, false), ("fuel", true, false), ("epoch", false, true)] {
                let mut config = Config::new();
                config.consume_fuel(fuel);
                config.epoch_interruption(epoch);
                let engine = Engine::new(&config)?;
                let (c, l) = (component(&engine)?, linker(&engine)?);
                let mut best = Duration::MAX;
                for _ in 0..15 {
                    let mut s = store(&engine, StoreLimits::default(), false);
                    if fuel { s.set_fuel(u64::MAX / 4)?; }
                    if epoch { s.set_epoch_deadline(u64::MAX / 4); }
                    let p = PluginWorld::instantiate(&mut s, &c, &l)?;
                    let t = Instant::now();
                    let r = p.demo_host_plugin().call_handle(&mut s, &format!("work {n}"));
                    best = best.min(t.elapsed());
                    r?;
                }
                println!("{label:<16} best of 15: {:.2?}", best);
            }
            for pooling in [false, true] {
                let mut config = Config::new();
                if pooling {
                    let mut pool = PoolingAllocationConfig::default();
                    pool.max_memory_size(64 << 20);
                    config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
                }
                let engine = Engine::new(&config)?;
                let (c, l) = (component(&engine)?, linker(&engine)?);
                let pre = l.instantiate_pre(&c)?;
                let t = Instant::now();
                const N: usize = 20_000;
                for _ in 0..N {
                    let mut s = store(&engine, StoreLimits::default(), false);
                    let _ = pre.instantiate(&mut s)?;
                }
                println!("{}  20000 store+instantiate: {:.2?} each", if pooling { "pooling" } else { "on-demand" }, t.elapsed() / N as u32);
            }
        }
        "memory" => {
            let mib: usize = rest[0].parse()?;
            let trap = std::env::var_os("TRAP_ON_GROW").is_some();
            let limits = StoreLimitsBuilder::new()
                .memory_size(mib << 20)
                .trap_on_grow_failure(trap)
                .build();
            let engine = Engine::default();
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, limits, true);
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            run(&mut s, &p, &rest[1..], false);
        }
        "table" => {
            let engine = Engine::default();
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, StoreLimits::default(), false);
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            println!("WASI already holds {} table entries", s.data().table.len());
            s.data_mut().table.set_max_capacity(rest[0].parse()?);
            run(&mut s, &p, &rest[1..], false);
        }
        "stack" => {
            let mut config = Config::new();
            config.max_wasm_stack(rest[0].parse::<usize>()? << 10);
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, StoreLimits::default(), false);
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            run(&mut s, &p, &rest[1..], false);
        }
        "pool" => {
            let mut pool = PoolingAllocationConfig::default();
            pool.total_component_instances(rest[0].parse()?);
            pool.max_memory_size(rest[1].parse::<usize>()? << 20);
            let mut config = Config::new();
            config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut live = Vec::new();
            loop {
                let mut s = store(&engine, StoreLimits::default(), false);
                match PluginWorld::instantiate(&mut s, &c, &l) {
                    Ok(p) => live.push((s, p)),
                    Err(e) => {
                        println!("instance {} failed: {e}", live.len() + 1);
                        for cause in e.chain().skip(1) {
                            println!("  caused by: {cause}");
                        }
                        break;
                    }
                }
            }
            println!("{} instances live", live.len());
            if !live.is_empty() && rest.len() > 2 {
                let (s, p) = &mut live[0];
                run(s, p, &rest[2..], false);
            }
            if !live.is_empty() {
                live.truncate(live.len() - 1);
                let mut s = store(&engine, StoreLimits::default(), false);
                println!(
                    "after dropping one store: {}",
                    PluginWorld::instantiate(&mut s, &c, &l)
                        .map(|_| "instantiated")
                        .unwrap_or("still full")
                );
            }
        }
        "isolate" => {
            let mut config = Config::new();
            config.epoch_interruption(true);
            let engine = Engine::new(&config)?;
            let c = component(&engine)?;
            let l = linker(&engine)?;
            let e = engine.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(10));
                e.increment_epoch();
            });
            let start = Instant::now();
            let mut handles = Vec::new();
            for (name, events) in [
                ("a", vec!["hello x".to_string(), "whoami".to_string(), "ls /data".to_string(), "read /data/secret.txt".to_string(), "read /data/../b/secret.txt".to_string(), "ls /".to_string(), "write /data/note.txt hi from a".to_string(), "spin".to_string(), "whoami".to_string()]),
                ("b", vec!["hello x".to_string(), "whoami".to_string(), "read /data/secret.txt".to_string(), "read /data/note.txt".to_string(), "work 20000000".to_string(), "work 20000000".to_string(), "work 20000000".to_string(), "work 20000000".to_string()]),
            ] {
                let (engine, c, l) = (engine.clone(), c.clone(), l.clone());
                handles.push(std::thread::spawn(move || -> AnyResult<()> {
                    let mut s = tenant_store(&engine, name)?;
                    let p = PluginWorld::instantiate(&mut s, &c, &l)?;
                    for ev in events {
                        let t = Instant::now();
                        let r = p.demo_host_plugin().call_handle(&mut s, &ev);
                        let elapsed = t.elapsed();
                        let text = match r {
                            Ok(Ok(v)) => format!("Ok({v:?})"),
                            Ok(Err(e)) => format!("Err({e:?})"),
                            Err(e) => describe_error(&e),
                        };
                        println!("[{:>4} ms] tenant {name}: {ev:?} -> {text} ({elapsed:.0?})", start.elapsed().as_millis());
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().unwrap()?;
            }
        }
        _ => anyhow::bail!("unknown mode {mode}"),
    }
    Ok(())
}
