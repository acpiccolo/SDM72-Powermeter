use crate::config::DEFAULT_CONFIG_FILE;
use clap::{Parser, Subcommand, ValueEnum};
use clap_verbosity_flag::{InfoLevel, Verbosity};
pub use device_daemon_core::service_cli::ServiceAction;
pub use device_daemon_core::OutputMode;
pub use device_daemon_core::{duration::parse_duration, OutputFormat};
use sdm72_lib::protocol as proto;
use std::{fmt, ops::Deref, time::Duration};

pub fn parse_address(s: &str) -> Result<proto::Address, String> {
    proto::Address::try_from(clap_num::maybe_hex::<u8>(s)?).map_err(|e| format!("{e}"))
}

pub fn parse_password(s: &str) -> Result<proto::Password, String> {
    proto::Password::try_from(s.parse::<u16>().map_err(|e| format!("{e}"))?)
        .map_err(|e| format!("{e}"))
}

pub fn parse_baud_rate(s: &str) -> Result<proto::BaudRate, String> {
    proto::BaudRate::try_from(s.parse::<u16>().map_err(|e| format!("{e}"))?)
        .map_err(|e| format!("{e}"))
}

pub fn parse_auto_scroll_time(s: &str) -> Result<proto::AutoScrollTime, String> {
    proto::AutoScrollTime::try_from(s.parse::<u8>().map_err(|e| format!("{e}"))?)
        .map_err(|e| format!("{e}"))
}

pub fn parse_backlight_time(s: &str) -> Result<proto::BacklightTime, String> {
    proto::BacklightTime::try_from(s.parse::<u8>().map_err(|e| format!("{e}"))?)
        .map_err(|e| format!("{e}"))
}

