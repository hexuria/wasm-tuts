wit_bindgen::generate!({ world: "flow", path: "../wit" });

use demo::flow::clock;
use exports::demo::flow::api::Guest;
use wit_bindgen::{FutureReader, StreamReader, spawn_local};

struct Flow;

impl Guest for Flow {
    async fn slow_echo(ms: u32, msg: String) -> String {
        let t0 = clock::now_ms();
        clock::sleep(ms).await;
        format!("{msg}: started at {t0} ms, done at {} ms", clock::now_ms())
    }

    fn slow_echo_sync(ms: u32, msg: String) -> String {
        let t0 = clock::now_ms();
        clock::sleep_blocking(ms);
        format!("{msg}: started at {t0} ms, done at {} ms", clock::now_ms())
    }

    async fn ticks(n: u32, every_ms: u32) -> StreamReader<u32> {
        let (mut tx, rx) = wit_stream::new();
        spawn_local(async move {
            for i in 1..=n {
                clock::sleep(every_ms).await;
                if tx.write_one(i).await.is_some() {
                    break;
                }
            }
        });
        rx
    }

    async fn total(mut xs: StreamReader<u32>) -> u64 {
        let mut sum = 0;
        while let Some(x) = xs.next().await {
            sum += u64::from(x);
        }
        sum
    }

    async fn later(ms: u32, msg: String) -> FutureReader<String> {
        let (tx, rx) = wit_future::new(|| "never written".to_string());
        spawn_local(async move {
            clock::sleep(ms).await;
            let _ = tx.write(msg).await;
        });
        rx
    }
}

export!(Flow);
