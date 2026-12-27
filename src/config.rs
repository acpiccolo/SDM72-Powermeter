use anyhow::{bail, Context, Result};
use device_daemon_core::{duration::deserialize_duration, validate_poll_interval, MqttConfig};
pub use device_daemon_core::{OutputFormat, OutputMode};
use sdm72_lib::protocol as proto;
use serde::Deserialize;
use std::{path::Path, time::Duration};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub connection: ConnectionConfig,
    pub daemon: DaemonConfig,
    pub output: OutputConfig,
    pub mqtt: MqttConfig,
}

impl Config {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        log::info!("Loading configuration from {}", path.display());
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("Cannot read configuration file {}", path.display()))?;
        let mut config: Self = yaml_serde::from_str(&contents)
            .with_context(|| format!("Cannot parse configuration file {}", path.display()))?;
        config.mqtt.apply_env_overrides()?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        self.connection.validate()?;
        validate_poll_interval(self.daemon.poll_interval, "daemon.poll_interval")?;
        self.mqtt.validate()?;
        if self.mqtt.allow_control {
            bail!("MQTT device control is not supported for SDM72");
        }
        Ok(())
    }

    pub fn resolve_connection(
        &self,
        cli_connection: Option<crate::commandline::Connection>,
    ) -> Result<(ResolvedConnection, Option<crate::commandline::Commands>)> {
        use crate::commandline::Connection;

        match cli_connection {
            Some(Connection::Tcp {
                address,
                slave,
                command,
            }) => Ok((
                ResolvedConnection::Tcp {
                    address: parse_tcp_address(
                        address.as_deref().unwrap_or(&self.connection.tcp.address),
                    )?,
                    slave: slave.unwrap_or(proto::Address::try_from(self.connection.tcp.slave)?),
                },
                command,
            )),
            Some(Connection::Serial {
                device,
                baud_rate,
                address,
                parity_and_stop_bit,
                command,
            }) => Ok((
                ResolvedConnection::Serial {
                    device: device.unwrap_or_else(|| self.connection.serial.device.clone()),
                    baud_rate: baud_rate
                        .unwrap_or(proto::BaudRate::try_from(self.connection.serial.baud_rate)?),
                    address: address
                        .unwrap_or(proto::Address::try_from(self.connection.serial.address)?),
                    parity_and_stop_bit: parity_and_stop_bit
                        .map(|value| *value)
                        .unwrap_or_else(|| self.connection.serial.parity_and_stop_bit.into()),
                },
                command,
            )),
            Some(Connection::Service { .. }) => {
                bail!("Service commands do not open a Modbus connection")
            }
            None => {
                let connection = match self.connection.mode {
                    ConnectionMode::Tcp => ResolvedConnection::Tcp {
                        address: parse_tcp_address(&self.connection.tcp.address)?,
                        slave: proto::Address::try_from(self.connection.tcp.slave)?,
                    },
                    ConnectionMode::Serial => ResolvedConnection::Serial {
                        device: self.connection.serial.device.clone(),
                        baud_rate: proto::BaudRate::try_from(self.connection.serial.baud_rate)?,
                        address: proto::Address::try_from(self.connection.serial.address)?,
                        parity_and_stop_bit: self.connection.serial.parity_and_stop_bit.into(),
                    },
                };
                Ok((connection, None))
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConnectionConfig {
    pub mode: ConnectionMode,
    #[serde(deserialize_with = "deserialize_duration")]
    pub timeout: Duration,
    #[serde(deserialize_with = "deserialize_duration")]
    pub delay: Duration,
    pub tcp: TcpConfig,
    pub serial: SerialConfig,
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            mode: ConnectionMode::Serial,
            timeout: Duration::from_millis(200),
            delay: Duration::from_millis(50),
            tcp: TcpConfig::default(),
            serial: SerialConfig::default(),
        }
    }
}

impl ConnectionConfig {
    fn validate(&self) -> Result<()> {
        if self.timeout.is_zero() {
            bail!("connection.timeout must be greater than zero");
        }
        if self.tcp.address.trim().is_empty() {
            bail!("connection.tcp.address must not be empty");
        }
        validate_address(self.tcp.slave, "connection.tcp.slave")?;
        if self.serial.device.trim().is_empty() {
            bail!("connection.serial.device must not be empty");
        }
        if self.serial.baud_rate != 1200
            && self.serial.baud_rate != 2400
            && self.serial.baud_rate != 4800
            && self.serial.baud_rate != 9600
            && self.serial.baud_rate != 19200
        {
            bail!("connection.serial.baud_rate must be one of 1200, 2400, 4800, 9600, or 19200");
        }
        validate_address(self.serial.address, "connection.serial.address")
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMode {
    Tcp,
    #[default]
    Serial,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TcpConfig {
    pub address: String,
    pub slave: u8,
}

impl Default for TcpConfig {
    fn default() -> Self {
        Self {
            address: "127.0.0.1:502".to_owned(),
            slave: 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SerialConfig {
    pub device: String,
    pub address: u8,
    pub baud_rate: u16,
    pub parity_and_stop_bit: SerialParity,
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self {
            device: if cfg!(target_os = "windows") {
                "COM1".to_owned()
            } else {
                "/dev/ttyUSB0".to_owned()
            },
            address: 1,
            baud_rate: 9600,
            parity_and_stop_bit: SerialParity::NoParityOneStopBit,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SerialParity {
    #[default]
    NoParityOneStopBit,
    EvenParityOneStopBit,
    OddParityOneStopBit,
    NoParityTwoStopBits,
}

impl From<SerialParity> for proto::ParityAndStopBit {
    fn from(value: SerialParity) -> Self {
        match value {
            SerialParity::NoParityOneStopBit => Self::NoParityOneStopBit,
            SerialParity::EvenParityOneStopBit => Self::EvenParityOneStopBit,
            SerialParity::OddParityOneStopBit => Self::OddParityOneStopBit,
            SerialParity::NoParityTwoStopBits => Self::NoParityTwoStopBits,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonConfig {
    #[serde(deserialize_with = "deserialize_duration")]
    pub poll_interval: Duration,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputConfig {
    pub mode: OutputMode,
    pub format: OutputFormat,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            mode: OutputMode::Console,
            format: OutputFormat::Json,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ResolvedConnection {
    Tcp {
        address: std::net::SocketAddr,
        slave: proto::Address,
    },
    Serial {
        device: String,
        baud_rate: proto::BaudRate,
        address: proto::Address,
        parity_and_stop_bit: proto::ParityAndStopBit,
    },
}

impl ResolvedConnection {
    pub fn baud_rate(&self) -> Option<proto::BaudRate> {
        match self {
            Self::Tcp { .. } => None,
            Self::Serial { baud_rate, .. } => Some(*baud_rate),
        }
    }
}

fn parse_tcp_address(address: &str) -> Result<std::net::SocketAddr> {
    address
        .parse()
        .with_context(|| format!("Cannot parse TCP address '{address}'"))
}

fn validate_address(address: u8, name: &str) -> Result<()> {
    if (proto::Address::MIN..=proto::Address::MAX).contains(&address) {
        Ok(())
    } else {
        bail!(
            "{name} must be in range {}..={}, got {address}",
            proto::Address::MIN,
            proto::Address::MAX
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combined_configuration_and_defaults() {
        let config: Config = yaml_serde::from_str(
            r#"
connection:
  mode: tcp
  timeout: 500ms
  delay: 20ms
  tcp:
    address: 192.168.1.100:502
    slave: 4
daemon:
  poll_interval: 10s
output:
  mode: mqtt
  format: individual
mqtt:
  topic: meter/garage
  allow_daemon_control: true
"#,
        )
        .unwrap();
        assert_eq!(config.connection.mode, ConnectionMode::Tcp);
        assert_eq!(config.connection.timeout, Duration::from_millis(500));
        assert_eq!(config.daemon.poll_interval, Duration::from_secs(10));
        assert_eq!(config.output.mode, OutputMode::Mqtt);
        assert_eq!(config.output.format, OutputFormat::Individual);
        assert!(config.mqtt.allow_daemon_control);
        config.validate().unwrap();
        let (connection, command) = config.resolve_connection(None).unwrap();
        assert!(matches!(
            connection,
            ResolvedConnection::Tcp { slave, .. } if *slave == 4
        ));
        assert!(command.is_none());
    }

    #[test]
    fn applies_cli_transport_overrides() {
        let config = Config::default();
        let (connection, _) = config
            .resolve_connection(Some(crate::commandline::Connection::Serial {
                device: Some("/dev/ttyUSB1".to_owned()),
                baud_rate: Some(proto::BaudRate::B19200),
                address: Some(proto::Address::try_from(3).unwrap()),
                parity_and_stop_bit: None,
                command: None,
            }))
            .unwrap();
        assert!(matches!(
            connection,
            ResolvedConnection::Serial {
                device,
                baud_rate: proto::BaudRate::B19200,
                address,
                ..
            } if device == "/dev/ttyUSB1" && *address == 3
        ));
    }

    #[test]
    fn rejects_invalid_runtime_settings_and_control() {
        let mut config = Config::default();
        config.connection.serial.address = 248;
        assert!(config.validate().is_err());
        config.connection.serial.address = 1;
        config.daemon.poll_interval = Duration::ZERO;
        assert!(config.validate().is_err());
        config.daemon.poll_interval = Duration::from_secs(5);
        config.mqtt.allow_control = true;
        assert!(config.validate().is_err());
    }

    #[test]
    fn bundled_configuration_is_valid() {
        let config: Config = yaml_serde::from_str(include_str!("../config.yml")).unwrap();
        config.validate().unwrap();
        assert!(!config.mqtt.allow_control);
    }
}
