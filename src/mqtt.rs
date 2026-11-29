use anyhow::{bail, Context, Result};
use rumqttc::{
    AsyncClient, Broker, Event, EventLoop, Incoming, LastWill, MqttOptions, PublishOptions, QoS,
};
use serde::Deserialize;
use std::{
    str::FromStr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DEVICE_NAME: &str = "sdm72";

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct MqttConfig {
    #[serde(default = "default_host")]
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default)]
    tls: bool,
    username: Option<String>,
    password: Option<String>,
    #[serde(default = "default_topic")]
    topic: String,
    #[serde(default = "default_client_id")]
    client_id: String,
    #[serde(default)]
    qos: u8,
    #[serde(default = "default_keep_alive_secs")]
    keep_alive_secs: u16,
}

fn default_host() -> String {
    "localhost".to_string()
}

const fn default_port() -> u16 {
    1883
}

fn default_topic() -> String {
    "sdm72".to_string()
}

fn default_client_id() -> String {
    "sdm72-meter".to_string()
}

const fn default_keep_alive_secs() -> u16 {
    30
}

impl MqttConfig {
    pub const DEFAULT_CONFIG_FILE: &str = "mqtt.yaml";

    pub async fn load(config_file_path: &str) -> Result<Self> {
        log::debug!("Loading config file from {config_file_path:?}");
        let contents = tokio::fs::read_to_string(config_file_path)
            .await
            .with_context(|| format!("Cannot open MQTT config file {config_file_path:?}"))?;
        let mut config: Self = yaml_serde::from_str(&contents)
            .with_context(|| format!("Cannot read MQTT config from file: {config_file_path:?}"))?;

        config.set_env_overrides()?;
        if config.host.trim().is_empty() {
            bail!("MQTT host must not be empty");
        }
        if config.port == 0 {
            bail!("MQTT port must be greater than zero");
        }
        if config.topic.trim().is_empty()
            || config.topic.contains('+')
            || config.topic.contains('#')
        {
            bail!("MQTT topic must be non-empty and cannot contain wildcards");
        }
        if config.client_id.trim().is_empty() {
            bail!("MQTT client_id must not be empty");
        }
        if config.keep_alive_secs == 0 {
            bail!("MQTT_KEEP_ALIVE_SECS must be greater than zero");
        }
        if config.username.is_none() && config.password.is_some() {
            bail!("MQTT password requires a username");
        }
        if config.qos > 2 {
            bail!("MQTT QoS must be 0, 1, or 2");
        }
        Ok(config)
    }

    fn set_env_overrides(&mut self) -> Result<()> {
        if let Some(value) = env_value("MQTT_HOST")? {
            self.host = value;
        }
        if let Some(value) = env_value("MQTT_PORT")? {
            self.port = value;
        }
        if let Some(value) = env_value("MQTT_TLS")? {
            self.tls = value;
        }
        if let Some(value) = env_value("MQTT_USERNAME")? {
            self.username = Some(value);
        }
        if let Some(value) = env_value("MQTT_PASSWORD")? {
            self.password = Some(value);
        }
        if let Some(value) = env_value("MQTT_TOPIC")? {
            self.topic = value;
        }
        if let Some(value) = env_value("MQTT_CLIENT_ID")? {
            self.client_id = value;
        }
        if let Some(value) = env_value("MQTT_QOS")? {
            self.qos = value;
        }
        if let Some(value) = env_value("MQTT_KEEP_ALIVE_SECS")? {
            self.keep_alive_secs = value;
        }
        Ok(())
    }

    fn mqtt_options(&self) -> MqttOptions {
        let mut options = MqttOptions::new(&self.client_id, Broker::tcp(&self.host, self.port));
        options.set_keep_alive(self.keep_alive_secs);
        if self.username.is_some() || self.password.is_some() {
            options.set_credentials(
                self.username.clone().unwrap_or_default(),
                self.password.clone().unwrap_or_default(),
            );
        }
        if self.tls {
            options.set_transport(rumqttc::Transport::tls_with_default_config());
        }
        options.set_last_will(LastWill::new(
            format!("{}/availability", self.topic),
            "offline",
            QoS::AtLeastOnce,
            true,
        ));
        options
    }

