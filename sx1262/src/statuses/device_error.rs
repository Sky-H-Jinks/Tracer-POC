#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    Rc64kCalib = 1 << 0,
    Rc13mCalib = 1 << 1,
    PllCalib   = 1 << 2,
    AdcCalib   = 1 << 3,
    ImgCalib   = 1 << 4,
    XoscStart  = 1 << 5,
    PllLock    = 1 << 6,
    PaRamp     = 1 << 8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceErrors(u16);

const KNOWN: u16 = 0b0000_0001_0111_1111;

impl From<u16> for DeviceErrors {
    fn from(raw: u16) -> Self {
        DeviceErrors(raw & KNOWN)
    }
}

impl DeviceErrors {
    pub fn contains(&self, flags: DeviceError) -> bool {
        (self.0 & flags as u16) == flags as u16
    }

    pub fn any(self) -> bool {
        self.0 != 0
    }
}