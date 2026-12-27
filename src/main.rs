use anyhow::{Context, Result};
use clap::Parser;
use device_daemon_core::minimum_modbus_rtu_delay;
use device_daemon_core::service::ServiceAction as CoreServiceAction;
use log::*;
use sdm72_lib::{protocol as proto, tokio_async_safe_client::SafeClient};
use std::{future::Future, io, pin::Pin, time::Duration};
use tokio_modbus::{
    client::{Client, Context as ModbusContext},
    Slave,
};

mod commandline;
mod config;
mod daemon;
mod mqtt;
mod scan;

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

fn check_rtu_delay(delay: Duration, baud_rate: &proto::BaudRate) -> Result<Duration> {
    let min_rtu_delay = minimum_modbus_rtu_delay(u16::from(baud_rate) as u32)?;
    if delay < min_rtu_delay {
        warn!(
            "Your RTU delay of {delay:?} is below the minimum delay of {min_rtu_delay:?}, fallback to minimum"
        );
        return Ok(min_rtu_delay);
    }
    Ok(delay)
}

pub(crate) async fn connect_client(
    connection: &config::ResolvedConnection,
    timeout: Duration,
) -> Result<SafeClient> {
    let ctx: ModbusContext = match connection {
        config::ResolvedConnection::Tcp { address, slave } => {
            trace!("Open TCP address {address} slave {slave}");
            tokio_modbus::client::tcp::connect_slave(*address, Slave(**slave))
                .await
                .with_context(|| format!("Cannot open {address:?}"))?
        }
        config::ResolvedConnection::Serial {
            device,
            baud_rate,
            address,
            parity_and_stop_bit,
        } => {
            trace!(
                "Open serial RTU {device} address {address} baud rate {baud_rate} parity and stop bits {parity_and_stop_bit}"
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

fn read_authorization_password() -> Result<String> {
    use std::io::Write;

    let default = proto::Password::default();
    loop {
        print!(
            "Authorization is required, please enter password [{}]: ",
            default
        );
        io::stdout().flush().context("Cannot flush stdout")?;
        let mut input = String::new();
        if io::stdin()
            .read_line(&mut input)
            .context("Cannot read password from stdin")?
            == 0
        {
            anyhow::bail!("Cannot read password from stdin");
        }
        let input = input.trim();
        let value = if input.is_empty() {
            default.to_string()
        } else {
            input.to_owned()
        };
        match commandline::parse_password(&value) {
            Ok(_) => return Ok(value),
            Err(error) => eprintln!("Invalid password: {error}"),
        }
    }
}

async fn ensure_authorization(client: &mut SafeClient) -> Result<()> {
    if proto::KPPA::Authorized
        != client
            .kppa()
            .await
            .with_context(|| "Cannot get authorization")?
    {
        let passwd = tokio::task::spawn_blocking(read_authorization_password)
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
    let mut args = commandline::Args::parse();
    let _log_handle =
        device_daemon_core::logging::init_flexi_logger(args.verbose.log_level_filter())?;

    if let Some(commandline::Connection::Service { action }) = args.connection.as_ref() {
        let (core_action, options) = action.as_core_parts();
        if matches!(core_action, CoreServiceAction::Install) {
            config::Config::load(&args.config)?;
        }
        return device_daemon_core::service_cli::manage_configured_service(
            core_action,
            "sdm72",
            options,
            &args.config,
            &[],
        );
    }

    let config = config::Config::load(&args.config)?;
    let (connection, command) = config.resolve_connection(args.connection.take())?;
    let timeout = args.timeout.unwrap_or(config.connection.timeout);
    let mut delay = args.delay.unwrap_or(config.connection.delay);
    if timeout.is_zero() {
        anyhow::bail!("Modbus timeout must be greater than zero");
    }
    if let Some(baud_rate) = connection.baud_rate() {
        delay = check_rtu_delay(delay, &baud_rate)?;
    }

    let daemon_options = match command {
        Some(commandline::Commands::Daemon {
            poll_interval,
            output_mode,
            format,
        }) => (poll_interval, output_mode, format),
        None => (None, None, None),
        Some(commandline::Commands::Scan { max_address, force }) => {
            scan::run(&connection, max_address, force, timeout, delay).await?;
            return Ok(());
        }
        Some(command) => {
            let mut client = connect_client(&connection, timeout).await?;
            return run_command(command, &mut client, delay, args.no_json).await;
        }
    };

    let (poll_interval, output_mode, format) = daemon_options;
    let interval = poll_interval.unwrap_or(config.daemon.poll_interval);
    let mode = output_mode.unwrap_or(config.output.mode);
    let output_format = format.unwrap_or(if args.no_json && mode == config::OutputMode::Console {
        commandline::OutputFormat::Individual
    } else {
        config.output.format
    });
    daemon::run(
        &connection,
        &config,
        mode,
        interval,
        delay,
        timeout,
        output_format,
    )
    .await
}

async fn run_command(
    command: commandline::Commands,
    client: &mut SafeClient,
    delay: Duration,
    no_json: bool,
) -> Result<()> {
    match command {
        commandline::Commands::Daemon { .. } | commandline::Commands::Scan { .. } => {
            unreachable!("daemon and scan commands are handled before client connection")
        }
        commandline::Commands::ReadAll => {
            let values = client
                .read_all(&delay)
                .await
                .with_context(|| "Cannot read all values")?;
            if no_json {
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
            if no_json {
                println!("{settings}");
            } else {
                println!("{}", serde_json::to_string_pretty(&settings)?);
            }
        }
        commandline::Commands::Password { password } => {
            client
                .set_kppa(password)
                .await
                .with_context(|| "Cannot set authorization")?;
        }
        commandline::Commands::SetWiringType { wiring_type } => {
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_system_type(*wiring_type)
                        .await
                        .with_context(|| "Cannot set wiring type")?;
                    Ok(format!(
                        "Wiring type successfully changed to: {}",
                        *wiring_type
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetParityAndStopBit {
            parity_and_stop_bit,
        } => {
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_parity_and_stop_bit(*parity_and_stop_bit)
                        .await
                        .with_context(|| "Cannot set parity and stop bit")?;
                    Ok(format!(
                        "Parity and stop bit successfully changed to: {}",
                        *parity_and_stop_bit
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetBaudRate { baud_rate } => {
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_baud_rate(baud_rate)
                        .await
                        .with_context(|| "Cannot set baud rate")?;
                    Ok(format!("Baud rate successfully changed to: {baud_rate}"))
                })
            })
            .await?;
        }
        commandline::Commands::SetAddress { address } => {
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_address(address)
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
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_pulse_constant(*pulse_constant_in_kwh)
                        .await
                        .with_context(|| "Cannot set pulse constant")?;
                    Ok(format!(
                        "Pulse constant successfully changed to: {}",
                        *pulse_constant_in_kwh
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::SetPassword { password } => {
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_password(password)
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
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_auto_scroll_time(auto_scroll_time_in_seconds)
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
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_backlight_time(backlight_time_in_minutes)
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
            with_authorization(client, |client| {
                Box::pin(async move {
                    client
                        .set_pulse_energy_type(*pulse_energy_type)
                        .await
                        .with_context(|| "Cannot set pulse energy type")?;
                    Ok(format!(
                        "Pulse energy type successfully changed to: {}",
                        *pulse_energy_type
                    ))
                })
            })
            .await?;
        }
        commandline::Commands::ResetHistoricalData => {
            with_authorization(client, |client| {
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
    fn rtu_delay_uses_shared_minimum() {
        let minimum = Duration::from_micros(2_006);
        assert_eq!(
            check_rtu_delay(Duration::ZERO, &proto::BaudRate::B19200).unwrap(),
            minimum
        );
        assert_eq!(
            check_rtu_delay(minimum, &proto::BaudRate::B19200).unwrap(),
            minimum
        );
        assert_eq!(
            check_rtu_delay(Duration::from_millis(5), &proto::BaudRate::B19200).unwrap(),
            Duration::from_millis(5)
        );
    }
}
