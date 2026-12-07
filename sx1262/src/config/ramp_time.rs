#[repr(u8)]
#[derive(Debug, PartialEq, Eq)]
pub enum RampTime {
    SetRamp10U = 0x00,
    SetRamp20U = 0x01,
    SetRamp40U = 0x02,
    SetRamp80U = 0x03,
    SetRamp200U = 0x04,
    SetRamp800U = 0x05,
    SetRamp1700U = 0x06,
    SetRamp3400U = 0x07,
}