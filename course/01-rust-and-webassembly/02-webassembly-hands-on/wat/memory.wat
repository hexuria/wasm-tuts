(module
  (memory (export "mem") 1)
  (data (i32.const 0) "Hello, wasm!")
  (func (export "poke") (param i32 i32)
    local.get 0
    local.get 1
    i32.store8))
