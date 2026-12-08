#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IrqFlag {
    TxDone = 1 << 0,
    RxDone = 1 << 1,
    PreambleDetected = 1 << 2,
    SyncWordValid = 1 << 3,
    HeaderValid = 1 << 4,
    HeaderError = 1 << 5,
    CrcError = 1 << 6,
    CadDone = 1 << 7,
    CadDetected = 1 << 8,
    Timeout = 1 << 9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrqFlags(u16);

const KNOWN: u16 = 0b0000_0011_1111_1111;

impl From<u16> for IrqFlags {
    fn from(value: u16) -> Self { IrqFlags(value & KNOWN)}
}

impl IrqFlags {
    pub fn any(self) -> bool {
        self.0 != 0
    }

    pub fn contains(self, flags: IrqFlag) -> bool {
        (self.0 & flags as u16) == flags as u16
    }

    pub fn bits(self) -> u16 { self.0 }

    pub fn with(self, flag: IrqFlag) -> Self { IrqFlags::from(self.0 | flag as u16) }
    pub fn empty() -> Self { IrqFlags::from(0) }

    pub fn all() -> Self { IrqFlags::from(KNOWN) }
}