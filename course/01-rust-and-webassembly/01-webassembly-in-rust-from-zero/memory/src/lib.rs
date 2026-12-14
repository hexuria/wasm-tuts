use std::alloc::{alloc, Layout};

#[unsafe(no_mangle)]
pub extern "C" fn alloc_bytes(len: usize) -> *mut u8 {
    unsafe { alloc(Layout::array::<u8>(len).unwrap()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn count_vowels(ptr: *const u8, len: usize) -> u32 {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let s = std::str::from_utf8(bytes).unwrap_or("");
    s.chars().filter(|c| "aeiouAEIOU".contains(*c)).count() as u32
}
