wit_bindgen::generate!({ world: "app", path: "../wit-res" });

use acme::blob::debug::{live_buckets, log};
use acme::blob::store::{Bucket, archive, copy_into};

struct App;

impl Guest for App {
    fn run() {
        let a = Bucket::new("a");
        let b = Bucket::new("b");
        a.set("k1", "v1");
        a.set("k2", "v2");
        log(&format!("guest: made a and b, live buckets = {}", live_buckets()));

        copy_into(&a, &b);
        log(&format!("guest: after copy-into, b.len() = {}, live = {}", b.len(), live_buckets()));

        let n = archive(b);
        log(&format!("guest: archived {n} entries, live = {}", live_buckets()));
        #[cfg(feature = "misuse")]
        log(&format!("{}", b.len()));

        drop(a);
        log(&format!("guest: dropped a, live = {}", live_buckets()));
    }
}

export!(App);
