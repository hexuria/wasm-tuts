wit_bindgen::generate!({
    world: "app",
    path: "../../wit/v0.2.0",
});

use acme::kv::store;

struct App;

impl Guest for App {
    fn run() -> String {
        println!("guest built against acme:kv@0.2.0");
        println!("set greeting: {:?}", store::set("greeting", "hello"));
        println!("get greeting: {:?}", store::get("greeting"));
        println!("get missing: {:?}", store::get("missing"));
        "done".to_string()
    }
}

export!(App);
