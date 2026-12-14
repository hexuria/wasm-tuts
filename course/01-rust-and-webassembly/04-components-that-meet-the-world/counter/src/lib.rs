wit_bindgen::generate!({ world: "app", path: "../wit" });

use demo::visits::store;
use exports::demo::visits::counter::Guest;

struct Counter;

fn normalize(path: &str) -> String {
    let p = path.trim().trim_end_matches('/').to_ascii_lowercase();
    if p.is_empty() {
        "/".into()
    } else if p.starts_with('/') {
        p
    } else {
        format!("/{p}")
    }
}

impl Guest for Counter {
    fn hit(path: String) -> u64 {
        let key = normalize(&path);
        let n = store::get(&key).unwrap_or(0) + 1;
        store::set(&key, n);
        n
    }

    fn top(n: u32) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = store::keys()
            .into_iter()
            .map(|k| {
                let v = store::get(&k).unwrap_or(0);
                (k, v)
            })
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        all.truncate(n as usize);
        all
    }
}

export!(Counter);
