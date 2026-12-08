#![no_std]

use embedded_hal_async::spi::SpiDevice;
use embedded_hal_async::delay::DelayNs;
use embedded_hal::digital::{InputPin, OutputPin};
use embedded_hal::spi::Operation;
use crate::config::bandwidth::Bandwidth;
use crate::config::coding_rate::CodingRate;
use crate::config::header_type::HeaderType;
use crate::config::packet_type::PacketType;
use crate::config::ramp_time::RampTime;
use crate::config::rx_mode::RxMode;
use crate::config::spreading_factor::SpreadingFactor;
use crate::statuses::{stand_by_mode::StandByMode, device_error::DeviceErrors, chip_mode::ChipMode};
use crate::statuses::irq_flag::IrqFlags;
use crate::statuses::rx_buffer_status::RxBufferStatus;
use crate::statuses::rx_packet_status::RxPacketStatus;

pub mod statuses {
    pub mod chip_mode;
    pub mod device_error;
    pub mod stand_by_mode;
    pub mod irq_flag;
    pub mod rx_buffer_status;
    pub mod rx_packet_status;
}

pub mod config {
    pub mod packet_type;
    pub mod ramp_time;
    pub mod spreading_factor;
    pub mod header_type;
    pub mod coding_rate;
    pub mod bandwidth;
    pub mod rx_mode;
}


pub struct GetStatusResult {
    pub mode: ChipMode,
    pub errors: DeviceErrors,
}


#[derive(Debug)]
pub enum Error<E> {
    Spi(E),
    Pin,
    BusyTimeout,
    PowerOutOfRange(i8),
    PayloadOutOfBounds(usize),
    PreambleOutOfBounds(usize),
    TimeoutOutOfBounds(usize),
}


pub struct Sx1262<SPI, BUSY, RESET, DELAY> {
    spi: SPI,
    busy: BUSY,
    reset: RESET,
    delay: DELAY,
}