    fn qos(&self) -> QoS {
        match self.qos {
            0 => QoS::AtMostOnce,
            1 => QoS::AtLeastOnce,
            2 => QoS::ExactlyOnce,
            _ => unreachable!("QoS is validated while loading configuration"),
        }
    }
}

fn env_value<T: FromStr>(name: &str) -> Result<Option<T>>
where
    T::Err: std::fmt::Display,
{
    match std::env::var(name) {
        Ok(value) => {
            let parsed = value
                .parse()
                .map_err(|error| anyhow::anyhow!("Invalid value for {name}: {error}"))?;
            Ok(Some(parsed))
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Cannot read {name}")),
    }
}

pub struct MqttPublisher {
    client: AsyncClient,
    topic: String,
    qos: QoS,
}

impl MqttPublisher {
    pub async fn new(config_file: &str) -> Result<Self> {
        let config = MqttConfig::load(config_file).await?;
        let topic = config.topic.clone();
        let (client, event_loop) = AsyncClient::builder(config.mqtt_options())
            .capacity(10)
            .build();
        spawn_event_loop(client.clone(), event_loop, topic.clone());

        Ok(Self {
            client,
            topic,
            qos: config.qos(),
        })
    }

    pub async fn shutdown(&self) -> Result<()> {
        self.client
            .publish(
                format!("{}/availability", self.topic),
                "offline",
                PublishOptions::new(QoS::AtLeastOnce).retained(),
            )
            .await
            .context("Cannot publish daemon availability")?;
        self.client
            .disconnect()
            .await
            .context("Cannot disconnect from MQTT broker")
    }

    pub async fn publish_hardware_availability(&self, status: &str) -> Result<()> {
        self.client
            .publish(
                format!("{}/device/availability", self.topic),
                status,
                PublishOptions::new(QoS::AtLeastOnce).retained(),
            )
            .await
            .context("Cannot publish hardware availability")
    }

    pub async fn publish_values(&self, values: &sdm72_lib::tokio_common::AllValues) -> Result<()> {
        let payload = state_payload(DEVICE_NAME, serde_json::to_value(values)?)?;
        self.client
            .publish(
                format!("{}/state", self.topic),
                payload,
                PublishOptions::new(self.qos).retained(),
            )
            .await
            .context("Cannot publish SDM72 state")
    }
}

fn state_payload(device: &str, values: serde_json::Value) -> Result<String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("System clock is before the Unix epoch")?
        .as_millis() as u64;
    Ok(serde_json::json!({
        "schema_version": 1,
        "device": device,
        "timestamp_unix_ms": timestamp,
        "values": values,
    })
    .to_string())
}

fn spawn_event_loop(client: AsyncClient, mut event_loop: EventLoop, topic: String) {
    tokio::spawn(async move {
        loop {
            match event_loop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    log::info!("Connected to MQTT broker");
                    if let Err(error) = client
                        .publish(
                            format!("{topic}/availability"),
                            "online",
                            PublishOptions::new(QoS::AtLeastOnce).retained(),
                        )
                        .await
                    {
                        log::error!("Failed to publish MQTT availability: {error}");
                    }
                    if let Err(error) = client
                        .publish(
                            format!("{topic}/device/availability"),
                            "unknown",
                            PublishOptions::new(QoS::AtLeastOnce).retained(),
                        )
                        .await
                    {
                        log::error!("Failed to initialize hardware availability: {error}");
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    log::warn!("MQTT connection error: {error}; retrying");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mqtt_config_uses_shared_defaults() {
        let config: MqttConfig = yaml_serde::from_str("").unwrap();
        assert_eq!(config.host, "localhost");
        assert_eq!(config.port, 1883);
        assert!(!config.tls);
        assert_eq!(config.topic, "sdm72");
        assert_eq!(config.client_id, "sdm72-meter");
        assert_eq!(config.qos, 0);
        assert_eq!(config.keep_alive_secs, 30);
    }

    #[test]
    fn shared_state_envelope_contains_device_values_and_timestamp() {
        let payload = state_payload("sdm72", serde_json::json!({"total_power": 42.0})).unwrap();
        let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["device"], "sdm72");
        assert!(value["timestamp_unix_ms"].is_u64());
        assert_eq!(value["values"]["total_power"], 42.0);
    }
}
