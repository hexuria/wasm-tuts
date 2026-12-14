use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}

#[wasm_bindgen]
pub fn half(n: u32) -> u32 {
    n / 2
}

#[wasm_bindgen]
pub fn invert(b: bool) -> bool {
    !b
}

#[wasm_bindgen]
pub fn maybe_half(n: Option<u32>) -> Option<u32> {
    n.map(|x| x / 2)
}

#[wasm_bindgen]
pub struct Counter {
    count: u32,
    label: String,
}

#[wasm_bindgen]
impl Counter {
    #[wasm_bindgen(constructor)]
    pub fn new(label: String) -> Counter {
        Counter { count: 0, label }
    }

    pub fn bump(&mut self) -> u32 {
        self.count += 1;
        self.count
    }

    #[wasm_bindgen(getter)]
    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn finish(self) -> String {
        format!("{}: {}", self.label, self.count)
    }
}

#[wasm_bindgen]
pub fn parse_port(s: &str) -> Result<u16, JsError> {
    let n: u32 = s
        .trim()
        .parse()
        .map_err(|e| JsError::new(&format!("not a number: {e}")))?;
    u16::try_from(n).map_err(|_| JsError::new("port must be 0..=65535"))
}

#[wasm_bindgen]
pub fn get_item(items: Vec<u32>, i: usize) -> u32 {
    items[i]
}

#[wasm_bindgen]
pub fn install_panic_hook() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn date_now() -> f64;
}

#[wasm_bindgen]
pub fn rust_now() -> f64 {
    date_now()
}

#[wasm_bindgen]
pub fn call_n(f: &js_sys::Function, n: u32) -> Result<u32, JsValue> {
    let mut acc = 0;
    for i in 0..n {
        let r = f.call1(&JsValue::NULL, &JsValue::from(i))?;
        acc += r.as_f64().unwrap_or(0.0) as u32;
    }
    Ok(acc)
}

#[wasm_bindgen]
pub fn add_badge(parent_id: &str, text: &str) -> Result<(), JsValue> {
    let doc = web_sys::window()
        .ok_or("no window")?
        .document()
        .ok_or("no document")?;
    let parent = doc.get_element_by_id(parent_id).ok_or("no such element")?;
    let el = doc.create_element("span")?;
    el.set_class_name("badge");
    el.set_text_content(Some(text));
    parent.append_child(&el)?;
    Ok(())
}
