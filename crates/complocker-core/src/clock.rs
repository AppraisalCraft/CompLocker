/// Returns the current Unix timestamp in milliseconds.
pub fn now_milliseconds() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
