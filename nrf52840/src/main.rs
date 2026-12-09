#![no_main]
#![no_std]

mod log;

use core::fmt::Write;
use crate::log::{check, log};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::spim::Spim;
use embassy_nrf::usb::Driver;
use embassy_nrf::usb::vbus_detect::{HardwareVbusDetect, VbusDetect};
use embassy_nrf::{Peri, bind_interrupts, pac, peripherals, spim, usb};
use embassy_time::{Delay, Duration, Timer, WithTimeout};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use embassy_usb::driver::EndpointError;
use embassy_usb::{Builder, Config};
use embedded_hal_bus::spi::ExclusiveDevice;
use panic_halt as _;
use poc_sx1262::config::bandwidth::Bandwidth;
use poc_sx1262::config::coding_rate::CodingRate;
use poc_sx1262::config::header_type::HeaderType;
use poc_sx1262::config::packet_type::PacketType;
use poc_sx1262::config::ramp_time::RampTime;
use poc_sx1262::config::rx_mode::RxMode;
use poc_sx1262::config::spreading_factor::SpreadingFactor;
use poc_sx1262::statuses::irq_flag::{IrqFlag, IrqFlags};
use poc_sx1262::statuses::stand_by_mode::StandByMode;

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => usb::vbus_detect::InterruptHandler;
    SPIM3 => spim::InterruptHandler<peripherals::SPI3>;
});

pub enum Role {
    Tx,
    Rx,
}
const ROLE: Role = Role::Tx;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_nrf::init(embassy_nrf::config::Config::default());
    /*let lights: LedLights<Output<'static>> = LedLights::new(
        Output::new(p.P0_26, Level::High, OutputDrive::Standard),
        Output::new(p.P0_30, Level::High, OutputDrive::Standard),
        Output::new(p.P0_06, Level::High, OutputDrive::Standard),
        Polarity::ActiveLow
    );*/

    let mut conf = spim::Config::default();
    conf.frequency = spim::Frequency::M1;
    conf.mode = spim::MODE_0;

    let sck = p.P1_13;
    let miso = p.P1_14;
    let mosi = p.P1_15;
    let spim = Spim::new(p.SPI3, Irqs, sck, miso, mosi, conf);

    let nss = Output::new(p.P0_04, Level::High, OutputDrive::Standard);
    let reset = Output::new(p.P0_28, Level::High, OutputDrive::Standard);
    let busy = Input::new(p.P0_29, Pull::None);
    let rf_switch = Output::new(p.P0_05, Level::High, OutputDrive::Standard);
    let dio1 = Input::new(p.P0_03, Pull::None);

    join(usb_run(p.USBD), smoke_test(spim, nss, reset, busy, rf_switch, dio1)).await;
}

