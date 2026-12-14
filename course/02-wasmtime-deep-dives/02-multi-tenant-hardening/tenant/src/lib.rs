wit_bindgen::generate!({ world: "plugin-world", path: "../wit" });

use std::hint::black_box;

use demo::host::kv::Bucket;
use demo::host::logging::{Level, log};
use exports::demo::host::plugin::Guest;

struct Tenant;

/// A fixed amount of integer work: n rounds of an xorshift step.
fn work(n: u64) -> u64 {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    x
}

#[cfg(target_arch = "wasm32")]
fn memory_size_mib() -> usize {
    core::arch::wasm32::memory_size(0) * 65536 >> 20
}

#[cfg(not(target_arch = "wasm32"))]
fn memory_size_mib() -> usize {
    0
}

fn depth(n: u32) -> u32 {
    if n == 0 { 0 } else { black_box(depth(black_box(n - 1))) + 1 }
}

impl Guest for Tenant {
    fn handle(event: String) -> Result<String, String> {
        let (verb, arg) = event.split_once(' ').unwrap_or((&event, ""));
        match verb {
            "work" => {
                let n: u64 = arg.parse().unwrap_or(1_000_000);
                Ok(format!("work({n}) = {:#x}", work(black_box(n))))
            }
            "spin" => {
                let mut i = 0u64;
                loop {
                    i = black_box(i.wrapping_add(1));
                }
            }
            "alloc" => {
                let mib: usize = arg.parse().unwrap_or(1);
                let v = vec![1u8; mib << 20];
                Ok(format!(
                    "allocated {} MiB, linear memory is now {} MiB",
                    v.len() >> 20,
                    memory_size_mib()
                ))
            }
            "recurse" => {
                let n: u32 = arg.parse().unwrap_or(1000);
                Ok(format!("recursed {} frames", depth(black_box(n))))
            }
            "leak" => {
                let n: usize = arg.parse().unwrap_or(1);
                for _ in 0..n {
                    let b = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                    std::mem::forget(b);
                }
                Ok(format!("leaked {n} handles"))
            }
            "visit" => {
                let b = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                let n = b
                    .get(arg)
                    .map(|v| u64::from_le_bytes(v.try_into().unwrap_or([0; 8])))
                    .unwrap_or(0)
                    + 1;
                b.set(arg, &n.to_le_bytes()).map_err(|e| format!("{e:?}"))?;
                Ok(format!("{arg}: {n}"))
            }
            "hello" => {
                let tenant = std::env::var("TENANT").unwrap_or_else(|_| "nobody".into());
                log(Level::Info, &format!("tenant {tenant} here"));
                Ok(format!("hello {tenant}"))
            }
            "whoami" => Ok(std::env::var("TENANT").unwrap_or_else(|_| "unknown".into())),
            "ls" => {
                let entries = std::fs::read_dir(arg)
                    .map_err(|e| format!("ls {arg}: {e}"))?
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                Ok(entries.join(","))
            }
            "read" => std::fs::read_to_string(arg).map_err(|e| format!("read {arg}: {e}")),
            "write" => {
                let Some((path, contents)) = arg.split_once(' ') else {
                    return Err("usage: write <path> <contents>".into());
                };
                std::fs::write(path, contents).map_err(|e| format!("write {path}: {e}"))?;
                Ok(format!("wrote {} bytes to {path}", contents.len()))
            }
            _ => Err(format!("unknown event {event:?}")),
        }
    }
}

export!(Tenant);
