wit_bindgen::generate!({ world: "plugin-world", path: "../wit" });

use demo::host::kv::{Bucket, Error};
use demo::host::logging::{Level, log};
use exports::demo::host::plugin::Guest;

struct Plugin;

fn count(bucket: &Bucket, key: &str) -> Result<u64, Error> {
    let n = bucket
        .get(key)
        .map(|v| u64::from_le_bytes(v.try_into().unwrap_or([0; 8])))
        .unwrap_or(0)
        + 1;
    bucket.set(key, &n.to_le_bytes())?;
    Ok(n)
}

impl Guest for Plugin {
    fn handle(event: String) -> Result<String, String> {
        let (verb, arg) = event.split_once(' ').unwrap_or((&event, ""));
        match verb {
            "visit" => {
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                log(Level::Debug, &format!("guest holds handle {}", stats.handle()));
                let n = count(&stats, arg).map_err(|e| format!("{e:?}"))?;
                log(Level::Info, &format!("{arg} has {n} visits"));
                Ok(format!("{arg}: {n}"))
            }
            "list" => {
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                Ok(stats.keys().join(","))
            }
            "leak" => {
                let n: usize = arg.parse().unwrap_or(1);
                for _ in 0..n {
                    let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                    log(Level::Debug, &format!("guest holds handle {}", stats.handle()));
                    std::mem::forget(stats);
                }
                Ok(format!("leaked {n} handles"))
            }
            "big" => {
                let n: usize = arg.parse().unwrap_or(0);
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                stats
                    .set("big", &vec![b'x'; n])
                    .map_err(|e| format!("{e:?}"))?;
                Ok(format!("stored {n} bytes"))
            }
            "nul" => {
                log(Level::Warn, "about to send a NUL byte");
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                stats
                    .set("bad\0key", b"x")
                    .map_err(|e| format!("{e:?}"))?;
                Ok("nul accepted".to_string())
            }
            "panic" => {
                panic!("guest panic requested")
            }
            "hello" => {
                #[cfg(target_os = "wasi")]
                let vars = wasip2::cli::environment::get_environment().len();
                #[cfg(not(target_os = "wasi"))]
                let vars = std::env::vars().count();
                println!("{vars} env vars visible");
                let user = std::env::var("PLUGIN_USER").unwrap_or_else(|_| "nobody".to_string());
                println!("hello, {user}, from {arg}");
                Ok(format!("said hello to {user}"))
            }
            "open" => {
                let _ = Bucket::open(arg).map_err(|e| format!("{e:?}"))?;
                Ok(format!("opened {arg}"))
            }
            _ => Err(format!("unknown event {event:?}")),
        }
    }
}

export!(Plugin);
