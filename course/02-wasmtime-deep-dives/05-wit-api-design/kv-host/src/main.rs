use std::collections::HashMap;

use anyhow::Result;
use wasmtime::component::{HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};
use wasmtime::component::Component;

struct Kv {
    map: HashMap<String, String>,
    wasi: WasiCtx,
    table: ResourceTable,
}

impl WasiView for Kv {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

macro_rules! host_version {
    ($m:ident, $path:literal, { $($extra:tt)* }) => {
        mod $m {
            wasmtime::component::bindgen!({ world: "app", path: $path });
        }
        impl $m::acme::kv::store::Host for Kv {
            fn get(&mut self, key: String) -> Result<String, $m::acme::kv::store::Error> {
                self.map.get(&key).cloned().ok_or($m::acme::kv::store::Error::NotFound)
            }
            $($extra)*
        }
    };
}

macro_rules! plain_set {
    ($m:ident) => {
        fn set(&mut self, key: String, value: String) -> Result<(), $m::acme::kv::store::Error> {
            self.map.insert(key, value);
            Ok(())
        }
    };
}
macro_rules! delete {
    ($m:ident) => {
        fn delete(&mut self, key: String) -> Result<(), $m::acme::kv::store::Error> {
            self.map.remove(&key).map(|_| ()).ok_or($m::acme::kv::store::Error::NotFound)
        }
    };
}

host_version!(h100, "../wit/v1.0.0", { plain_set!(h100); });
host_version!(h101, "../wit/v1.0.1", { plain_set!(h101); });
host_version!(h110, "../wit/v1.1.0", { plain_set!(h110); delete!(h110); });
host_version!(h110_enum, "../wit/v1.1.0-enum", { plain_set!(h110_enum); delete!(h110_enum); });
host_version!(h110_param, "../wit/v1.1.0-param", {
    fn set(&mut self, key: String, value: String, _ttl_secs: Option<u32>)
        -> Result<(), h110_param::acme::kv::store::Error> {
        self.map.insert(key, value);
        Ok(())
    }
    delete!(h110_param);
});
host_version!(h200, "../wit/v2.0.0", { plain_set!(h200); delete!(h200); });
host_version!(h020, "../wit/v0.2.0", { plain_set!(h020); });
host_version!(h021, "../wit/v0.2.1", { plain_set!(h021); });
host_version!(h030, "../wit/v0.3.0", { plain_set!(h030); });

fn run(host: &str, guest: &str) -> Result<String> {
    let engine = Engine::new(&Config::new())?;
    let component = Component::from_file(&engine, guest)?;
    let mut linker: Linker<Kv> = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    let data = Kv {
        map: HashMap::new(),
        wasi: WasiCtx::builder().inherit_stdout().inherit_stderr().build(),
        table: ResourceTable::new(),
    };
    let mut store = Store::new(&engine, data);

    macro_rules! go {
        ($m:ident) => {{
            $m::App::add_to_linker::<_, HasSelf<Kv>>(&mut linker, |s| s)?;
            let app = $m::App::instantiate(&mut store, &component, &linker)?;
            Ok(app.call_run(&mut store)?)
        }};
    }
    match host {
        "1.0.0" => go!(h100),
        "1.0.1" => go!(h101),
        "1.1.0" => go!(h110),
        "1.1.0-enum" => go!(h110_enum),
        "1.1.0-param" => go!(h110_param),
        "2.0.0" => go!(h200),
        "0.2.0" => go!(h020),
        "0.2.1" => go!(h021),
        "0.3.0" => go!(h030),
        h => anyhow::bail!("unknown host {h}"),
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next()) {
        (Some(host), Some(guest)) => {
            let result = run(&host, &guest)?;
            println!("run returned: {result}");
            Ok(())
        }
        _ => {
            eprintln!("usage: kv-host <host-version> <guest-component.wasm>");
            std::process::exit(2);
        }
    }
}
