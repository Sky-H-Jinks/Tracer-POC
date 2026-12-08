#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HeaderType {
    Explicit = 0x00,
    Implicit = 0x01,
}