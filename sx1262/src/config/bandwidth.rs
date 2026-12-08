#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bandwidth {
    Khz7  = 0x00,
    Khz10 = 0x08,
    Khz15 = 0x01,
    Khz20 = 0x09,
    Khz31 = 0x02,
    Khz41 = 0x0A,
    Khz62 = 0x03,
    Khz125 = 0x04,
    Khz250 = 0x05,
    Khz500 = 0x06,
}

impl Bandwidth {
    pub fn get_hz(&self) -> u32 {
        match self {
            Bandwidth::Khz7 => 7_800,
            Bandwidth::Khz10 => 10_420,
            Bandwidth::Khz15 => 15_630,
            Bandwidth::Khz20 => 20_830,
            Bandwidth::Khz31 => 31_250,
            Bandwidth::Khz41 => 41_670,
            Bandwidth::Khz62 => 62_500,
            Bandwidth::Khz125 => 125_000,
            Bandwidth::Khz250 => 250_000,
            Bandwidth::Khz500 => 500_000,
        }
    }
}