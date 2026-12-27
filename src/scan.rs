use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use device_daemon_core::{
    minimum_modbus_rtu_delay,
    scan::{
        self, AddressPlan, ConfigureResult, FlowControl, Parity, ScanProfile, SerialProbe,
        SerialSettings,
    },
    tcp_scan::{self, TcpProbe, TcpScanProfile},
};
use sdm72_lib::{protocol as proto, tokio_async::SDM72};
use std::{io::Write, time::Duration};
use tokio_modbus::{client::Context as ModbusContext, prelude::SlaveContext, Slave};

use crate::config::ResolvedConnection;

pub async fn run(
    connection: &ResolvedConnection,
    max_address: u8,
    force: bool,
    timeout: Duration,
    delay: Duration,
) -> Result<()> {
    if !(proto::Address::MIN..=proto::Address::MAX).contains(&max_address) {
        bail!(
            "Maximum scan address must be in range {}..={}, got {max_address}",
            proto::Address::MIN,
            proto::Address::MAX
        );
    }

    match connection {
        ResolvedConnection::Tcp { address, slave } => {
            if !confirm_single_device(force, "TCP endpoint").await? {
                println!("TCP scan aborted.");
                return Ok(());
            }
            scan_tcp(*address, *slave, max_address, timeout, delay).await
        }
        ResolvedConnection::Serial {
            device,
            baud_rate,
            address,
            parity_and_stop_bit,
        } => {
            if !confirm_single_device(force, "RS485 bus").await? {
                println!("Serial scan aborted.");
                return Ok(());
            }
            scan_serial(
                device,
                *baud_rate,
                *address,
                *parity_and_stop_bit,
                max_address,
                timeout,
                delay,
            )
            .await
        }
    }
}

async fn confirm_single_device(force: bool, target: &str) -> Result<bool> {
    if force {
        return Ok(true);
    }
    println!("Address scanning sends read requests to multiple Modbus addresses.");
    println!("Ensure only ONE SDM72 meter is connected to this {target}.");
    scan::confirm_yes_no(
        "Do you want to continue? [y/N] ",
        Some("Please answer y or n. "),
    )
    .await
}

async fn scan_tcp(
    socket_addr: std::net::SocketAddr,
    default_address: proto::Address,
    max_address: u8,
    timeout: Duration,
    delay: Duration,
) -> Result<()> {
    let context = tokio::time::timeout(
        timeout,
        tokio_modbus::client::tcp::connect_slave(socket_addr, Slave(*default_address)),
    )
    .await
    .context("Timed out connecting to the TCP endpoint for scanning")?
    .with_context(|| format!("Cannot connect to TCP endpoint {socket_addr}"))?;
    let profile = TcpScanProfile {
        default_address: Some(*default_address),
        broadcast_address: None,
        addresses: (proto::Address::MIN..=max_address).collect(),
        operation_timeout: timeout,
        delay_between_probes: delay,
        stop_after_first_match: true,
    };
    let mut probe = Sdm72TcpProbe { context };
    let (shutdown, signal_task) = scan::ctrl_c_shutdown();
    let result = tcp_scan::scan(&profile, &mut probe, shutdown).await;
    scan::stop_signal_task(signal_task).await;
    let report = result?;
    if report.cancelled {
        println!("TCP scan cancelled.");
    } else if let Some(found) = report.matches.first() {
        println!(
            "SDM72 meter found at Modbus address {} (serial number {}; {} addresses checked).",
            found.address, found.details, report.probes_attempted
        );
    } else {
        bail!(
            "No SDM72 meter responded at TCP addresses {0}..={max_address}.",
            proto::Address::MIN
        );
    }
    Ok(())
}

async fn scan_serial(
    device: &str,
    default_baud_rate: proto::BaudRate,
    default_address: proto::Address,
    default_parity: proto::ParityAndStopBit,
    max_address: u8,
    timeout: Duration,
    delay: Duration,
) -> Result<()> {
    let default_serial = serial_settings(default_baud_rate, default_parity);
    let supported_serial = [
        proto::BaudRate::B1200,
        proto::BaudRate::B2400,
        proto::BaudRate::B4800,
        proto::BaudRate::B9600,
        proto::BaudRate::B19200,
    ]
    .into_iter()
    .flat_map(|baud_rate| {
        [
            proto::ParityAndStopBit::NoParityOneStopBit,
            proto::ParityAndStopBit::EvenParityOneStopBit,
            proto::ParityAndStopBit::OddParityOneStopBit,
            proto::ParityAndStopBit::NoParityTwoStopBits,
        ]
        .into_iter()
        .map(move |parity| serial_settings(baud_rate, parity))
    })
    .collect();
    let minimum_delay = minimum_modbus_rtu_delay(u16::from(&proto::BaudRate::B1200) as u32)?;
    let profile = ScanProfile {
        default_serial,
        supported_serial,
        addresses: AddressPlan {
            default: Some(*default_address),
            broadcast: None,
            addresses: (proto::Address::MIN..=max_address).collect(),
        },
        operation_timeout: timeout,
        delay_between_probes: delay.max(minimum_delay),
        stop_after_first_match: true,
    };
    let mut probe = Sdm72SerialProbe {
        device: device.to_owned(),
        context: None,
    };
    let (shutdown, signal_task) = scan::ctrl_c_shutdown();
    let result = scan::scan(&profile, &mut probe, shutdown).await;
    scan::stop_signal_task(signal_task).await;
    let report = result?;
    if report.cancelled {
        println!("Serial scan cancelled.");
    } else if let Some(found) = report.matches.first() {
        println!(
            "SDM72 meter found at Modbus address {} (serial number {}; {} addresses checked; {} baud, {:?} parity/stop bits).",
            found.address,
            found.details,
            report.probes_attempted,
            found.serial.baud_rate,
            found.serial.parity
        );
    } else {
        bail!(
            "No SDM72 meter responded on {device} at addresses {}..={max_address}.",
            proto::Address::MIN
        );
    }
    Ok(())
}

