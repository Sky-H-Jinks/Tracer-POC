#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CodingRate {
    LoRaCR4_5 = 0x01,
    LoRaCR4_6 = 0x02,
    LoRaCR4_7 = 0x03,
    LoRaCR4_8 = 0x04,
    LoRaCR5Li = 0x05,
    LoRaCR6Li = 0x06,
    LoRaCR8Li = 0x07,
}