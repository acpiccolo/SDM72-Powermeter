use anyhow::Result;
use log::{error, info, warn};
use sdm72_lib::tokio_async_safe_client::SafeClient;
use std::{future::Future, time::Duration};
use tokio::time::sleep;

use crate::{commandline, mqtt};

const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);

pub async fn run<F, Fut>(
    mut connect: F,
    output: commandline::DaemonOutput,
    interval: Duration,
    delay: Duration,
    no_json: bool,
) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<SafeClient>>,
{
    anyhow::ensure!(
        !interval.is_zero(),
        "Polling interval must be greater than zero"
    );
    let mqtt_publisher = match &output {
        commandline::DaemonOutput::Mqtt { mqtt_config } => {
            Some(mqtt::MqttPublisher::new(mqtt_config).await?)
        }
        commandline::DaemonOutput::Console => None,
    };

    let mut shutdown_signal = Box::pin(tokio::signal::ctrl_c());
    let mut client = None;
    let mut reconnect_delay = Duration::from_secs(1);
    info!("Daemon started.");

    loop {
        if client.is_none() {
            let connection = tokio::select! {
                result = connect() => Some(result),
                signal = &mut shutdown_signal => {
                    if let Err(error) = signal {
                        warn!("Failed to listen for shutdown signal: {error}");
                    }
                    None
                }
            };
            let Some(connection) = connection else {
                break;
            };

            match connection {
                Ok(connected) => {
                    info!("Connected to SDM72 meter.");
                    client = Some(connected);
                }
                Err(error) => {
                    error!("Cannot connect to SDM72 meter: {error}");
                    set_hardware_availability(&mqtt_publisher, "offline").await;
                    if wait_or_shutdown(reconnect_delay, &mut shutdown_signal).await {
                        break;
                    }
                    reconnect_delay = (reconnect_delay * 2).min(MAX_RECONNECT_DELAY);
                    continue;
                }
            }
        }

        let read_result = tokio::select! {
            result = client.as_mut().expect("client was connected").read_all(&delay) => Some(result),
            signal = &mut shutdown_signal => {
                if let Err(error) = signal {
                    warn!("Failed to listen for shutdown signal: {error}");
                }
                None
            }
        };
        let Some(read_result) = read_result else {
            break;
        };

        match read_result {
            Ok(values) => {
                reconnect_delay = Duration::from_secs(1);
                set_hardware_availability(&mqtt_publisher, "online").await;
                match &output {
                    commandline::DaemonOutput::Console => {
                        if no_json {
                            println!("{values}");
                        } else {
                            match serde_json::to_string_pretty(&values) {
                                Ok(json) => println!("{json}"),
                                Err(error) => error!("Failed to serialize values to JSON: {error}"),
                            }
                        }
                    }
                    commandline::DaemonOutput::Mqtt { .. } => {
                        if let Some(publisher) = &mqtt_publisher {
                            if let Err(error) = publisher.publish_values(&values).await {
                                error!("Failed to publish values to MQTT: {error}");
                            }
                        }
                    }
                }
                if wait_or_shutdown(interval, &mut shutdown_signal).await {
                    break;
                }
            }
            Err(error) => {
                error!("Error reading values from device: {error}");
                client = None;
                set_hardware_availability(&mqtt_publisher, "offline").await;
                if wait_or_shutdown(reconnect_delay, &mut shutdown_signal).await {
                    break;
                }
                reconnect_delay = (reconnect_delay * 2).min(MAX_RECONNECT_DELAY);
            }
        }
    }

    if let Some(publisher) = &mqtt_publisher {
        if let Err(error) = publisher.shutdown().await {
            warn!("Failed to shut down MQTT connection cleanly: {error}");
        }
    }

    info!("Daemon stopped cleanly.");
    Ok(())
}

async fn set_hardware_availability(publisher: &Option<mqtt::MqttPublisher>, status: &str) {
    if let Some(publisher) = publisher {
        if let Err(error) = publisher.publish_hardware_availability(status).await {
            error!("Failed to publish hardware availability: {error}");
        }
    }
}

async fn wait_or_shutdown(
    duration: Duration,
    shutdown_signal: &mut (impl Future<Output = std::io::Result<()>> + Unpin),
) -> bool {
    tokio::select! {
        _ = sleep(duration) => false,
        signal = shutdown_signal => {
            if let Err(error) = signal {
                warn!("Failed to listen for shutdown signal: {error}");
            }
            true
        }
    }
}
