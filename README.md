[![CI](https://github.com/acpiccolo/SDM72-Powermeter/actions/workflows/check.yml/badge.svg)](https://github.com/acpiccolo/SDM72-Powermeter/actions/workflows/check.yml)
[![dependency status](https://deps.rs/repo/github/acpiccolo/SDM72-Powermeter/status.svg)](https://deps.rs/repo/github/acpiccolo/SDM72-Powermeter)
[![CI](https://img.shields.io/badge/License-MIT-blue.svg)](https://github.com/acpiccolo/SDM72-Powermeter/blob/main/LICENSE-MIT)
[![CI](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](https://github.com/acpiccolo/SDM72-Powermeter/blob/main/LICENSE-APACHE)
[![CI](https://img.shields.io/badge/Conventional%20Commits-1.0.0-yellow.svg)](https://conventionalcommits.org)

# SDM72 Modbus Library and Tool

This repository contains a Rust library and a command-line tool for interacting with Eastron SDM72 series energy meters via the Modbus protocol.

## Table of Contents
- [Hardware Requirements](#hardware-requirements)
- [Technical Documentation](#technical-documentation)
- [Technical Specifications](#technical-specifications)
- [Installation & Compilation](#installation--compilation)
- [Configuration](#configuration)
- [Command-Line Usage](#command-line-usage)
- [Operating-System Service](#operating-system-service)
- [Library Usage](#library-usage)
- [Cargo Features](#cargo-features)
- [License](#license)

## Hardware Requirements
To use this tool, you need:
- An **Eastron SDM72 series energy meter**.
- A **USB-to-RS485 converter** (for RTU mode) or a **Modbus TCP gateway**.

## Technical Documentation
For more detailed information, please refer to the official datasheets available in the [`docs/`](./docs/) directory:
- [`eastron_sdm72dmv2.pdf`](./docs/eastron_sdm72dmv2.pdf)

## Technical Specifications
| Feature | Details |
|---|---|
| **Nominal Voltage** | 230/400V AC (3~) |
| **Operational Voltage** | 80%~120% of nominal voltage |
| **Current Measurement** | Up to 100A direct connection |
| **Communication Protocol** | Modbus RTU/TCP |
| **Baud Rates** | 2400, 4800, 9600, 19200, 38400 |
| **Data Format** | N, 8, 1 (No parity, 8 data bits, 1 stop bit) |

## Installation & Compilation

### Prerequisites
Ensure you have the following dependencies installed before proceeding:
- **Rust and Cargo**: Install via [rustup](https://rustup.rs/)
- **Git**: To clone the repository

### Building from Source
1. **Clone the repository**:
   ```sh
   git clone https://github.com/acpiccolo/SDM72-Powermeter.git
   cd SDM72-Powermeter
   ```
2. **Compile the project**:
   ```sh
   cargo build --release
   ```
   The compiled binary will be available at:
   ```sh
   target/release/sdm72
   ```
3. **(Optional) Install the binary system-wide**:
   ```sh
   cargo install --path .
   ```
   This installs `sdm72` to `$HOME/.cargo/bin`, making it accessible from anywhere.

## Configuration

Runtime settings live in the tracked [`config.yml`](./config.yml). Select another
file with `--config <PATH>` or `-c <PATH>`. CLI options override values in the
file. Invalid configuration is reported as an error. TLS uses Rustls, and the
daemon keeps running if the broker is unavailable and reconnects automatically.

### config.yml Reference

The file contains four top-level sections:

| Section | Keys | Defaults |
|---|---|---|
| `connection` | `mode`, `timeout`, `delay`, `tcp.address`, `tcp.slave`, `serial.device`, `serial.address`, `serial.baud_rate`, `serial.parity_and_stop_bit` | `mode: serial`, `timeout: 3s`, `delay: 100ms`, `tcp.address: 127.0.0.1:502`, `tcp.slave: 1`, `/dev/ttyUSB0` (Linux) or `COM1` (Windows), `serial.address: 1`, `serial.baud_rate: 9600`, `serial.parity_and_stop_bit: no_parity_one_stop_bit` |
| `daemon` | `poll_interval` | `5s` (valid range: `1s..=24h`) |
| `output` | `mode`, `format` | `mode: console`, `format: json` |
| `mqtt` | `host`, `port`, `tls`, `username`, `password`, `topic`, `client_id`, `qos`, `keep_alive`, `allow_daemon_control` | `localhost`, `1883`, `false`, none, `sdm72`, `sdm72-meter`, `0`, `30s`, `false` |

Duration values use human-readable units such as `3s`, `100ms`, or `5m`.
`allow_control` must remain `false` because SDM72 device-setting commands are
not supported over MQTT.

### Environment Overrides

MQTT settings can be overridden with `MQTT_HOST`, `MQTT_PORT`, `MQTT_TLS`,
`MQTT_USERNAME`, `MQTT_PASSWORD`, `MQTT_TOPIC`, `MQTT_CLIENT_ID`, `MQTT_QOS`,
`MQTT_KEEP_ALIVE`, `MQTT_KEEP_ALIVE_SECS`, and `MQTT_ALLOW_DAEMON_CONTROL`.
`MQTT_KEEP_ALIVE_SECS` remains a backward-compatible seconds-only override.
Services use the saved config file and do not inherit the environment of the
shell that installed them.

## Command-Line Usage

The tool loads `config.yml` from the current directory by default. Select a
transport with `serial` or `tcp`; omitted connection values come from the
configuration file. Running `sdm72` without a connection subcommand starts the
daemon using the configured connection, output mode, and format. To list all
available commands and their options, run `sdm72 --help`.

### Connection Methods
For **RTU Modbus (RS485) connected** devices:
```sh
sdm72 serial --device /dev/ttyUSB0 --address 1 --baud-rate 9600 read-all
```
For **TCP Modbus connected** devices:
```sh
sdm72 tcp --address 192.168.0.222:502 --slave 1 read-all
```
Connection overrides include `--device`, `--address`, `--baud-rate`,
`--parity-and-stop-bit` for serial, and `--address`/`--slave` for TCP. Global
options include `--timeout`, `--delay`, and `--no-json`.

### Available Commands
- `read-all`: Read all meter values.
- `read-all-settings`: Read all configuration settings.
- `password <PASSWORD>`: Set the meter authorization password.
- `set-wiring-type <TYPE>`: Set the wiring type (`1p2w` or `3p4w`).
- `set-parity-and-stop-bit <VALUE>`: Set parity and stop bits.
- `set-baud-rate <RATE>`: Set the serial baud rate.
- `set-address <ADDRESS>`: Set the Modbus address.
- `set-pulse-constant <VALUE>`: Set the pulse constant.
- `set-password <PASSWORD>`: Change the authorization password.
- `set-auto-scroll-time <SECONDS>`: Set the display auto-scroll time.
- `set-backlight-time <MINUTES>`: Set the display backlight time.
- `set-pulse-energy-type <TYPE>`: Set the pulse energy type.
- `reset-historical-data`: Reset historical energy data.
- `daemon`: Run the polling daemon (see below).
- `scan`: Probe the bus or TCP endpoint for a meter.

### Scanning

The scan command probes the configured serial bus or TCP endpoint, beginning
with its configured Modbus address and then checking addresses through 247.
Confirm that only one meter is connected, or use `--force` to skip the prompt:

```sh
sdm72 serial scan --max-address 247
sdm72 tcp --address 192.168.0.222:502 scan --force
```

### Daemon Mode and MQTT

Daemon mode defaults to the `output` and `daemon` settings in `config.yml`.
Override the polling interval with `--poll-interval 10s`; select console or MQTT
with `--output-mode console|mqtt`. Use `--format json|individual` to choose
structured JSON output or individual values/topics. `--no-json` selects
individual output for console mode.

```sh
sdm72 serial daemon --poll-interval 10s --output-mode console
sdm72 serial daemon --output-mode mqtt
```

If communication is lost, the daemon reconnects with exponential backoff capped
at 30 seconds.

#### MQTT Topic Contract

The daemon uses the shared MQTT topics:

- `<topic>/daemon_state`: daemon status `online`/`offline`, retained at QoS 1;
  `offline` is also the MQTT Last Will.
- `<topic>/device_state`: device status `online`/`offline`/`unknown`,
  retained at QoS 1.
- `<topic>/daemon_config/poll_interval_secs`: current effective poll interval
  in seconds, retained at QoS 1.
- `<topic>/telemetry`: retained JSON envelope when `format: json` is selected.
- `<topic>/telemetry/<field>`: individual measurement when `format: individual`
  is selected; individual values are not retained.
- `<topic>/command/daemon/`: daemon controls when `allow_daemon_control` is
  enabled.
- `<topic>/command/result`: JSON command result.

The JSON envelope uses the shared `TelemetryEnvelope<T>` type and contains
device-specific readings in `values`:

```json
{
  "device": "sdm72",
  "timestamp_unix_ms": 1730000000000,
  "values": {}
}
```

The public library exposes `Sdm72Snapshot` for the device-specific `values`
payload and `Sdm72TelemetryEnvelope` for deserializing the complete MQTT
envelope.

#### Device-Specific MQTT Behavior

SDM72 is read-only. Device-setting commands are not supported over MQTT and
`allow_control` must remain `false`; only shared daemon controls are available.
The `values` object contains the meter readings.

#### Daemon Control Commands

Daemon control is opt-in with `allow_daemon_control: true` (default: `false`).
When enabled, the daemon subscribes to `<topic>/command/daemon/#`:

- `<topic>/command/daemon/poll_interval_secs/set`: plain integer seconds or
  JSON `{"seconds": 30, "request_id": "poll-1"}`; valid values are 1 second
  through 24 hours.
- `<topic>/command/daemon/read_now`: an empty payload or JSON object such as
  `{"request_id": "read-1"}` requests an immediate read.

Results are published to `<topic>/command/result`; read requests receive
`accepted`, while interval changes receive `applied`. Retained command
messages are ignored. Restrict broker access with authentication and ACLs.

## Operating-System Service

The shared service manager supports `service install`, `uninstall`, `start`,
`stop`, `status`, and `list`. For example:

```sh
sdm72 --config /etc/sdm72/config.yml service install --run-as sdm72
sdm72 service status
```

Service scope defaults to `system`; system-wide installation requires an
explicit non-root account with `--run-as`. Use `--scope user` for a user
service. Installing a service uses the selected configuration file and its
directory as the service working directory. `service status` without `--name`
lists matching instances.

## Library Usage

The `sdm72_lib` crate provides two main ways to interact with the SDM72 energy meters:

1.  **High-Level, Safe Clients**: Stateful, thread-safe clients that are easy to share and use in concurrent applications. This is the recommended approach for most users. See `tokio_sync_safe_client::SafeClient` (blocking) and `tokio_async_safe_client::SafeClient` (`async`).

2.  **Low-Level, Stateless Functions**: A set of stateless functions that directly map to the device's Modbus commands. This API offers maximum flexibility but requires manual management of the Modbus context. See the `tokio_sync` and `tokio_async` modules.

### Quick Start: Synchronous Client

Here's a quick example of how to use the synchronous `SafeClient` to read all values over a TCP connection.

#### Dependencies

First, add the required dependencies to your project:
```sh
cargo add SDM72@0.2 --no-default-features --features "tokio-tcp-sync,safe-client-sync,serde"
cargo add tokio-modbus@0.16
cargo add tokio@1 --features full
```

#### Example Usage

```rust
use sdm72_lib::{
    protocol::Address,
    tokio_sync_safe_client::SafeClient,
};
use tokio_modbus::client::sync::tcp;
use tokio_modbus::Slave;
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Connect to the device and create a stateful, safe client
    let socket_addr = "192.168.1.100:502".parse()?;
    let ctx = tcp::connect_slave(socket_addr, Slave(*Address::default()))?;
    let mut client = SafeClient::new(ctx);

    // Use the client to interact with the device
    let values = client.read_all(&Duration::from_millis(100))?;

    println!("Successfully read values: {:#?}", values);

    Ok(())
}
```

### Quick Start: Asynchronous Client

```rust
use sdm72_lib::{
    protocol::Address,
    tokio_async_safe_client::SafeClient,
};
use tokio_modbus::client::tcp;
use tokio_modbus::Slave;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let socket_addr = "192.168.1.100:502".parse()?;
    let ctx = tcp::connect_slave(socket_addr, Slave(*Address::default())).await?;
    let mut client = SafeClient::new(ctx);

    let values = client.read_all(&Duration::from_millis(100)).await?;
    println!("Successfully read values: {:#?}", values);

    Ok(())
}
```

## Cargo Features

This crate uses a feature-based system to minimize dependencies. When using it as a library, you should disable default features and select only the components you need.

- **`default`**: Enables `bin-dependencies`, intended for compiling the `sdm72` command-line tool.

### Client Features
- **`tokio-rtu-sync`**: Synchronous (blocking) RTU client.
- **`tokio-tcp-sync`**: Synchronous (blocking) TCP client.
- **`tokio-rtu`**: Asynchronous (non-blocking) RTU client.
- **`tokio-tcp`**: Asynchronous (non-blocking) TCP client.

### High-Level Wrappers
- **`safe-client-sync`**: A thread-safe, stateful wrapper for synchronous clients.
- **`safe-client-async`**: A thread-safe, stateful wrapper for asynchronous clients.

### Utility Features
- **`serde`**: Implements `serde::Serialize` and `serde::Deserialize` for protocol structs.
- **`telemetry`**: Exposes the public `telemetry` module with MQTT payload types without daemon dependencies.
- **`bin-dependencies`**: All features required to build the `sdm72` binary.

## License
Licensed under either of

 * Apache License, Version 2.0, ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
