#[derive(Debug, Clone, Copy)]
pub struct RxBufferStatus {
    pub payload_len: u8,
    pub start: u8,
}