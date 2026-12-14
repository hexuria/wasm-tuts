wit_bindgen::generate!({ world: "hello", path: "wit", generate_all });

use exports::wasi::cli::run::Guest;
use futures::stream::{FuturesUnordered, StreamExt};
use wasi::cli::stdout;
use wasi::clocks::monotonic_clock;

struct Hello;

impl Guest for Hello {
    async fn run() -> Result<(), ()> {
        let (mut out, rx) = wit_stream::new();
        let finished = stdout::write_via_stream(rx);

        let t0 = monotonic_clock::now();
        let ms = |since: u64| (monotonic_clock::now() - since) / 1_000_000;

        let mut waits: FuturesUnordered<_> = [300u64, 100, 200]
            .into_iter()
            .map(|wait| async move {
                monotonic_clock::wait_for(wait * 1_000_000).await;
                wait
            })
            .collect();
        while let Some(wait) = waits.next().await {
            let line = format!("{:>4} ms  the {wait} ms wait finished\n", ms(t0));
            out.write_all(line.into_bytes()).await;
        }
        let line = format!("{:>4} ms  all three done\n", ms(t0));
        out.write_all(line.into_bytes()).await;

        drop(out);
        finished.await.map_err(|_| ())
    }
}

export!(Hello);
