use std::collections::HashMap;

use anyhow::Result;
use wasmtime::component::{Component, HasSelf, Linker, Resource, ResourceTable};
use wasmtime::{Config, Engine, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

wasmtime::component::bindgen!({ world: "app", path: "../wit-res" });

use acme::blob::store::{Bucket, Error};

struct BucketData {
    name: String,
    entries: HashMap<String, String>,
}

struct Host {
    table: ResourceTable,
    live: u32,
    archived: Vec<(String, u32)>,
    wasi: WasiCtx,
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

fn kind<T: 'static>(r: &Resource<T>) -> &'static str {
    if r.owned() { "own" } else { "borrow" }
}

fn bucket_data<'a>(table: &'a mut ResourceTable, r: &Resource<Bucket>) -> &'a mut BucketData {
    table
        .get_any_mut(r.rep())
        .unwrap()
        .downcast_mut::<BucketData>()
        .unwrap()
}

impl acme::blob::store::HostBucket for Host {
    fn new(&mut self, name: String) -> Resource<Bucket> {
        let data = BucketData {
            name,
            entries: HashMap::new(),
        };
        let r = self.table.push(data).unwrap();
        self.live += 1;
        println!("host:  bucket constructor -> rep {}", r.rep());
        Resource::<Bucket>::new_own(r.rep())
    }

    fn get(&mut self, self_: Resource<Bucket>, key: String) -> std::result::Result<String, Error> {
        bucket_data(&mut self.table, &self_)
            .entries
            .get(&key)
            .cloned()
            .ok_or(Error::NotFound)
    }

    fn set(&mut self, self_: Resource<Bucket>, key: String, value: String) {
        bucket_data(&mut self.table, &self_)
            .entries
            .insert(key, value);
    }

    fn len(&mut self, self_: Resource<Bucket>) -> u32 {
        bucket_data(&mut self.table, &self_).entries.len() as u32
    }

    fn drop(&mut self, rep: Resource<Bucket>) -> wasmtime::Result<()> {
        let d: BucketData = self.table.delete(Resource::<BucketData>::new_own(rep.rep()))?;
        self.live -= 1;
        println!("host:  drop called for bucket {:?}", d.name);
        Ok(())
    }
}

impl acme::blob::store::Host for Host {
    fn copy_into(&mut self, src: Resource<Bucket>, dst: Resource<Bucket>) {
        println!(
            "host:  copy-into got src as {} (rep {}), dst as {} (rep {})",
            kind(&src),
            src.rep(),
            kind(&dst),
            dst.rep()
        );
        let entries = bucket_data(&mut self.table, &src).entries.clone();
        bucket_data(&mut self.table, &dst).entries.extend(entries);
    }

    fn archive(&mut self, b: Resource<Bucket>) -> u32 {
        println!("host:  archive got b as {} (rep {})", kind(&b), b.rep());
        let d: BucketData = self.table.delete(Resource::<BucketData>::new_own(b.rep())).unwrap();
        self.live -= 1;
        let n = d.entries.len() as u32;
        self.archived.push((d.name, n));
        n
    }
}

impl acme::blob::debug::Host for Host {
    fn log(&mut self, msg: String) {
        println!("{msg}");
    }

    fn live_buckets(&mut self) -> u32 {
        self.live
    }
}

fn main() -> Result<()> {
    let file = std::env::args().nth(1).unwrap_or_else(|| "blob.wasm".to_string());
    let engine = Engine::new(&Config::new())?;
    let component = Component::from_file(&engine, &file)?;
    let mut linker: Linker<Host> = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    App::add_to_linker::<_, HasSelf<Host>>(&mut linker, |s| s)?;
    let data = Host {
        table: ResourceTable::new(),
        live: 0,
        archived: Vec::new(),
        wasi: WasiCtx::builder().build(),
    };
    let mut store = Store::new(&engine, data);
    let app = App::instantiate(&mut store, &component, &linker)?;
    app.call_run(&mut store)?;
    let archived = store
        .data()
        .archived
        .iter()
        .map(|(n, l)| format!("({n:?}, {l})"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("host:  after run: archived = [{archived}]");
    Ok(())
}
