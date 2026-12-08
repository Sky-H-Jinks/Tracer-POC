#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RxPacketStatus {
    pub rssi_pkt: f32,
    pub snr_pkt: f32,
    pub signal_rssi_pkt: f32
}
