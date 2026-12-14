use anyhow::Result;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

wasmtime::component::bindgen!({ world: "service", path: "../wit" });

struct Host {
    wasi: WasiCtx,
    table: ResourceTable,
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

fn linker(engine: &Engine) -> Result<Linker<Host>> {
    let mut linker = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Ok(linker)
}

fn new_store(engine: &Engine) -> Store<Host> {
    Store::new(
        engine,
        Host {
            wasi: WasiCtxBuilder::new().build(),
            table: ResourceTable::new(),
        },
    )
}

fn ms(d: Duration) -> String {
    format!("{:8.3} ms", d.as_secs_f64() * 1e3)
}

fn artifact(path: &str) -> String {
    if std::path::Path::new(path).exists() {
        path.to_string()
    } else if let Some(stripped) = path.strip_prefix("../") {
        stripped.to_string()
    } else {
        path.to_string()
    }
}

fn breakdown(file: &str) -> Result<()> {
    let step = |label: &str, t: Instant| println!("{label:<44}{}", ms(t.elapsed()));

    let t = Instant::now();
    let engine = Engine::default();
    step("Engine::default()", t);

    let file = &artifact(file);
    let bytes = std::fs::read(file)?;
    let t = Instant::now();
    let component = Component::new(&engine, &bytes)?;
    step(&format!("Component::new ({} KiB of wasm)", bytes.len() >> 10), t);

    let t = Instant::now();
    let cwasm = engine.precompile_component(&bytes)?;
    step(&format!("engine.precompile_component (-> {} KiB)", cwasm.len() >> 10), t);
    let cfile = format!("{file}.cwasm");
    std::fs::write(&cfile, &cwasm)?;

    let t = Instant::now();
    let component2 = unsafe { Component::deserialize_file(&engine, &cfile)? };
    step("Component::deserialize_file (mmap .cwasm)", t);
    drop(component2);

    let t = Instant::now();
    let linker = linker(&engine)?;
    step("Linker::new + add WASI", t);

    let t = Instant::now();
    let mut store = new_store(&engine);
    let svc = Service::instantiate(&mut store, &component, &linker)?;
    step("Store::new + Service::instantiate", t);

    let t = Instant::now();
    let pre = ServicePre::new(linker.instantiate_pre(&component)?)?;
    step("linker.instantiate_pre (once)", t);

    let t = Instant::now();
    let mut store2 = new_store(&engine);
    let svc2 = pre.instantiate(&mut store2)?;
    step("Store::new + ServicePre::instantiate", t);
    drop(svc2);

    let t = Instant::now();
    let r = svc.call_handle(&mut store, "is-prime 33554393")?;
    step("first request", t);
    println!("  -> {r}");
    let t = Instant::now();
    let r = svc.call_handle(&mut store, "is-prime 1000003")?;
    step("second request, same instance", t);
    println!("  -> {r}");
    Ok(())
}

fn engine(strategy: &str) -> Result<Engine> {
    let mut config = Config::new();
    match strategy {
        "on-demand" => {}
        "on-demand-no-cow" => {
            config.memory_init_cow(false);
        }
        "pooling" | "pooling-resident" | "pooling-pagemap" | "pooling-batch" => {
            let mut pool = PoolingAllocationConfig::default();
            pool.total_component_instances(200)
                .total_core_instances(600)
                .total_memories(200)
                .total_tables(600)
                .max_memory_size(64 << 20);
            if strategy == "pooling-resident" {
                pool.linear_memory_keep_resident(2 << 20)
                    .table_keep_resident(64 << 10);
            }
            if strategy == "pooling-pagemap" {
                pool.pagemap_scan(wasmtime::Enabled::Yes);
            }
            if strategy == "pooling-batch" {
                pool.decommit_batch_size(64);
            }
            config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
        }
        _ => anyhow::bail!("unknown strategy {strategy}"),
    }
    Ok(Engine::new(&config)?)
}

fn matrix() -> Result<()> {
    println!("component         allocator             instantiate instantiate + request");
    for file in ["warm.wasm", "warm-wizer.wasm"] {
        for strategy in ["on-demand", "on-demand-no-cow", "pooling"] {
            let engine = engine(strategy)?;
            let component = Component::from_file(&engine, file)?;
            let linker = linker(&engine)?;
            let pre = ServicePre::new(linker.instantiate_pre(&component)?)?;

            let start = Instant::now();
            for _ in 0..500 {
                let mut store = new_store(&engine);
                let svc = pre.instantiate(&mut store)?;
                drop((svc, store));
            }
            let instantiate = start.elapsed() / 500;

            let start = Instant::now();
            for _ in 0..30 {
                let mut store = new_store(&engine);
                let svc = pre.instantiate(&mut store)?;
                let _ = svc.call_handle(&mut store, "is-prime 33554393")?;
            }
            let both = start.elapsed() / 30;
            println!(
                "{:<17} {:<21} {:>8.1} µs {:>14.3} ms",
                file.trim_start_matches("../"),
                strategy,
                instantiate.as_secs_f64() * 1e6,
                both.as_secs_f64() * 1e3
            );
        }
    }
    Ok(())
}

fn load(threads: usize, per_thread: usize, mode: &str, file: &str, strategy: &str) -> Result<()> {
    let engine = engine(strategy)?;
    let file = &artifact(file);
    let component = Component::from_file(&engine, file)?;
    let pre = Arc::new(ServicePre::new(linker(&engine)?.instantiate_pre(&component)?)?);
    let fresh = mode == "fresh";
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|i| {
            let (engine, pre) = (engine.clone(), pre.clone());
            std::thread::spawn(move || -> Result<(Vec<Duration>, String)> {
                let mut lat = Vec::with_capacity(per_thread);
                let mut kept = None;
                let mut last = String::new();
                for r in 0..per_thread {
                    let t = Instant::now();
                    if fresh || kept.is_none() {
                        let mut s = new_store(&engine);
                        let svc = pre.instantiate(&mut s)?;
                        kept = Some((s, svc));
                    }
                    let (s, svc) = kept.as_mut().unwrap();
                    let q = if r + 1 == per_thread {
                        "count".to_string()
                    } else {
                        format!("is-prime {}", 1_000_003 + 2 * (i * per_thread + r))
                    };
                    last = svc.call_handle(s, &q)?;
                    if fresh {
                        kept = None;
                    }
                    lat.push(t.elapsed());
                }
                Ok((lat, last))
            })
        })
        .collect();
    let mut all = Vec::new();
    let mut last = String::new();
    for h in handles {
        let (l, s) = h.join().unwrap()?;
        all.extend(l);
        last = s;
    }
    let wall = start.elapsed();
    all.sort();
    let pct = |p: f64| all[((all.len() as f64 * p) as usize).min(all.len() - 1)];
    println!(
        "{mode:<6} {threads} threads x {per_thread} on {} ({strategy}): {:>8.0} req/s   p50 {:>8.1} µs   p99 {:>8.1} µs   max {:>8.1} µs",
        file.trim_start_matches("../"),
        all.len() as f64 / wall.as_secs_f64(),
        pct(0.50).as_secs_f64() * 1e6,
        pct(0.99).as_secs_f64() * 1e6,
        all[all.len() - 1].as_secs_f64() * 1e6
    );
    println!("       last thread's final \"count\": {last}");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("breakdown") => breakdown(args.get(2).map(String::as_str).unwrap_or("../warm.wasm")),
        Some("matrix") => matrix(),
        Some("load") => load(
            args.get(2).and_then(|x| x.parse().ok()).unwrap_or(4),
            args.get(3).and_then(|x| x.parse().ok()).unwrap_or(5000),
            args.get(4).map(String::as_str).unwrap_or("fresh"),
            args.get(5).map(String::as_str).unwrap_or("../warm-wizer.wasm"),
            args.get(6).map(String::as_str).unwrap_or("pooling"),
        ),
        _ => {
            eprintln!("usage: cold-host breakdown [file] | matrix | load <threads> <per-thread> <fresh|reuse> [file] [strategy]");
            std::process::exit(2);
        }
    }
}