#[derive(Subcommand, Debug, Clone, PartialEq)]
pub enum Connection {
    /// Connect via Modbus/TCP
    Tcp {
        /// TCP address (e.g. 192.168.0.222:502); defaults to config.yml.
        #[arg(short, long)]
        address: Option<String>,

        /// Modbus slave address from 1 to 247; defaults to config.yml.
        #[arg(short, long, value_parser = parse_address)]
        slave: Option<proto::Address>,

        #[command(subcommand)]
        command: Option<Commands>,
    },
    /// Connect via Modbus RTU over a serial port.
    Serial {
        /// Serial device; defaults to config.yml.
        #[arg(short, long)]
        device: Option<String>,

        /// Baud rate; defaults to config.yml.
        #[arg(long, value_parser = parse_baud_rate)]
        baud_rate: Option<proto::BaudRate>,

        /// RS485 address from 1 to 247; defaults to config.yml.
        #[arg(long, value_parser = parse_address)]
        address: Option<proto::Address>,

        /// Parity and stop bits of the Modbus RTU protocol for the RS485 serial port.
        #[arg(long)]
        parity_and_stop_bit: Option<ParityAndStopBit>,

        #[command(subcommand)]
        command: Option<Commands>,
    },
    /// Manage an operating-system service for this configuration.
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WiringType(proto::SystemType);
impl clap::ValueEnum for WiringType {
    fn value_variants<'a>() -> &'a [Self] {
        &[
            WiringType(proto::SystemType::Type1P2W),
            WiringType(proto::SystemType::Type3P4W),
        ]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self.0 {
            proto::SystemType::Type1P2W => {
                Some(clap::builder::PossibleValue::new("1p2w").help("1 phase with 2 wire"))
            }
            proto::SystemType::Type3P4W => {
                Some(clap::builder::PossibleValue::new("3p4w").help("3 phase with 4 wire"))
            }
        }
    }
}
impl Deref for WiringType {
    type Target = proto::SystemType;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParityAndStopBit(proto::ParityAndStopBit);
impl clap::ValueEnum for ParityAndStopBit {
    fn value_variants<'a>() -> &'a [Self] {
        &[
            ParityAndStopBit(proto::ParityAndStopBit::NoParityOneStopBit),
            ParityAndStopBit(proto::ParityAndStopBit::EvenParityOneStopBit),
            ParityAndStopBit(proto::ParityAndStopBit::OddParityOneStopBit),
            ParityAndStopBit(proto::ParityAndStopBit::NoParityTwoStopBits),
        ]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self.0 {
            proto::ParityAndStopBit::NoParityOneStopBit => {
                Some(clap::builder::PossibleValue::new("np1b").help("no parity, one stop bit"))
            }
            proto::ParityAndStopBit::EvenParityOneStopBit => {
                Some(clap::builder::PossibleValue::new("ep1b").help("even parity, one stop bit"))
            }
            proto::ParityAndStopBit::OddParityOneStopBit => {
                Some(clap::builder::PossibleValue::new("op1b").help("odd parity, one stop bit"))
            }
            proto::ParityAndStopBit::NoParityTwoStopBits => {
                Some(clap::builder::PossibleValue::new("np2b").help("no parity, two stop bits"))
            }
        }
    }
}
impl Deref for ParityAndStopBit {
    type Target = proto::ParityAndStopBit;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl fmt::Display for ParityAndStopBit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            self.to_possible_value()
                .map(|val| val.get_name().to_string())
                .unwrap_or_default()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PulseConstant(proto::PulseConstant);
impl clap::ValueEnum for PulseConstant {
    fn value_variants<'a>() -> &'a [Self] {
        &[
            PulseConstant(proto::PulseConstant::PC1000),
            PulseConstant(proto::PulseConstant::PC100),
            PulseConstant(proto::PulseConstant::PC10),
            PulseConstant(proto::PulseConstant::PC1),
        ]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self.0 {
            proto::PulseConstant::PC1000 => {
                Some(clap::builder::PossibleValue::new("1000").help("1000 imp/kWh"))
            }
            proto::PulseConstant::PC100 => {
                Some(clap::builder::PossibleValue::new("100").help("100 imp/kWh"))
            }
            proto::PulseConstant::PC10 => {
                Some(clap::builder::PossibleValue::new("10").help("10 imp/kWh"))
            }
            proto::PulseConstant::PC1 => {
                Some(clap::builder::PossibleValue::new("1").help("1 imp/kWh"))
            }
        }
    }
}
impl Deref for PulseConstant {
    type Target = proto::PulseConstant;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PulseEnergyType(proto::PulseEnergyType);
impl clap::ValueEnum for PulseEnergyType {
    fn value_variants<'a>() -> &'a [Self] {
        &[
            PulseEnergyType(proto::PulseEnergyType::ImportActiveEnergy),
            PulseEnergyType(proto::PulseEnergyType::TotalActiveEnergy),
            PulseEnergyType(proto::PulseEnergyType::ExportActiveEnergy),
        ]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self.0 {
            proto::PulseEnergyType::ImportActiveEnergy => {
                Some(clap::builder::PossibleValue::new("import"))
            }
            proto::PulseEnergyType::TotalActiveEnergy => {
                Some(clap::builder::PossibleValue::new("total"))
            }
            proto::PulseEnergyType::ExportActiveEnergy => {
                Some(clap::builder::PossibleValue::new("export"))
            }
        }
    }
}
impl Deref for PulseEnergyType {
    type Target = proto::PulseEnergyType;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Subcommand, Debug, Clone, PartialEq)]
pub enum Commands {
    /// Daemon mode to read all values of the measured and calculated electrical quantities
    Daemon {
        /// Interval for repeated polling of the values
        #[arg(value_parser = parse_duration, short, long)]
        poll_interval: Option<Duration>,
        /// Output as a JSON document or as individual values/topics.
        #[arg(long, value_enum)]
        format: Option<OutputFormat>,
        /// Console or MQTT output; defaults to config.yml.
        #[arg(long, value_enum)]
        output_mode: Option<OutputMode>,
    },

    /// Scan the configured serial bus or TCP endpoint for the meter.
    Scan {
        /// Highest Modbus address to scan.
        #[arg(long, default_value_t = proto::Address::MAX)]
        max_address: u8,
        /// Skip the confirmation prompt.
        #[arg(short, long)]
        force: bool,
    },

    /// Read all values of the measured and calculated electrical quantities
    ReadAll,

    /// Read all settings
    ReadAllSettings,

    /// Password to obtain authorization to change the settings
    Password {
        #[arg(value_parser = parse_password)]
        password: proto::Password,
    },

