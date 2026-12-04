#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum StandByMode {
    RC = 0x00,
    XOSC = 0x01,
}