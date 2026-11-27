#![no_main]
#![no_std]

mod log;

use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_nrf::usb::Driver;
use embassy_nrf::usb::vbus_detect::{HardwareVbusDetect, VbusDetect};
use embassy_nrf::{bind_interrupts, pac, peripherals, usb, Peri, spim};
use embassy_nrf::gpio::{OutputDrive, Level, Output, Input, Pull};
use embassy_nrf::spim::Spim;
use embassy_time::Timer;
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use embassy_usb::driver::EndpointError;
use embassy_usb::{Builder, Config};
use panic_halt as _;
use crate::log::log;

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

    let sck  = p.P1_13;
    let miso = p.P1_14;
    let mosi = p.P1_15;
    let spim = Spim::new(p.SPI3, Irqs, sck, miso, mosi, conf);

    let nss = Output::new(p.P0_04, Level::High, OutputDrive::Standard);
    let reset = Output::new(p.P0_28, Level::High, OutputDrive::Standard);
    let busy = Input::new(p.P0_29, Pull::None);

    join(usb_run(p.USBD), smoke_test(spim, nss, reset, busy)).await;
}

async fn smoke_test(mut spim: Spim<'static>, mut nss: Output<'static>, mut reset: Output<'static>, busy: Input<'static>) {
    reset.set_low();
    Timer::after_micros(200).await;
    reset.set_high();

    let wait = wait_busy(&busy, 1, 100).await;
    if wait.is_err() {
        log!("SPIM", "Busy timed out after 100ms during calibration");
        return;
    }

    set_dio3as_txcoctrl(5_000, &mut spim, &mut nss).await;

    let txcobusy = wait_busy(&busy, 2, 100).await;
    if txcobusy.is_err() {
        log!("TXCO", "Busy timed out after 100ms");
    }

    clear_device_errors(&mut spim, &mut nss).await;

    let clr_dev_err = wait_busy(&busy, 2, 100).await;
    if clr_dev_err.is_err() {
        log!("ClearDeviceErrors", "Busy timed out after 100ms");
    }

    // GetStatus Loop
    loop {
        let tx = [0xC0u8, 0x00];
        let mut rx = [0u8; 2];

        let wait_result = wait_busy(&busy, 0, 100).await;
        if wait_result.is_err() {
            log!("BUSY", "Busy still reporting busy after 100ms");
            continue;
        }

        if !spi_transfer(&"GetStatus", &mut spim, &mut nss, &tx, &mut rx).await {
            continue;
        }

        let status = rx[1];
        let mode = (status >> 4) & 0b111; // Shifting bytes right by 4 and masking
        log!("RADIO", "Radio Mode: status={:#04x} mode={}", status, mode);

        if mode == 2 {
            let new_busy = wait_busy(&busy, 1, 100).await;
            if new_busy.is_err() {
                log!("Busy", "Busy still reporting busy after 100ms during preparation for GetStatus");
                continue;
            }

            let tx = [0x17u8, 0x00, 0x00, 0x00];
            let mut rx = [0u8; 4];
            if !spi_transfer(&"GetStatus", &mut spim, &mut nss, &tx, &mut rx).await {
                continue;
            }

            let errors = u16::from_be_bytes([rx[2], rx[3]]);
            log!("RADIO", "errors={:#018b}", errors);

            let xosc_failed = (errors >> 5) & 1;
            let pil_calib = (errors >> 2) & 1;

            if pil_calib == 1 {
                log!("GetDeviceErrors", "Pil_Calib");
            }
            if xosc_failed == 1 {
                log!("GetDeviceErrors", "XOSC Failed");
            }
        }

        Timer::after_secs(2).await;
    }
}

async fn clear_device_errors(spim: &mut Spim<'static>, nss: &mut Output<'static>) {
    let tx = [0x07u8, 0x00, 0x00];
    let mut rx = [0u8; 0];
    spi_transfer("ClearDeviceErrors", spim, nss, &tx, &mut rx).await;
}

async fn set_dio3as_txcoctrl(micro_seconds: u32, spim: &mut Spim<'static>, nss: &mut Output<'static>) {
    let delay: [u8; 3] = calculate_delay(micro_seconds);
    let tx = [0x97u8, 0x02, delay[0], delay[1], delay[2]];
    let mut rx = [0u8; 5];
    spi_transfer("SetTCXO", spim, nss, &tx, &mut rx).await;
}

fn calculate_delay(micro_seconds: u32) -> [u8; 3] {
    let count = micro_seconds * 8 / 125;
    let total_high_bytes = (count >> 16) as u8;
    let total_middle_bytes = (count >> 8) as u8;
    let total_low_bytes = (count % 256) as u8;

    [total_high_bytes, total_middle_bytes, total_low_bytes]
}

async fn spi_transfer(log_tag: &str, spim: &mut Spim<'static>, nss: &mut Output<'static>, tx: &[u8], rx: &mut [u8]) -> bool {
    nss.set_low();
    if let Err(e) = spim.transfer(rx, tx).await {
        log!(log_tag, "transfer failed: {:?}", e);
        nss.set_high();
        Timer::after_secs(1).await;
        return false
    }
    nss.set_high();
    true
}

async fn wait_busy(busy: &Input<'static>, initial_wait_timer_ms: u8, max_cycles: u8) -> Result<(), ()> { // Add Busy timeout error in the future
    if initial_wait_timer_ms > 0 {
        Timer::after_millis(initial_wait_timer_ms as u64).await;
    }

    for _ in 1..max_cycles {
        Timer::after_millis(1).await;

        if busy.is_low() {
            return Ok(())
        }
    }

    Err(())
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

async fn drain_logs<'d, V: VbusDetect + 'd>(class: &mut CdcAcmClass<'d, Driver<'d, V>>) -> Result<(), Disconnected> {
    let mut buffer = [0u8;64];
    let n = log::read(&mut buffer).await;
    if n > 0 && n <= 64 {
        let data = &buffer[..n];
        class.write_packet(data).await?;
    }

    Ok(())
}