    /// Set the parity and stop bit
    SetParityAndStopBit {
        parity_and_stop_bit: ParityAndStopBit,
    },

    /// Set the baud rate
    SetBaudRate {
        /// The new baud rate any value of 1200, 2400, 4800, 9600, 19200
        #[arg(value_parser = parse_baud_rate)]
        baud_rate: proto::BaudRate,
    },

    /// Set the RS485 address
    SetAddress {
        /// The RS485 address can be from 1 to 247
        #[arg(value_parser = parse_address)]
        address: proto::Address,
    },

    /// Set the wiring type
    SetWiringType { wiring_type: WiringType },

    /// Pulse constant for the pulse output
    SetPulseConstant {
        /// The pulse is specified in impulses per kilo watt hour
        pulse_constant_in_kwh: PulseConstant,
    },

    /// Set password to change the settings
    SetPassword {
        /// The password must be in the range from 0 to 9999
        #[arg(value_parser = parse_password)]
        password: proto::Password,
    },

    /// Automatic display scroll time
    SetAutoScrollTime {
        /// The time is specified in seconds and must be in the range from 0 to 60
        #[arg(value_parser = parse_auto_scroll_time)]
        auto_scroll_time_in_seconds: proto::AutoScrollTime,
    },

    /// Back light time of the display
    SetBacklightTime {
        /// The time is specified in minutes and must be in the range from 0 to 121, 0 means always on and 121 means always off
        #[arg(value_parser = parse_backlight_time)]
        backlight_time_in_minutes: proto::BacklightTime,
    },

    /// Pulse energy type for the pulse output
    SetPulseEnergyType {
        /// This is the value that the pulse output returns
        pulse_energy_type: PulseEnergyType,
    },

    /// Reset the historical saved data
    ResetHistoricalData,
}

const fn about_text() -> &'static str {
    "SDM72 powermeter for the command line tool"
}

#[derive(Parser, Debug)]
#[command(version, about=about_text(), long_about = None)]
pub struct Args {
    /// Path to the combined YAML configuration file.
    #[arg(short, long, global = true, default_value = DEFAULT_CONFIG_FILE)]
    pub config: std::path::PathBuf,

    #[command(flatten)]
    pub verbose: Verbosity<InfoLevel>,

    /// Print console output as text; this does not change the MQTT output format
    #[arg(long, default_value = "false", global = true)]
    pub no_json: bool,

    /// Connection type and operation overrides; omitted values use config.yml.
    #[command(subcommand)]
    pub connection: Option<Connection>,

    /// Modbus Input/Output operations timeout
    #[arg(value_parser = parse_duration, long, global = true)]
    pub timeout: Option<Duration>,

    // According to Modbus specification:
    // Wait at least 3.5 char between frames
    // However, some USB - RS485 dongles requires at least 10ms to switch between TX and RX, so use a save delay between frames
    /// Delay between multiple modbus commands
    #[arg(value_parser = parse_duration, long, global = true)]
    pub delay: Option<Duration>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use device_daemon_core::service::{
        ServiceAction as CoreServiceAction, ServiceScope as CoreServiceScope,
    };
    use device_daemon_core::service_cli::{ServiceOptions, ServiceScope};

    #[test]
    fn service_status_defaults_to_system_scope_without_a_name() {
        let args = Args::try_parse_from(["sdm72", "service", "status"]).unwrap();
        let Some(Connection::Service {
            action: ServiceAction::Status(options),
        }) = args.connection
        else {
            panic!("expected service status command");
        };
        assert_eq!(options.scope, ServiceScope::System);
        assert_eq!(options.name, None);
    }

    #[test]
    fn service_actions_and_scopes_map_to_core_types() {
        let options = ServiceOptions {
            name: Some("sdm72".to_owned()),
            scope: ServiceScope::User,
            run_as: None,
        };
        let cli_action = ServiceAction::Install(options.clone());
        let (action, mapped_options) = cli_action.as_core_parts();
        assert_eq!(action, CoreServiceAction::Install);
        assert_eq!(mapped_options, &options);
        assert_eq!(ServiceScope::User.into_core_scope(), CoreServiceScope::User);
        assert_eq!(
            ServiceScope::System.into_core_scope(),
            CoreServiceScope::System
        );
    }
}
