#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxMode {
    Single,
    Continuous,
    Timeout(u32)
}