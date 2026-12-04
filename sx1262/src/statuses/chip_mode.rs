#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChipMode {
    StbyRc,
    StbyXosc,
    Fs,
    Rx,
    Tx,
    Unknown(u8),
}

impl From<u8> for ChipMode {
    fn from(value: u8) -> Self {
        match value {
            0x2 => ChipMode::StbyRc,
            0x3 => ChipMode::StbyXosc,
            0x4 => ChipMode::Fs,
            0x5 => ChipMode::Rx,
            0x6 => ChipMode::Tx,
            other => ChipMode::Unknown(other),
        }
    }
}