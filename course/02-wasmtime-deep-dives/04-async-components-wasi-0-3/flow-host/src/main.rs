use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use anyhow::Result;
use futures::future::try_join_all;
use tokio::sync::{mpsc, oneshot};
use wasmtime::component::{
    Accessor, Component, FutureConsumer, HasSelf, Linker, ResourceTable, Source, StreamConsumer,
    StreamReader, StreamResult,
};
use wasmtime::{Config, Engine, Store, StoreContextMut};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

wasmtime::component::bindgen!({ world: "flow", path: "../wit" });

struct Host {
    wasi: WasiCtx,
    table: ResourceTable,
    start: Instant,
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl demo::flow::clock::HostWithStore<Host> for HasSelf<Host> {
    async fn sleep(_accessor: &Accessor<Host, Self>, ms: u32) {
        tokio::time::sleep(Duration::from_millis(ms.into())).await;
    }
}

impl demo::flow::clock::Host for Host {
    fn sleep_blocking(&mut self, ms: u32) {
        std::thread::sleep(Duration::from_millis(ms.into()));
    }

    fn now_ms(&mut self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

fn t(start: Instant) -> String {
    format!("{:>5} ms", start.elapsed().as_millis())
}

/// Host end of a guest's stream<u32>: forward each item to a channel.
struct ToChannel(mpsc::UnboundedSender<u32>);

impl<D> StreamConsumer<D> for ToChannel {
    type Item = u32;

    fn poll_consume(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut src: Source<'_, u32>,
        _finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        let mut buf = Vec::with_capacity(64);
        src.read(&mut store, &mut buf)?;
        for x in buf {
            let _ = self.0.send(x);
        }
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

/// Host end of a guest's future<string>: hand the value to a oneshot.
struct ToOneshot(Option<oneshot::Sender<String>>);

impl<D> FutureConsumer<D> for ToOneshot {
    type Item = String;

    fn poll_consume(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut src: Source<'_, String>,
        _finish: bool,
    ) -> Poll<wasmtime::Result<()>> {
        let mut v = None;
        src.read(&mut store, &mut v)?;
        if let (Some(v), Some(tx)) = (v, self.0.take()) {
            let _ = tx.send(v);
        }
        Poll::Ready(Ok(()))
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "overlap".to_string());
    let n: usize = std::env::args()
        .nth(2)
        .and_then(|x| x.parse().ok())
        .unwrap_or(1000);
    let engine = Engine::new(&Config::new())?;
    let component = Component::from_file(&engine, "flow.wasm")?;
    let mut linker = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
    Flow::add_to_linker::<_, HasSelf<Host>>(&mut linker, |h| h)?;

    let start = Instant::now();
    let host = Host {
        wasi: WasiCtx::builder().build(),
        table: ResourceTable::new(),
        start,
    };
    let mut store = Store::new(&engine, host);
    let instance = linker.instantiate_async(&mut store, &component).await?;
    let flow = Flow::new(&mut store, &instance)?;
    let api_idx = instance
        .get_export_index(&mut store, None, "demo:flow/api@0.1.0")
        .unwrap();
    let sync_idx = instance
        .get_export_index(&mut store, Some(&api_idx), "slow-echo-sync")
        .unwrap();
    let slow_sync = instance.get_typed_func::<(u32, String), (String,)>(&mut store, &sync_idx)?;

    store
        .run_concurrent(async move |a| -> Result<()> {
            let api = flow.demo_flow_api();
            match mode.as_str() {
                "overlap" => {
                    let (x, y, z) = tokio::join!(
                        api.call_slow_echo(a, 300, "a".into()),
                        api.call_slow_echo(a, 300, "b".into()),
                        api.call_slow_echo(a, 300, "c".into()),
                    );
                    println!("{}  {}", t(start), x?);
                    println!("{}  {}", t(start), y?);
                    println!("{}  {}", t(start), z?);
                }
                "overlap-sync" => {
                    let (x, y, z) = tokio::join!(
                        slow_sync.call_concurrent(a, (300, "a".to_string())),
                        slow_sync.call_concurrent(a, (300, "b".to_string())),
                        slow_sync.call_concurrent(a, (300, "c".to_string())),
                    );
                    println!("{}  {}", t(start), x?.0);
                    println!("{}  {}", t(start), y?.0);
                    println!("{}  {}", t(start), z?.0);
                }
                "many" => {
                    let t0 = Instant::now();
                    let calls = (0..n)
                        .map(|i| api.call_slow_echo(a, 200, format!("#{i}")))
                        .collect::<Vec<_>>();
                    let results = try_join_all(calls).await?;
                    println!(
                        "{n} calls of a 200 ms wait on one instance: {:.0} ms",
                        t0.elapsed().as_secs_f64() * 1e3
                    );
                    println!("last: {}", results[n - 1]);
                }
                "stream" => {
                    let reader = api.call_ticks(a, 5, 200).await?;
                    println!("{}  ticks() returned a stream", t(start));
                    let (tx, mut rx) = mpsc::unbounded_channel();
                    a.with(|mut s| reader.pipe(&mut s, ToChannel(tx)))?;
                    while let Some(x) = rx.recv().await {
                        println!("{}  item {x}", t(start));
                    }
                    println!("{}  stream ended", t(start));
                }
                "total" => {
                    let xs: Vec<u32> = (1..=1000).collect();
                    let reader = a.with(|mut s| StreamReader::new(&mut s, xs))?;
                    let sum = api.call_total(a, reader).await?;
                    println!("{}  total(1..=1000) = {sum}", t(start));
                }
                "future" => {
                    let fut = api.call_later(a, 300, "hello from later".into()).await?;
                    println!("{}  later() returned a future", t(start));
                    let (tx, rx) = oneshot::channel();
                    a.with(|mut s| fut.pipe(&mut s, ToOneshot(Some(tx))))?;
                    let v = rx.await?;
                    println!("{}  future resolved: {v}", t(start));
                }
                _ => anyhow::bail!("usage: flow-host [overlap|overlap-sync|many N|stream|total|future]"),
            }
            Ok(())
        })
        .await?
}
