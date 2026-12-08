#![no_main]
#![no_std]

mod log;

use crate::log::{check, log};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::spim::Spim;
use embassy_nrf::usb::Driver;
use embassy_nrf::usb::vbus_detect::{HardwareVbusDetect, VbusDetect};
use embassy_nrf::{Peri, bind_interrupts, pac, peripherals, spim, usb};
use embassy_time::{Delay, Timer};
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
use poc_sx1262::config::spreading_factor::SpreadingFactor;
use poc_sx1262::statuses::chip_mode::ChipMode;
use poc_sx1262::statuses::device_error::DeviceError;
use poc_sx1262::statuses::irq_flag::{IrqFlag, IrqFlags};
use poc_sx1262::statuses::stand_by_mode::StandByMode;

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => usb::vbus_detect::InterruptHandler;
    SPIM3 => spim::InterruptHandler<peripherals::SPI3>;
});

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

    join(usb_run(p.USBD), smoke_test(spim, nss, reset, busy)).await;
}

async fn smoke_test(
    spim: Spim<'static>,
    nss: Output<'static>,
    reset: Output<'static>,
    busy: Input<'static>,
) {
    log!("ST", "Smoke Test Started");
    let spi_dev = ExclusiveDevice::new(spim, nss, Delay).unwrap();
    let mut sx1262 = poc_sx1262::Sx1262::new(spi_dev, busy, reset, Delay);

    let stby_mode = StandByMode::XOSC;
    let expected_mode = match stby_mode {
        StandByMode::XOSC => ChipMode::StbyXosc,
        StandByMode::RC => ChipMode::StbyRc,
    };

    check("init", sx1262.init(5_000, stby_mode, PacketType::PacketTypeLoRa).await);
    if let Some(value) = check("read_reg", sx1262.read_register(0x0740u16).await) {
        log!("sync_msb", "{:#04x}", value);
    }

    check("set_freq", sx1262.set_frequency(868_000_000).await);
    check("pa_config", sx1262.set_pa_config().await);
    check("set_tx_params", sx1262.set_tx_params(0, RampTime::SetRamp200U).await);

    check("set_buff_base_addr", sx1262.set_buffer_base_address(0x00, 0x00).await);
    check("write_buffer", sx1262.write_buffer(0x00, b"hello").await);

    let mut read_buff= [0x00u8; 5];
    check("read_buffer", sx1262.read_buffer(0x00, &mut read_buff).await);

    log!("read_buff_array", "Got: {:?}", read_buff);
    log!("read_buff_normalised", "Got: {:?}", core::str::from_utf8(&read_buff).unwrap_or("<invalid>"));

    check("mod_params", sx1262.set_modulation_params(SpreadingFactor::SF7, Bandwidth::Khz125, CodingRate::LoRaCR4_5).await);
    check("pkt_params", sx1262.set_packet_params(8, HeaderType::Explicit, 5, true, false).await);

    let flags = IrqFlags::empty()
        .with(IrqFlag::TxDone)
        .with(IrqFlag::Timeout);
    check("set_dio_irq_param", sx1262.set_dio_irq_params(flags, flags).await);

    if let Some(irq_status) = check("get_irq_status", sx1262.get_irq_status().await) {
        log!("irq_status", "{:?}", irq_status);
    }

    check("clr_irq_status", sx1262.clear_irq_status(IrqFlags::all()).await);


    // GetStatus Loop
    loop {
        if let Some(result) = check("status", sx1262.get_status().await) {
            if result.mode != expected_mode {
                log!(
                    "expected_mode",
                    "Unexpected mode: Expected {:?}, Got {:?}",
                    expected_mode,
                    result.mode
                );
            }

            log!("radio", "Radio is in: {:?}", result.mode);

            if result.errors.any() {
                let xosc_failed = result.errors.contains(DeviceError::XoscStart);
                let pll_calib = result.errors.contains(DeviceError::PllCalib);

                if pll_calib {
                    log!("dev_err", "Pll_Calib");
                }
                if xosc_failed {
                    log!("dev_err", "XOSC Failed");
                }

                log!("radio_err", "Errors found: {:?}", result.errors);
            }
        }

        Timer::after_secs(2).await;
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