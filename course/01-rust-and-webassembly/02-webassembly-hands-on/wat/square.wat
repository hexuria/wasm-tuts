(module
  (import "env" "log" (func $log (param i32)))
  (func (export "square") (param i32) (result i32)
    (local i32)
    local.get 0
    local.get 0
    i32.mul
    local.tee 1
    call $log
    local.get 1))