async fn smoke_test(
    spim: Spim<'static>,
    nss: Output<'static>,
    reset: Output<'static>,
    busy: Input<'static>,
    _rf_switch: Output<'static>,
    mut dio1: Input<'static>,
) {
    log!("ST", "Smoke Test Started");
    let spi_dev = ExclusiveDevice::new(spim, nss, Delay).unwrap();
    let mut sx1262 = poc_sx1262::Sx1262::new(spi_dev, busy, reset, Delay);

    let stby_mode = StandByMode::RC;

    check("init", sx1262.init(5_000, stby_mode, PacketType::PacketTypeLoRa).await);
    if let Some(value) = check("read_reg", sx1262.read_register(0x0740u16).await) {
        log!("sync_msb", "{:#04x}", value);
    }

    check("set_freq", sx1262.set_frequency(868_100_000).await);
    check("pa_config", sx1262.set_pa_config().await);
    check("set_tx_params", sx1262.set_tx_params(0, RampTime::SetRamp200U).await);

    check("set_buff_base_addr", sx1262.set_buffer_base_address(0x00, 0x00).await);
    check("mod_params", sx1262.set_modulation_params(SpreadingFactor::SF7, Bandwidth::Khz125, CodingRate::LoRaCR4_5).await);

    if let Some(irq_status) = check("get_irq_status", sx1262.get_irq_status().await) {
        log!("irq_status", "{:?}", irq_status);
    }

    check("clr_irq_status", sx1262.clear_irq_status(IrqFlags::all()).await);


    match ROLE {
        Role::Tx => {
            let mut x: u32 = 0;
            loop {
                x += 1; // At the start of each loop, instead of the end
                let mut text: heapless::String<64> = heapless::String::new();
                let _ = write!(text, "hello: {}", x);
                check("clr_irq_status", sx1262.clear_irq_status(IrqFlags::all()).await);

                let flags = IrqFlags::empty()
                    .with(IrqFlag::TxDone)
                    .with(IrqFlag::Timeout);
                check("set_dio_irq_params", sx1262.set_dio_irq_params(flags, flags).await);

                check("pkt_params", sx1262.set_packet_params(8, HeaderType::Explicit, text.len() as u8, true, false).await);
                check("write_buffer", sx1262.write_buffer(0x00, text.as_bytes()).await);
                check("set_tx", sx1262.set_tx(1_000_000).await);

                if check("wait_for_high_dio1", dio1.wait_for_high().with_timeout(Duration::from_millis(1_500)).await).is_some()
                {
                    if let Some(irq_status) = check("get_irq_status", sx1262.get_irq_status().await) {
                        if irq_status.contains(IrqFlag::TxDone) || irq_status.contains(IrqFlag::Timeout) {
                            log!("irq_status", "{:?}", irq_status);
                        }

                        check("clr_irq_status", sx1262.clear_irq_status(irq_status).await);
                    }
                }

                Timer::after_secs(5).await;

            }
        },
        Role::Rx => {
            check("set_packet_params", sx1262.set_packet_params(8, HeaderType::Explicit, 255, true, false).await);

            let flags = IrqFlags::empty()
                .with(IrqFlag::RxDone)
                .with(IrqFlag::Timeout)
                .with(IrqFlag::CrcError)
                .with(IrqFlag::HeaderError);

            let rx_mode = RxMode::Continuous;

            check("set_dio_irq_params", sx1262.set_dio_irq_params(flags, flags).await);
            check("clr_irq_status", sx1262.clear_irq_status(IrqFlags::all()).await);
            check("set_rx", sx1262.set_rx(rx_mode).await);

            loop {
                let result = dio1.wait_for_high().with_timeout(Duration::from_secs(15)).await;

                if result.is_err() {
                    log!("wait_for_high_dio1", "timed out after 15s");
                    continue;
                }

                if let Some(irq_check) = check("get_irq_status", sx1262.get_irq_status().await) {
                    if irq_check.contains(IrqFlag::CrcError) {
                        log!("irq_flag", "crc error");
                    } else if irq_check.contains(IrqFlag::HeaderError) {
                        log!("irq_flag", "header error");
                    } else if irq_check.contains(IrqFlag::RxDone) {
                        if let Some(buff_status) = check("get_buffer_status", sx1262.get_rx_buffer_status().await) {
                            let mut rx_buff = [0u8; 255];
                            check("read_buffer", sx1262.read_buffer(buff_status.start, &mut rx_buff[..buff_status.payload_len as usize]).await);

                            if let Some(pkt_status) = check("get_pkt_status", sx1262.get_rx_pkt_status().await) {
                                log!("rx_result", "{:?} | rssi {:.1} dBm | snr {:.2} dB", core::str::from_utf8(&rx_buff[..buff_status.payload_len as usize]).unwrap_or("<invalid>"), pkt_status.rssi_pkt, pkt_status.snr_pkt);
                            }
                        }
                    }
                    check("clr_irq_status", sx1262.clear_irq_status(irq_check).await);
                }
                else {
                    check("clr_irq_status", sx1262.clear_irq_status(IrqFlags::all()).await);
                }
            }
        }
    }
}

async fn usb_run(p: Peri<'static, peripherals::USBD>) {
    pac::CLOCK.tasks_hfclkstart().write_value(1);
    while pac::CLOCK.events_hfclkstarted().read() != 1 {}
    let driver = Driver::new(p, Irqs, HardwareVbusDetect::new(Irqs));

    let mut config = Config::new(0xc0de, 0xcafe);
    config.manufacturer = Some("Ten7Ltd");
    config.product = Some("Ten7-Tracer");
    config.serial_number = Some("1236354");
    config.max_power = 100;
    config.max_packet_size_0 = 64;

    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 256];
    let mut msos_descriptor = [0; 256];
    let mut control_buf = [0; 64];

    let mut state = State::new();
    let mut builder = Builder::new(
        driver,
        config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut msos_descriptor,
        &mut control_buf,
    );

    let mut class = CdcAcmClass::new(&mut builder, &mut state, 64);

    let mut usb = builder.build();
    let usb_fut = usb.run();

    let send_fut = async {
        loop {
            class.wait_connection().await;
            let _ = drain_logs(&mut class).await;
        }
    };

    join(usb_fut, send_fut).await;
}

struct Disconnected {}

impl From<EndpointError> for Disconnected {
    fn from(val: EndpointError) -> Self {
        match val {
            EndpointError::BufferOverflow => panic!("Buffer overflow"),
            _ => Disconnected {},
        }
    }
}

async fn drain_logs<'d, V: VbusDetect + 'd>(
    class: &mut CdcAcmClass<'d, Driver<'d, V>>,
) -> Result<(), Disconnected> {
    while !class.dtr() {
        Timer::after_millis(100).await;
    }

    let mut buffer = [0u8; 64];
    let n = log::read(&mut buffer).await;
    if n > 0 && n <= 64 {
        let data = &buffer[..n];
        class.write_packet(data).await?;
    }

    Ok(())
}