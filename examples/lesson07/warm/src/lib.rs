wit_bindgen::generate!({ world: "service", path: "../wit" });

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

const LIMIT: usize = 1 << 25;

static SIEVE: OnceLock<Vec<u64>> = OnceLock::new();
static SERVED: AtomicU64 = AtomicU64::new(0);

fn build() -> Vec<u64> {
    let mut bits = vec![0u64; LIMIT / 64];
    bits[0] |= 0b11;
    let mut i = 2;
    while i * i < LIMIT {
        if bits[i / 64] & (1 << (i % 64)) == 0 {
            let mut j = i * i;
            while j < LIMIT {
                bits[j / 64] |= 1 << (j % 64);
                j += i;
            }
        }
        i += 1;
    }
    bits
}

fn sieve() -> &'static [u64] {
    SIEVE.get_or_init(build)
}

struct Warm;

impl Guest for Warm {
    fn init() {
        sieve();
    }

    fn handle(query: String) -> String {
        let n = SERVED.fetch_add(1, Ordering::Relaxed) + 1;
        let (verb, arg) = query.split_once(' ').unwrap_or((&query, ""));
        let was_ready = SIEVE.get().is_some();
        let body = match verb {
            "is-prime" => {
                let x: usize = arg.parse().unwrap_or(0);
                let s = sieve();
                format!("{x} prime: {}", x < LIMIT && s[x / 64] & (1 << (x % 64)) == 0)
            }
            "count" => format!("this instance has served {n} requests"),
            _ => format!("unknown query {verb:?}"),
        };
        format!("{body} (sieve was {})", if was_ready { "ready" } else { "built just now" })
    }
}

export!(Warm);
