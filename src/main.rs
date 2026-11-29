use anyhow::{Context, Result};
use clap::Parser;
use flexi_logger::{Logger, LoggerHandle};
use log::*;
use sdm72_lib::{protocol as proto, tokio_async_safe_client::SafeClient};
use std::{future::Future, io, ops::Deref, panic, pin::Pin, time::Duration};
use tokio_modbus::{
    client::{Client, Context as ModbusContext},
    Slave,
};

mod commandline;
mod daemon;
mod mqtt;

struct TimeoutModbusClient {
    inner: ModbusContext,
    timeout: Duration,
}

#[async_trait::async_trait]
impl Client for TimeoutModbusClient {
    async fn call(
        &mut self,
        request: tokio_modbus::Request<'_>,
    ) -> tokio_modbus::Result<tokio_modbus::Response> {
        match tokio::time::timeout(self.timeout, self.inner.call(request)).await {
            Ok(result) => result,
            Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("Modbus request timed out after {:?}", self.timeout),
            )
            .into()),
        }
    }

    async fn disconnect(&mut self) -> io::Result<()> {
        self.inner.disconnect().await
    }
}

impl tokio_modbus::prelude::SlaveContext for TimeoutModbusClient {
    fn set_slave(&mut self, slave: Slave) {
        self.inner.set_slave(slave);
    }
}

fn logging_init(loglevel: LevelFilter) -> LoggerHandle {
    let log_handle = Logger::try_with_env_or_str(loglevel.as_str())
        .expect("Cannot init logging")
        .start()
        .expect("Cannot start logging");

    panic::set_hook(Box::new(|panic_info| {
        let (filename, line, column) = panic_info
            .location()
            .map(|loc| (loc.file(), loc.line(), loc.column()))
            .unwrap_or(("<unknown>", 0, 0));
        let cause = panic_info
            .payload()
            .downcast_ref::<String>()
            .map(String::deref);
        let cause = cause.unwrap_or_else(|| {
            panic_info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .unwrap_or("<cause unknown>")
        });

        error!(
            "Thread '{}' panicked at {}:{}:{}: {}",
            std::thread::current().name().unwrap_or("<unknown>"),
            filename,
            line,
            column,
            cause
        );
    }));
    log_handle
}

fn minimum_rtu_delay(baud_rate: &proto::BaudRate) -> Duration {
    // https://minimalmodbus.readthedocs.io/en/stable/serialcommunication.html#timing-of-the-serial-communications
    let rate = u16::from(baud_rate) as f64;
    let bit_time = Duration::from_secs_f64(1.0 / rate);
    let char_time = bit_time * 11;
    let result = Duration::from_millis((char_time.as_secs_f64() * 3.5 * 1_000.0) as u64);
    let min_duration = Duration::from_micros(1_750);
    if result < min_duration {
        min_duration
    } else {
        result
    }
}

fn check_rtu_delay(delay: Duration, baud_rate: &proto::BaudRate) -> Duration {
    let min_rtu_delay = minimum_rtu_delay(baud_rate);
    if delay < min_rtu_delay {
        warn!(
            "Your RTU delay of {delay:?} is below the minimum delay of {min_rtu_delay:?}, fallback to minimum"
        );
        return min_rtu_delay;
    }
    delay
}

async fn connect_client(
    connection: &commandline::Connection,
    timeout: Duration,
) -> Result<SafeClient> {
    let ctx: ModbusContext = match connection {
        commandline::Connection::Tcp { address, slave, .. } => {
            let socket_addr = address
                .parse()
                .with_context(|| format!("Cannot parse address {address}"))?;
            trace!("Open TCP address {socket_addr} slave {slave}");
            tokio_modbus::client::tcp::connect_slave(socket_addr, Slave(**slave))
                .await
                .with_context(|| format!("Cannot open {socket_addr:?}"))?
        }
        commandline::Connection::Rtu {
            device,
            baud_rate,
            address,
            parity_and_stop_bit,
            ..
        } => {
            trace!(
                "Open RTU {device} address {address} baud rate {baud_rate} parity and stop bits {parity_and_stop_bit}"
            );
            let serial =
                tokio_serial::SerialStream::open(&sdm72_lib::tokio_common::serial_port_builder(
                    device,
                    baud_rate,
                    parity_and_stop_bit,
                ))
                .with_context(|| format!("Cannot open device {device} baud rate {baud_rate}"))?;
            tokio_modbus::client::rtu::attach_slave(serial, Slave(**address))
        }
    };
    let client: Box<dyn Client> = Box::new(TimeoutModbusClient {
        inner: ctx,
        timeout,
    });
    Ok(SafeClient::new(ModbusContext::from(client)))
}

async fn ensure_authorization(client: &mut SafeClient) -> Result<()> {
    if proto::KPPA::Authorized
        != client
            .kppa()
            .await
            .with_context(|| "Cannot get authorization")?
    {
        let passwd = tokio::task::spawn_blocking(|| {
            dialoguer::Input::new()
                .with_prompt("Authorization is required, please enter password")
                .validate_with(|input: &String| -> Result<(), String> {
                    commandline::parse_password(input)?;
                    Ok(())
                })
                .default(proto::Password::default().to_string())
                .interact_text()
        })
        .await
        .context("Authorization prompt task failed")??;
        client
            .set_kppa(commandline::parse_password(&passwd).map_err(anyhow::Error::msg)?)
            .await
            .with_context(|| "Authorization failed")?;
    }
    Ok(())
}

