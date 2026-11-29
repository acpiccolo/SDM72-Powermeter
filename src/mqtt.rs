use anyhow::{bail, Context, Result};
use rumqttc::{
    AsyncClient, Broker, Event, EventLoop, Incoming, LastWill, MqttOptions, PublishOptions, QoS,
};
use serde::Deserialize;
use std::{str::FromStr, time::Duration};

const HARDWARE_NAME: &str = "meter";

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

    pub async fn publish_hardware_availability(&self, status: &str) -> Result<()> {
        self.client
            .publish(
                format!("{}/{HARDWARE_NAME}_availability", self.topic),
                status,
                PublishOptions::new(QoS::AtLeastOnce).retained(),
            )
            .await
            .context("Cannot publish hardware availability")
    }

    pub async fn publish_values(
        &self,
        values: &sdm72_lib::tokio_common::AllValues,
        no_json: bool,
    ) -> Result<()> {
        macro_rules! pub_msg {
            ($label:expr, $val:expr) => {
                self.client
                    .publish(
                        format!("{}/{}", self.topic, $label),
                        $val.to_string(),
                        PublishOptions::new(self.qos),
                    )
                    .await
                    .with_context(|| format!("Cannot publish MQTT topic {}", $label))?;
            };
        }

        pub_msg!("L1_Voltage", values.l1_voltage);
        pub_msg!("L2_Voltage", values.l2_voltage);
        pub_msg!("L3_Voltage", values.l3_voltage);
        pub_msg!("L1_Current", values.l1_current);
        pub_msg!("L2_Current", values.l2_current);
        pub_msg!("L3_Current", values.l3_current);
        pub_msg!("L1_Power_Active", values.l1_power_active);
        pub_msg!("L2_Power_Active", values.l2_power_active);
        pub_msg!("L3_Power_Active", values.l3_power_active);
        pub_msg!("L1_Power_Apparent", values.l1_power_apparent);
        pub_msg!("L2_Power_Apparent", values.l2_power_apparent);
        pub_msg!("L3_Power_Apparent", values.l3_power_apparent);
        pub_msg!("L1_Power_Reactive", values.l1_power_reactive);
        pub_msg!("L2_Power_Reactive", values.l2_power_reactive);
        pub_msg!("L3_Power_Reactive", values.l3_power_reactive);
        pub_msg!("L1_Power_Factor", values.l1_power_factor);
        pub_msg!("L2_Power_Factor", values.l2_power_factor);
        pub_msg!("L3_Power_Factor", values.l3_power_factor);
        pub_msg!("L-N_average_Voltage", values.ln_average_voltage);
        pub_msg!("L-N_average_Current", values.ln_average_current);
        pub_msg!("Total_Line_Current", values.total_line_current);
        pub_msg!("Total_Power", values.total_power);
        pub_msg!("Total_Power_Apparent", values.total_power_apparent);
        pub_msg!("Total_Power_Reactive", values.total_power_reactive);
        pub_msg!("Total_Power_Factor", values.total_power_factor);
        pub_msg!("Frequency", values.frequency);
        pub_msg!("Import_Energy_Active", values.import_energy_active);
        pub_msg!("Export_Energy_Active", values.export_energy_active);
        pub_msg!("L1-L2_Voltage", values.l1l2_voltage);
        pub_msg!("L2-L3_Voltage", values.l2l3_voltage);
        pub_msg!("L3-L1_Voltage", values.l3l1_voltage);
        pub_msg!("L-L_average_Voltage", values.ll_average_voltage);
        pub_msg!("Neutral_Current", values.neutral_current);
        pub_msg!("Total_Energy_Active", values.total_energy_active);
        pub_msg!("Total_Energy_Reactive", values.total_energy_reactive);
        pub_msg!(
            "Resettable_Total_Energy_Active",
            values.resettable_total_energy_active
        );
        pub_msg!(
            "Resettable_Total_Energy_Reactive",
            values.resettable_total_energy_reactive
        );
        pub_msg!(
            "Resettable_Import_Energy_Active",
            values.resettable_import_energy_active
        );
        pub_msg!(
            "Resettable_Export_Energy_Active",
            values.resettable_export_energy_active
        );
        pub_msg!("Net_kWh_Import_-_Export", values.net_kwh);
        pub_msg!(
            "Import_Total_Energy_Active",
            values.import_total_energy_active
        );
        pub_msg!(
            "Export_Total_Energy_Active",
            values.export_total_energy_active
        );

        if !no_json {
            let payload = serde_json::to_string(values)?;
            self.client
                .publish(
                    format!("{}/JSON", self.topic),
                    payload,
                    PublishOptions::new(self.qos),
                )
                .await
                .context("Cannot publish MQTT JSON message")?;
        }
        Ok(())
    }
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
                            format!("{topic}/{HARDWARE_NAME}_availability"),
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
