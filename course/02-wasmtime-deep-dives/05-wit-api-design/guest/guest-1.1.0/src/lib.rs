wit_bindgen::generate!({
    world: "app",
    path: "../../wit/v1.1.0",
});

use acme::kv::store;

struct App;

impl Guest for App {
    fn run() -> String {
        println!("guest built against acme:kv@1.1.0");
        println!("set greeting: {:?}", store::set("greeting", "hello"));
        println!("get greeting: {:?}", store::get("greeting"));
        println!("get missing: {:?}", store::get("missing"));
    println!("delete greeting: {:?}", store::delete("greeting"));
    println!("get greeting after delete: {:?}", store::get("greeting"));
        "done".to_string()
    }
}

export!(App);
