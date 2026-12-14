wit_bindgen::generate!({ world: "memstore", path: "../wit" });

use exports::demo::visits::store::Guest;
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    static MAP: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

struct MemStore;

impl Guest for MemStore {
    fn get(key: String) -> Option<u64> {
        MAP.with_borrow(|m| m.get(&key).copied())
    }

    fn set(key: String, value: u64) {
        MAP.with_borrow_mut(|m| {
            m.insert(key, value);
        });
    }

    fn keys() -> Vec<String> {
        MAP.with_borrow(|m| m.keys().cloned().collect())
    }
}

export!(MemStore);
