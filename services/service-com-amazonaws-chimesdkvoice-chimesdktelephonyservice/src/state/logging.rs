// SPDX-License-Identifier: CC0-1.0

//! A Voice Connector's LOGGING configuration: the switch pair
//! `PutVoiceConnectorLoggingConfiguration` writes and
//! `GetVoiceConnectorLoggingConfiguration` reports.
//!
//! The logging configuration is a settings pair of the connector itself rather than a
//! sub-resource that comes and goes: the model binds a write and a read under the connector's
//! own path (`/voice-connectors/{VoiceConnectorId}/logging-configuration`) and NO delete,
//! unlike every removable sub-resource of a connector (termination, origination, streaming,
//! emergency calling, proxy, external systems), each of which has one. So a connector always
//! HAS a logging configuration — the one a write last stored, or, until a write stores one,
//! this service's defaults ([`LoggingConfigurationRecord::default`]) — and the read of it is
//! never a miss on a stored connector.
//!
//! The record below is held ON the connector's record
//! ([`super::VoiceConnectorRecord::logging_configuration`]) rather than in a second map keyed
//! by connector id, for the reason the sibling sub-resource modules give: a map beside the
//! connectors would outlive the connector a delete removes, and a later connector minted
//! under a recycled id would inherit a configuration nobody wrote for it.

use crate::ops::types::LoggingConfiguration;

/// Whether SIP message logs are sent to CloudWatch Logs in a configuration whose write named
/// no `EnableSIPLogs`.
///
/// From the model: `LoggingConfiguration$EnableSIPLogs` is a "Boolean that enables sending SIP
/// message logs to Amazon CloudWatch" (`smithy_query(query="shape",
/// shape="LoggingConfiguration")`) — a member that switches a report ON, so a write that does
/// not ask for it leaves it off, and so does a connector no write has reached.
pub const DEFAULT_ENABLE_SIP_LOGS: bool = false;

/// Whether media metric logs are emitted in a configuration whose write named no
/// `EnableMediaMetricLogs`.
///
/// From the model: `LoggingConfiguration$EnableMediaMetricLogs` "Enables or disables media
/// metrics logging" (`smithy_query(query="shape", shape="LoggingConfiguration")`) — the same
/// kind of switch as [`DEFAULT_ENABLE_SIP_LOGS`], so it is off until a write asks for it.
pub const DEFAULT_ENABLE_MEDIA_METRIC_LOGS: bool = false;

/// One Voice Connector's persisted logging configuration.
///
/// Mirrors the model's `LoggingConfiguration` structure with both members held as
/// non-optional: a stored connector's logging is either on or off for each of the two kinds of
/// report, never unstated, which is what lets every read of a connector report both switches.
/// The DERIVED default is both switches off, which is exactly
/// [`DEFAULT_ENABLE_SIP_LOGS`]/[`DEFAULT_ENABLE_MEDIA_METRIC_LOGS`] — the configuration a
/// created connector carries until a write of its own replaces it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoggingConfigurationRecord {
    pub enable_sip_logs: bool,
    pub enable_media_metric_logs: bool,
}

impl LoggingConfigurationRecord {
    /// The record a `PutVoiceConnectorLoggingConfiguration` request asks for.
    ///
    /// The write REPLACES the connector's whole logging configuration — the operation carries
    /// one `LoggingConfiguration` structure and no member-wise patch — so each stored switch
    /// comes from THIS request: the value it named, or this service's default for a member it
    /// did not name.
    #[must_use]
    pub fn from_shape(requested: &LoggingConfiguration) -> Self {
        Self {
            enable_sip_logs: requested.enable_sip_logs.unwrap_or(DEFAULT_ENABLE_SIP_LOGS),
            enable_media_metric_logs: requested
                .enable_media_metric_logs
                .unwrap_or(DEFAULT_ENABLE_MEDIA_METRIC_LOGS),
        }
    }

    /// Project the stored record onto the model's `LoggingConfiguration` shape — the one
    /// conversion every operation that reports logging settings goes through, so the write's
    /// answer and a later read cannot report the same configuration differently.
    #[must_use]
    pub fn to_shape(self) -> LoggingConfiguration {
        LoggingConfiguration {
            enable_sip_logs: Some(self.enable_sip_logs),
            enable_media_metric_logs: Some(self.enable_media_metric_logs),
        }
    }
}
