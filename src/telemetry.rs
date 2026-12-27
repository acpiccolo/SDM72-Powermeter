use crate::protocol as proto;
use device_daemon_core::TelemetryEnvelope;

pub const DEVICE_TYPE: &str = "sdm72";

/// Complete MQTT telemetry envelope containing an SDM72 snapshot.
pub type Sdm72TelemetryEnvelope = TelemetryEnvelope<Sdm72Snapshot>;

/// A struct containing all the measurement values of the SDM72 meter.
///
/// This is the device-specific payload published in `TelemetryEnvelope::values`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Sdm72Snapshot {
    // L1
    pub l1_voltage: proto::L1Voltage,
    pub l2_voltage: proto::L2Voltage,
    pub l3_voltage: proto::L3Voltage,
    pub l1_current: proto::L1Current,
    pub l2_current: proto::L2Current,
    pub l3_current: proto::L3Current,
    pub l1_power_active: proto::L1PowerActive,
    pub l2_power_active: proto::L2PowerActive,
    pub l3_power_active: proto::L3PowerActive,
    pub l1_power_apparent: proto::L1PowerApparent,
    pub l2_power_apparent: proto::L2PowerApparent,
    pub l3_power_apparent: proto::L3PowerApparent,
    pub l1_power_reactive: proto::L1PowerReactive,
    pub l2_power_reactive: proto::L2PowerReactive,
    pub l3_power_reactive: proto::L3PowerReactive,
    pub l1_power_factor: proto::L1PowerFactor,
    pub l2_power_factor: proto::L2PowerFactor,
    pub l3_power_factor: proto::L3PowerFactor,
    #[cfg_attr(feature = "serde", serde(rename = "l-n_average_voltage"))]
    pub ln_average_voltage: proto::LtoNAverageVoltage,
    #[cfg_attr(feature = "serde", serde(rename = "l-n_average_current"))]
    pub ln_average_current: proto::LtoNAverageCurrent,
    pub total_line_current: proto::TotalLineCurrent,
    pub total_power: proto::TotalPower,
    pub total_power_apparent: proto::TotalPowerApparent,
    pub total_power_reactive: proto::TotalPowerReactive,
    pub total_power_factor: proto::TotalPowerFactor,
    pub frequency: proto::Frequency,
    pub import_energy_active: proto::ImportEnergyActive,
    pub export_energy_active: proto::ExportEnergyActive,

    #[cfg_attr(feature = "serde", serde(rename = "l1-l2_voltage"))]
    pub l1l2_voltage: proto::L1ToL2Voltage,
    #[cfg_attr(feature = "serde", serde(rename = "l2-l3_voltage"))]
    pub l2l3_voltage: proto::L2ToL3Voltage,
    #[cfg_attr(feature = "serde", serde(rename = "l3-l1_voltage"))]
    pub l3l1_voltage: proto::L3ToL1Voltage,
    #[cfg_attr(feature = "serde", serde(rename = "l-l_average_voltage"))]
    pub ll_average_voltage: proto::LtoLAverageVoltage,
    pub neutral_current: proto::NeutralCurrent,

    pub total_energy_active: proto::TotalEnergyActive,
    pub total_energy_reactive: proto::TotalEnergyReactive,
    pub resettable_total_energy_active: proto::ResettableTotalEnergyActive,
    pub resettable_total_energy_reactive: proto::ResettableTotalEnergyReactive,
    pub resettable_import_energy_active: proto::ResettableImportEnergyActive,
    pub resettable_export_energy_active: proto::ResettableExportEnergyActive,
    #[cfg_attr(feature = "serde", serde(rename = "net_kwh_import_-_export"))]
    pub net_kwh: proto::NetKwh,

    pub import_total_energy_active: proto::ImportTotalPowerActive,
    pub export_total_energy_active: proto::ExportTotalPowerActive,
}

