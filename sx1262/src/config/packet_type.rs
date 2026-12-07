#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PacketType {
    PacketTypeGfsk = 0,
    PacketTypeLoRa = 1,
    PacketTypeLrFhss = 3
}