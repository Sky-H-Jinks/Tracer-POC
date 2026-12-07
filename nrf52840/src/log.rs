macro_rules! log {
    ($tag:expr, $($arg:tt)*) => {{
        use core::fmt::Write;
        let mut s: heapless::String<{$crate::log::MAX_LOG_LEN}> = heapless::String::new();
        let _ = write!(s, "[{}] ", $tag);
        let _ = write!(s, $($arg)*);
        $crate::log::log_str(&s);
    }};
}

pub const MAX_LOG_LEN: usize = 255;

pub(crate) use log;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::pipe::Pipe;

static LOG_PIPE: Pipe<CriticalSectionRawMutex, 1024> = Pipe::new();

pub fn log_str(s: &str) {
    let mut nwln: usize = 0;
    if !s.ends_with("\r\n") {
        nwln = 2;
    }

    if LOG_PIPE.free_capacity() < s.len() + nwln {
        return;
    }

    let mut vec: heapless::Vec<u8, { MAX_LOG_LEN + 2 }> = heapless::Vec::new();
    if vec.extend_from_slice(s.as_bytes()).is_err() {
        return;
    }

    if nwln == 2 {
        if vec.extend_from_slice(b"\r\n").is_err() {
            return;
        }
    }

    let mut x = 0;

    while x < vec.len() {
        match LOG_PIPE.try_write(&vec[x..]) {
            Ok(n) => x += n,
            Err(_) => return,
        }
    }
}

pub async fn read(buf: &mut [u8]) -> usize {
    LOG_PIPE.read(buf).await
}

pub fn check<T, E>(label: &str, result: Result<T, E>) -> Option<T>
where E : core::fmt::Debug,
{
    result.inspect_err(|e| log!(label, "Error occurred: {:?}", e)).ok()
}