async fn with_authorization<'a>(
    client: &'a mut SafeClient,
    f: impl FnOnce(&'a mut SafeClient) -> Pin<Box<dyn Future<Output = Result<String>> + 'a>>,
) -> Result<()> {
    ensure_authorization(client).await?;
    let msg = f(client).await?;
    println!("{msg}");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = commandline::Args::parse();
    let mut delay = args.delay;
    let _log_handle = logging_init(args.verbose.log_level_filter());

    if let commandline::Connection::Rtu { baud_rate, .. } = &args.connection {
        delay = check_rtu_delay(delay, baud_rate);
    }

    let command = match &args.connection {
        commandline::Connection::Tcp { command, .. }
        | commandline::Connection::Rtu { command, .. } => command,
    };

    if let commandline::Commands::Daemon {
        poll_interval,
        mode,
    } = command
    {
        let interval = delay.max(*poll_interval);
        daemon::run(
            || connect_client(&args.connection, args.timeout),
            mode.clone(),
            interval,
            delay,
            args.no_json,
        )
        .await?;
        return Ok(());
    }

    let mut client = connect_client(&args.connection, args.timeout).await?;
    match command {
        commandline::Commands::Daemon { .. } => unreachable!(),
        commandline::Commands::ReadAll => {
            let values = client
                .read_all(&delay)
                .await
                .with_context(|| "Cannot read all values")?;
            if args.no_json {
                println!("{values}");
            } else {
                println!("{}", serde_json::to_string_pretty(&values)?);
            }
        }
        commandline::Commands::ReadAllSettings => {
            let settings = client
                .read_all_settings(&delay)
                .await
                .with_context(|| "Cannot read all settings")?;
            if args.no_json {
                println!("{settings}");
            } else {
                println!("{}", serde_json::to_string_pretty(&settings)?);
            }
        }
        commandline::Commands::Password { password } => {
            client
                .set_kppa(*password)
                .await
                .with_context(|| "Cannot set authorization")?;
        }
        commandline::Commands::SetWiringType { wiring_type } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_system_type(**wiring_type)
                        .await
                        .with_context(|| "Cannot set wiring type")?;
                    Ok(format!(
                        "Wiring type successfully changed to: {}",
                        **wiring_type
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetParityAndStopBit {
            parity_and_stop_bit,
        } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_parity_and_stop_bit(**parity_and_stop_bit)
                        .await
                        .with_context(|| "Cannot set parity and stop bit")?;
                    Ok(format!(
                        "Parity and stop bit successfully changed to: {}",
                        **parity_and_stop_bit
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetBaudRate { baud_rate } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_baud_rate(*baud_rate)
                        .await
                        .with_context(|| "Cannot set baud rate")?;
                    Ok(format!("Baud rate successfully changed to: {baud_rate}"))
                })
            })
            .await?;
        }
        commandline::Commands::SetAddress { address } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_address(*address)
                        .await
                        .with_context(|| "Cannot set RS485 address")?;
                    Ok(format!("Address successfully changed to: {address}"))
                })
            })
            .await?;
        }
        commandline::Commands::SetPulseConstant {
            pulse_constant_in_kwh,
        } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_pulse_constant(**pulse_constant_in_kwh)
                        .await
                        .with_context(|| "Cannot set pulse constant")?;
                    Ok(format!(
                        "Pulse constant successfully changed to: {}",
                        **pulse_constant_in_kwh
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetPassword { password } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_password(*password)
                        .await
                        .with_context(|| "Cannot set password")?;
                    Ok(format!("Password successfully changed to: {password}"))
                })
            })
            .await?;
        }
        commandline::Commands::SetAutoScrollTime {
            auto_scroll_time_in_seconds,
        } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_auto_scroll_time(*auto_scroll_time_in_seconds)
                        .await
                        .with_context(|| "Cannot set auto scroll time")?;
                    Ok(format!(
                        "Auto scroll time successfully changed to: {auto_scroll_time_in_seconds}"
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetBacklightTime {
            backlight_time_in_minutes,
        } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_backlight_time(*backlight_time_in_minutes)
                        .await
                        .with_context(|| "Cannot set backlight time")?;
                    Ok(format!(
                        "Backlight time successfully changed to: {backlight_time_in_minutes}"
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetPulseEnergyType { pulse_energy_type } => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .set_pulse_energy_type(**pulse_energy_type)
                        .await
                        .with_context(|| "Cannot set pulse energy type")?;
                    Ok(format!(
                        "Pulse energy type successfully changed to: {}",
                        **pulse_energy_type
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::ResetHistoricalData => {
            with_authorization(&mut client, |client| {
                Box::pin(async move {
                    client
                        .reset_historical_data()
                        .await
                        .with_context(|| "Cannot reset historical data")?;
                    Ok("Historical data successfully reset".to_string())
                })
            })
            .await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtu_delay() {
        assert_eq!(minimum_rtu_delay(&proto::BaudRate::B1200).as_millis(), 32);
        assert_eq!(minimum_rtu_delay(&proto::BaudRate::B2400).as_millis(), 16);
        assert_eq!(minimum_rtu_delay(&proto::BaudRate::B4800).as_millis(), 8);
        assert_eq!(minimum_rtu_delay(&proto::BaudRate::B9600).as_millis(), 4);
        assert_eq!(minimum_rtu_delay(&proto::BaudRate::B19200).as_millis(), 2);
    }
}
