use anyhow::{bail, Context, Result};
use rumqttc::{
    AsyncClient, Broker, Event, EventLoop, Incoming, LastWill, MqttOptions, PublishOptions, QoS,
};
use sdm72_lib::tokio_common::AllValues;
use serde::Deserialize;
use std::{str::FromStr, time::Duration};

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

    pub async fn publish_values(&self, values: &AllValues) -> Result<()> {
        for (name, payload) in measurement_messages(values) {
            self.client
                .publish(
                    format!("{}/{name}", self.topic),
                    payload,
                    PublishOptions::new(self.qos),
                )
                .await
                .with_context(|| format!("Cannot publish MQTT topic {name}"))?;
        }
        Ok(())
    }
}

fn measurement_messages(values: &AllValues) -> Vec<(&'static str, String)> {
    vec![
        ("L1_Voltage", values.l1_voltage.to_string()),
        ("L2_Voltage", values.l2_voltage.to_string()),
        ("L3_Voltage", values.l3_voltage.to_string()),
        ("L1_Current", values.l1_current.to_string()),
        ("L2_Current", values.l2_current.to_string()),
        ("L3_Current", values.l3_current.to_string()),
        ("L1_Power_Active", values.l1_power_active.to_string()),
        ("L2_Power_Active", values.l2_power_active.to_string()),
        ("L3_Power_Active", values.l3_power_active.to_string()),
        ("L1_Power_Apparent", values.l1_power_apparent.to_string()),
        ("L2_Power_Apparent", values.l2_power_apparent.to_string()),
        ("L3_Power_Apparent", values.l3_power_apparent.to_string()),
        ("L1_Power_Reactive", values.l1_power_reactive.to_string()),
        ("L2_Power_Reactive", values.l2_power_reactive.to_string()),
        ("L3_Power_Reactive", values.l3_power_reactive.to_string()),
        ("L1_Power_Factor", values.l1_power_factor.to_string()),
        ("L2_Power_Factor", values.l2_power_factor.to_string()),
        ("L3_Power_Factor", values.l3_power_factor.to_string()),
        ("L-N_average_Voltage", values.ln_average_voltage.to_string()),
        ("L-N_average_Current", values.ln_average_current.to_string()),
        ("Total_Line_Current", values.total_line_current.to_string()),
        ("Total_Power", values.total_power.to_string()),
        (
            "Total_Power_Apparent",
            values.total_power_apparent.to_string(),
        ),
        (
            "Total_Power_Reactive",
            values.total_power_reactive.to_string(),
        ),
        ("Total_Power_Factor", values.total_power_factor.to_string()),
        ("Frequency", values.frequency.to_string()),
        (
            "Import_Energy_Active",
            values.import_energy_active.to_string(),
        ),
        (
            "Export_Energy_Active",
            values.export_energy_active.to_string(),
        ),
        ("L1-L2_Voltage", values.l1l2_voltage.to_string()),
        ("L2-L3_Voltage", values.l2l3_voltage.to_string()),
        ("L3-L1_Voltage", values.l3l1_voltage.to_string()),
        ("L-L_average_Voltage", values.ll_average_voltage.to_string()),
        ("Neutral_Current", values.neutral_current.to_string()),
        (
            "Total_Energy_Active",
            values.total_energy_active.to_string(),
        ),
        (
            "Total_Energy_Reactive",
            values.total_energy_reactive.to_string(),
        ),
        (
            "Resettable_Total_Energy_Active",
            values.resettable_total_energy_active.to_string(),
        ),
        (
            "Resettable_Total_Energy_Reactive",
            values.resettable_total_energy_reactive.to_string(),
        ),
        (
            "Resettable_Import_Energy_Active",
            values.resettable_import_energy_active.to_string(),
        ),
        (
            "Resettable_Export_Energy_Active",
            values.resettable_export_energy_active.to_string(),
        ),
        ("Net_kWh_Import_-_Export", values.net_kwh.to_string()),
        (
            "Import_Total_Energy_Active",
            values.import_total_energy_active.to_string(),
        ),
        (
            "Export_Total_Energy_Active",
            values.export_total_energy_active.to_string(),
        ),
    ]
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
                    if let Err(error) = client
                        .publish(
                            format!("{topic}/state"),
                            "",
                            PublishOptions::new(QoS::AtLeastOnce).retained(),
                        )
                        .await
                    {
                        log::error!("Failed to clear legacy MQTT state: {error}");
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
    fn individual_measurement_topics_keep_legacy_names_and_values() {
        let values: AllValues = serde_json::from_str(
            r#"{
                "l1_voltage": 230.5, "l2_voltage": 0.0, "l3_voltage": 0.0,
                "l1_current": 0.0, "l2_current": 0.0, "l3_current": 0.0,
                "l1_power_active": 0.0, "l2_power_active": 0.0, "l3_power_active": 0.0,
                "l1_power_apparent": 0.0, "l2_power_apparent": 0.0, "l3_power_apparent": 0.0,
                "l1_power_reactive": 0.0, "l2_power_reactive": 0.0, "l3_power_reactive": 0.0,
                "l1_power_factor": 0.0, "l2_power_factor": 0.0, "l3_power_factor": 0.0,
                "l-n_average_voltage": 0.0, "l-n_average_current": 0.0,
                "total_line_current": 0.0, "total_power": 42.0,
                "total_power_apparent": 0.0, "total_power_reactive": 0.0,
                "total_power_factor": 0.0, "frequency": 0.0,
                "import_energy_active": 0.0, "export_energy_active": 0.0,
                "l1-l2_voltage": 0.0, "l2-l3_voltage": 0.0, "l3-l1_voltage": 0.0,
                "l-l_average_voltage": 0.0, "neutral_current": 0.0,
                "total_energy_active": 0.0, "total_energy_reactive": 0.0,
                "resettable_total_energy_active": 0.0,
                "resettable_total_energy_reactive": 0.0,
                "resettable_import_energy_active": 0.0,
                "resettable_export_energy_active": 0.0,
                "net_kwh_import_-_export": 0.0,
                "import_total_energy_active": 0.0, "export_total_energy_active": 0.0
            }"#,
        )
        .unwrap();
        let messages = measurement_messages(&values);

        assert_eq!(messages.len(), 42);
        assert!(messages.contains(&("L1_Voltage", "230.5".to_string())));
        assert!(messages.contains(&("Total_Power", "42".to_string())));
        assert!(!messages
            .iter()
            .any(|(name, _)| *name == "state" || *name == "JSON"));
    }
}