impl<SPI, BUSY, RESET, DELAY> Sx1262<SPI, BUSY, RESET, DELAY>
where
    SPI: SpiDevice,
    BUSY: InputPin,
    RESET: OutputPin,
    DELAY: DelayNs,
{
    pub fn new(spi: SPI, busy: BUSY, reset: RESET, delay: DELAY) -> Self {
        Self { spi, busy, reset, delay }
    }

    pub async fn init(&mut self, tcxo_delay_micro_sec: u32, mode: StandByMode, packet_type: PacketType) -> Result<(), Error<SPI::Error>> {
        self.reset().await?;
        self.set_dio3as_tcxoctrl(tcxo_delay_micro_sec).await?;
        self.clear_device_errors().await?;
        self.set_packet_type(packet_type).await?;
        self.set_standby(mode).await?;
        self.set_dio2_as_rf_switch_ctrl(true).await?;
        Ok(())
    }

    pub async fn reset(&mut self) -> Result<(), Error<SPI::Error>> {
        self.reset.set_low().map_err(|_| Error::Pin)?;
        self.delay.delay_us(200).await;
        self.reset.set_high().map_err(|_| Error::Pin)?;
        self.wait_busy(1, 150).await?;
        Ok(())
    }

    async fn wait_busy(&mut self, initial_wait_timer_ms: u8, max_cycles: u8) -> Result<(), Error<SPI::Error>> {
        if self.busy.is_low().map_err(|_| Error::Pin)? {
            return Ok(())
        }

        if initial_wait_timer_ms > 0 { self.delay.delay_ms(initial_wait_timer_ms as u32).await; }

        for _ in 0..max_cycles {
            self.delay.delay_us(100).await;
            if self.busy.is_low().map_err(|_| Error::Pin)? {
                return Ok(())
            }
        }

        Err(Error::BusyTimeout)
    }

    async fn spi_transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        self.wait_busy(1, 150).await?;
        self.spi.transfer(rx, tx).await.map_err(Error::Spi)?;
        Ok(())
    }

    pub async fn set_dio3as_tcxoctrl(&mut self, micro_seconds: u32) -> Result<(), Error<SPI::Error>> {
        let delay = Self::us_to_timeout_bytes(micro_seconds);

        let tx = [0x097u8, 0x02, delay[0], delay[1], delay[2]];
        let mut rx = [0u8; 5];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn clear_device_errors(&mut self) -> Result<(), Error<SPI::Error>> {
        let tx = [0x07u8, 0x00, 0x00];
        let mut rx = [0u8; 0];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_standby(&mut self, mode: StandByMode) -> Result<(), Error<SPI::Error>> {
        let tx = [0x80u8, mode as u8];
        let mut rx = [0u8; 0];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    fn us_to_timeout_bytes(micro_seconds: u32) -> [u8; 3] {
        let count = micro_seconds * 8 / 125;

        let total_high_bytes = (count >> 16) as u8;
        let total_middle_bytes = (count >> 8) as u8;
        let total_low_bytes = (count % 256) as u8;

        [total_high_bytes, total_middle_bytes, total_low_bytes]
    }

    pub async fn get_status(&mut self) -> Result<GetStatusResult, Error<SPI::Error>> {
        let tx = [0xC0u8, 0x00];
        let mut rx = [0u8; 2];
        self.spi_transfer(&tx, &mut rx).await?;
        let mode = ChipMode::from((rx[1] >> 4)&0b111);
        let errors = self.get_device_errors().await?;
        Ok(GetStatusResult { mode, errors })
    }

    pub async fn get_device_errors(&mut self) -> Result<DeviceErrors, Error<SPI::Error>> {
        let tx = [0x17u8, 0x00, 0x00, 0x00];
        let mut rx = [0u8; 4];
        self.spi_transfer(&tx, &mut rx).await?;
        let errors = u16::from_be_bytes([rx[2], rx[3]]);
        Ok(DeviceErrors::from(errors))
    }

    pub async fn read_register(&mut self, addr: u16) -> Result<u8, Error<SPI::Error>> {
        let high: u8 = (addr >> 8) as u8;
        let low: u8 = (addr & 0xFF) as u8;
        let tx = [0x1Du8, high, low, 0x00, 0x00];
        let mut rx: [u8; 5] = [0; 5];

        self.spi_transfer(&tx, &mut rx).await?;
        Ok(rx[4])
    }

    pub async fn set_packet_type(&mut self, packet_type: PacketType) -> Result<(), Error<SPI::Error>> {
        let tx = [0x8Au8, packet_type as u8];
        let mut rx = [0u8; 2];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_frequency(&mut self, frequency_hz: u32) -> Result<(), Error<SPI::Error>> {
        const F_XTAL: u64 = 32_000_000;

        let freq: u32 = ((frequency_hz as u64 * 2u64.pow(25)) / F_XTAL) as u32;
        let first = (freq >> 24) as u8;
        let second = (freq >> 16) as u8;
        let third = (freq >> 8) as u8;
        let last = (freq & 0xFF) as u8;

        let tx = [0x86u8, first, second, third, last];
        let mut rx: [u8; 5] = [0; 5];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_pa_config(&mut self) -> Result<(), Error<SPI::Error>>{
        let tx = [0x95u8, 0x02, 0x02, 0x00, 0x01];
        let mut rx = [0u8; 5];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_tx_params(&mut self, power: i8, ramp: RampTime) -> Result<(), Error<SPI::Error>> {
        if !(-9..=22).contains(&power) {
            return Err(Error::PowerOutOfRange(power))
        }

        let tx = [0x8Eu8, power as u8, ramp as u8];
        let mut rx = [0u8; 3];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_buffer_base_address(&mut self, tx_base: u8, rx_base: u8) -> Result<(), Error<SPI::Error>> {
        let tx = [0x8Fu8, tx_base, rx_base];
        let mut rx = [0u8; 3];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn write_buffer(&mut self, offset: u8, data: &[u8]) -> Result<(), Error<SPI::Error>> {
        if (offset as usize) + data.len() > 256 {
            return Err(Error::PayloadOutOfBounds(data.len()))
        }

        let header = [0x0Eu8, offset];
        self.spi_write_with_payload(&header, data).await?;
        Ok(())
    }

    pub async fn read_buffer(&mut self, offset: u8, data: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        if (offset as usize) + data.len() > 256 {
            return Err(Error::PayloadOutOfBounds(data.len()))
        }

        let mut header = [0x1Eu8, offset, 0x00];
        self.spi_read_with_payload(&mut header, data).await?;
        Ok(())
    }

    pub async fn set_modulation_params(&mut self, sf: SpreadingFactor, bw: Bandwidth, cr: CodingRate) -> Result<(), Error<SPI::Error>> {
        let ldro = ((1u64 << (sf as u8)) * 1_000_000) / bw.get_hz() as u64 >= 16_380;
        let tx = [0x8Bu8, sf as u8, bw as u8, cr as u8, ldro as u8];
        let mut rx = [0u8; 5];

        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_packet_params(&mut self, preamble_len: u16, header: HeaderType, payload_len: u8, crc_on: bool, invert_iq: bool) -> Result<(), Error<SPI::Error>> {
        if preamble_len == 0 {
            return Err(Error::PreambleOutOfBounds(preamble_len as usize))
        }

        let high = (preamble_len >> 8) as u8;
        let low = (preamble_len & 0xFF) as u8;

        let tx = [0x8Cu8, high, low, header as u8, payload_len, crc_on as u8, invert_iq as u8];
        let mut rx = [0u8; 7];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_dio_irq_params(&mut self, irq_mask: IrqFlags, dio1_mask: IrqFlags) -> Result<(), Error<SPI::Error>> {
        let irq_high = (irq_mask.bits() >> 8) as u8;
        let irq_low = (irq_mask.bits() & 0xFF) as u8;

        let dio1_high = (dio1_mask.bits() >> 8) as u8;
        let dio1_low = (dio1_mask.bits() & 0xFF) as u8;

        let tx = [0x08, irq_high, irq_low, dio1_high, dio1_low, 0x00, 0x00, 0x00, 0x00];
        let mut rx = [0u8; 9];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn get_irq_status(&mut self) -> Result<IrqFlags, Error<SPI::Error>> {
        let tx = [0x12, 0x00, 0x00, 0x00];
        let mut rx = [0u8; 4];

        self.spi_transfer(&tx, &mut rx).await?;

        let flags = IrqFlags::from(u16::from_be_bytes([rx[2], rx[3]]));
        Ok(flags)
    }

    pub async fn clear_irq_status(&mut self, mask: IrqFlags) -> Result<(), Error<SPI::Error>> {
        let high = (mask.bits() >> 8) as u8;
        let low = (mask.bits() & 0xFF) as u8;
        let tx = [0x02u8, high, low];
        let mut rx = [0u8; 3];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_tx(&mut self, us: u32) -> Result<(), Error<SPI::Error>> {
        let bytes = Self::us_to_timeout_bytes(us);
        let tx = [0x83u8, bytes[0], bytes[1], bytes[2]];
        let mut rx = [0u8; 4];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn set_rx(&mut self, timeout_mode: RxMode) -> Result<(), Error<SPI::Error>> {
        let bytes = match timeout_mode {
            RxMode::Single => [0x00; 3],
            RxMode::Continuous => [0xFF; 3],
            RxMode::Timeout(timeout) => {
                let timeout_steps = (timeout as u64 * 8) / 125;
                if !(1..=0xFFFFFE).contains(&timeout_steps) {
                    return Err(Error::TimeoutOutOfBounds(timeout_steps as usize))
                }

                [(timeout_steps >> 16) as u8, (timeout_steps >> 8) as u8, (timeout_steps & 0xFF) as u8]
            }
        };

        let tx = [0x82u8, bytes[0], bytes[1], bytes[2]];
        let mut rx = [0u8; 4];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    pub async fn get_rx_buffer_status(&mut self) -> Result<RxBufferStatus, Error<SPI::Error>> {
        let tx = [0x13u8, 0x00, 0x00, 0x00];
        let mut rx = [0u8; 4];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(RxBufferStatus { payload_len: rx[2], start: rx[3] })
    }

    pub async fn get_rx_pkt_status(&mut self) -> Result<RxPacketStatus, Error<SPI::Error>> {
        let tx = [0x14u8, 0x00, 0x00, 0x00, 0x00];
        let mut rx = [0u8; 5];
        self.spi_transfer(&tx, &mut rx).await?;

        Ok(RxPacketStatus { rssi_pkt: -(rx[2] as f32)/2.0, snr_pkt: (rx[3] as i8) as f32 / 4.0, signal_rssi_pkt: -(rx[4] as f32)/2.0 })
    }

    async fn set_dio2_as_rf_switch_ctrl(&mut self, enabled: bool) -> Result<(), Error<SPI::Error>> {
        let tx = [0x9Du8, enabled as u8];
        let mut rx = [0u8; 2];
        self.spi_transfer(&tx, &mut rx).await?;
        Ok(())
    }

    async fn spi_read_with_payload(&mut self, header: &mut [u8], buffer: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        self.wait_busy(1, 150).await?;
        self.spi.transaction(&mut [Operation::Write(header), Operation::Read(buffer)]).await.map_err(Error::Spi)?;
        Ok(())
    }

    async fn spi_write_with_payload(&mut self, header: &[u8], payload: &[u8]) -> Result<(), Error<SPI::Error>> {
        self.wait_busy(1, 150).await?;
        self.spi.transaction(&mut [Operation::Write(header), Operation::Write(payload)]).await.map_err(Error::Spi)?;
        Ok(())
    }
}