struct Sdm72TcpProbe {
    context: ModbusContext,
}

#[async_trait]
impl TcpProbe for Sdm72TcpProbe {
    type Match = u32;

    async fn probe(&mut self, address: u8) -> Result<Option<Self::Match>> {
        print!("Checking Modbus address {address} ... ");
        std::io::stdout()
            .flush()
            .context("Failed to flush scan progress")?;
        self.context.set_slave(Slave(address));
        match read_identity(&mut self.context).await {
            Ok(serial_number) => {
                println!("found meter with serial number {serial_number}.");
                Ok(Some(serial_number))
            }
            Err(error) => {
                log::debug!("No SDM72 response at TCP address {address}: {error:#}");
                println!("no response.");
                Ok(None)
            }
        }
    }
}

struct Sdm72SerialProbe {
    device: String,
    context: Option<ModbusContext>,
}

#[async_trait]
impl SerialProbe for Sdm72SerialProbe {
    type Match = u32;

    async fn configure(&mut self, settings: SerialSettings) -> Result<ConfigureResult> {
        self.context = None;
        let builder = tokio_serial::new(&self.device, settings.baud_rate)
            .data_bits(tokio_serial::DataBits::Eight)
            .parity(match settings.parity {
                Parity::None => tokio_serial::Parity::None,
                Parity::Even => tokio_serial::Parity::Even,
                Parity::Odd => tokio_serial::Parity::Odd,
            })
            .stop_bits(match settings.stop_bits {
                1 => tokio_serial::StopBits::One,
                2 => tokio_serial::StopBits::Two,
                _ => return Ok(ConfigureResult::Unsupported),
            })
            .flow_control(tokio_serial::FlowControl::None);
        let device = self.device.clone();
        let serial =
            tokio::task::spawn_blocking(move || tokio_serial::SerialStream::open(&builder))
                .await
                .context("Failed while opening the serial scan device")?;
        let serial = match serial {
            Ok(serial) => serial,
            Err(error)
                if matches!(
                    error.kind(),
                    tokio_serial::ErrorKind::InvalidInput
                        | tokio_serial::ErrorKind::Io(
                            std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported
                        )
                ) =>
            {
                log::debug!(
                    "Serial adapter does not support {} baud settings: {error}",
                    settings.baud_rate
                );
                return Ok(ConfigureResult::Unsupported);
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Cannot open serial scan device {device}"));
            }
        };
        self.context = Some(tokio_modbus::client::rtu::attach_slave(serial, Slave(1)));
        Ok(ConfigureResult::Ready)
    }

    async fn probe(&mut self, address: u8) -> Result<Option<Self::Match>> {
        print!("Checking Modbus address {address} ... ");
        std::io::stdout()
            .flush()
            .context("Failed to flush scan progress")?;
        let context = self
            .context
            .as_mut()
            .context("Serial scan transport is not configured")?;
        context.set_slave(Slave(address));
        match read_identity(context).await {
            Ok(serial_number) => {
                println!("found meter with serial number {serial_number}.");
                Ok(Some(serial_number))
            }
            Err(error) => {
                log::debug!("No SDM72 response at serial address {address}: {error:#}");
                println!("no response.");
                Ok(None)
            }
        }
    }
}

async fn read_identity(context: &mut ModbusContext) -> Result<u32> {
    let serial_number = SDM72::serial_number(context).await?;
    Ok(*serial_number)
}

fn serial_settings(
    baud_rate: proto::BaudRate,
    parity_and_stop_bit: proto::ParityAndStopBit,
) -> SerialSettings {
    let (parity, stop_bits) = match parity_and_stop_bit {
        proto::ParityAndStopBit::NoParityOneStopBit => (Parity::None, 1),
        proto::ParityAndStopBit::EvenParityOneStopBit => (Parity::Even, 1),
        proto::ParityAndStopBit::OddParityOneStopBit => (Parity::Odd, 1),
        proto::ParityAndStopBit::NoParityTwoStopBits => (Parity::None, 2),
    };
    SerialSettings {
        baud_rate: u16::from(&baud_rate) as u32,
        data_bits: 8,
        parity,
        stop_bits,
        flow_control: FlowControl::None,
    }
}