impl std::fmt::Display for Sdm72Snapshot {
    fn fmt(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(fmt, "L1 Voltage: {}", self.l1_voltage)?;
        writeln!(fmt, "L2 Voltage: {}", self.l2_voltage)?;
        writeln!(fmt, "L3 Voltage: {}", self.l3_voltage)?;
        writeln!(fmt, "L1 Current: {}", self.l1_current)?;
        writeln!(fmt, "L2 Current: {}", self.l2_current)?;
        writeln!(fmt, "L3 Current: {}", self.l3_current)?;
        writeln!(fmt, "L1 Power Active: {}", self.l1_power_active)?;
        writeln!(fmt, "L2 Power Active: {}", self.l2_power_active)?;
        writeln!(fmt, "L3 Power Active: {}", self.l3_power_active)?;
        writeln!(fmt, "L1 Power Apparent: {}", self.l1_power_apparent)?;
        writeln!(fmt, "L2 Power Apparent: {}", self.l2_power_apparent)?;
        writeln!(fmt, "L3 Power Apparent: {}", self.l3_power_apparent)?;
        writeln!(fmt, "L1 Power Reactive: {}", self.l1_power_reactive)?;
        writeln!(fmt, "L2 Power Reactive: {}", self.l2_power_reactive)?;
        writeln!(fmt, "L3 Power Reactive: {}", self.l3_power_reactive)?;
        writeln!(fmt, "L1 Power Factor: {}", self.l1_power_factor)?;
        writeln!(fmt, "L2 Power Factor: {}", self.l2_power_factor)?;
        writeln!(fmt, "L3 Power Factor: {}", self.l3_power_factor)?;
        writeln!(fmt, "L-N average Voltage: {}", self.ln_average_voltage)?;
        writeln!(fmt, "L-N average Current: {}", self.ln_average_current)?;
        writeln!(fmt, "Total Line Current: {}", self.total_line_current)?;
        writeln!(fmt, "Total Power: {}", self.total_power)?;
        writeln!(fmt, "Total Power Apparent: {}", self.total_power_apparent)?;
        writeln!(fmt, "Total Power Reactive: {}", self.total_power_reactive)?;
        writeln!(fmt, "Total Power Factor: {}", self.total_power_factor)?;
        writeln!(fmt, "Frequency: {}", self.frequency)?;
        writeln!(fmt, "Import Energy Active: {}", self.import_energy_active)?;
        writeln!(fmt, "Export Energy Active: {}", self.export_energy_active)?;

        writeln!(fmt, "L1-L2 Voltage: {}", self.l1l2_voltage)?;
        writeln!(fmt, "L2-L3 Voltage: {}", self.l2l3_voltage)?;
        writeln!(fmt, "L3-L1 Voltage: {}", self.l3l1_voltage)?;
        writeln!(fmt, "L-L average Voltage: {}", self.ll_average_voltage)?;
        writeln!(fmt, "Neutral Current: {}", self.neutral_current)?;

        writeln!(fmt, "Total Energy Active: {}", self.total_energy_active)?;
        writeln!(fmt, "Total Energy Reactive: {}", self.total_energy_reactive)?;
        writeln!(
            fmt,
            "Resettable Total Energy Active: {}",
            self.resettable_total_energy_active
        )?;
        writeln!(
            fmt,
            "Resettable Total Energy Reactive: {}",
            self.resettable_total_energy_reactive
        )?;
        writeln!(
            fmt,
            "Resettable Import Energy Active: {}",
            self.resettable_import_energy_active
        )?;
        writeln!(
            fmt,
            "Resettable Export Energy Active: {}",
            self.resettable_export_energy_active
        )?;
        writeln!(fmt, "Net kWh (Import - Export): {}", self.net_kwh)?;

        writeln!(
            fmt,
            "Import Total Energy Active: {}",
            self.import_total_energy_active
        )?;
        write!(
            fmt,
            "Export Total Energy Active: {}",
            self.export_total_energy_active
        )?;

        Ok(())
    }
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use super::*;

    #[test]
    fn deserializes_sdm72_payload_in_shared_envelope() {
        let payload = r#"{
            "device":"sdm72",
            "timestamp_unix_ms":1730000000000,
            "values":{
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
                "import_energy_active": 12.5, "export_energy_active": 3.5,
                "l1-l2_voltage": 0.0, "l2-l3_voltage": 0.0, "l3-l1_voltage": 0.0,
                "l-l_average_voltage": 0.0, "neutral_current": 0.0,
                "total_energy_active": 0.0, "total_energy_reactive": 0.0,
                "resettable_total_energy_active": 0.0,
                "resettable_total_energy_reactive": 0.0,
                "resettable_import_energy_active": 0.0,
                "resettable_export_energy_active": 0.0,
                "net_kwh_import_-_export": 0.0,
                "import_total_energy_active": 0.0, "export_total_energy_active": 0.0
            }
        }"#;

        let envelope: Sdm72TelemetryEnvelope = serde_json::from_str(payload).unwrap();
        assert_eq!(envelope.device, DEVICE_TYPE);
        assert_eq!(envelope.timestamp_unix_ms, 1_730_000_000_000);
        assert_eq!(*envelope.values.l1_voltage, 230.5);
        assert_eq!(*envelope.values.total_power, 42.0);
        assert_eq!(*envelope.values.import_energy_active, 12.5);
    }
}
