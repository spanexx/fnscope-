//! Fixture crate for the live Rust runner tests.

/// Add two i64 values.
pub fn add(a: i64, b: i64) -> i64 {
    a + b
}

/// Write to stdout before returning; the harness captures it.
pub fn shout(text: &str) -> String {
    println!("rust noise");
    text.to_uppercase()
}

/// Exercise a bool parameter.
pub fn flag(value: bool) -> bool {
    !value
}

/// Exercise the wider integer, usize/isize and char types.
pub fn wide(a: i128, b: u128, c: usize, d: isize, e: char) -> String {
    format!("{a}:{b}:{c}:{d}:{e}")
}

/// Private on purpose; preflight must refuse it.
fn hidden(value: i64) -> i64 {
    value
}

/// Unsupported parameter type.
pub fn bad(values: Vec<i64>) -> i64 {
    values.len() as i64
}

/// Async is unsupported by the live harness.
pub async fn later(value: i64) -> i64 {
    value
}

/// Generic is unsupported by the live harness.
pub fn generic<T: Default>(value: i64) -> i64 {
    let _ = T::default();
    value
}

/// Panic on purpose.
pub fn boom() -> i64 {
    panic!("boom")
}

/// Never returns; the server deadline must kill it.
pub fn spin() -> i64 {
    loop {}
}
