use std::{fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_PUNCH_ATTEMPTS: u32 = 255;
pub const MAX_DIRECT_TIMEOUT_SECONDS: u32 = 25;
pub const MAX_HANDSHAKE_TIMEOUT_SECONDS: u32 = 60;

const DEFAULT_PUNCH_ATTEMPTS: u32 = 2;
const DEFAULT_PUNCH_TIMEOUT_SECONDS: u32 = 8;
const DEFAULT_PUNCH_GATHER_TIMEOUT_SECONDS: u32 = 3;
const DEFAULT_HANDSHAKE_TIMEOUT_SECONDS: u32 = 6;

/// A selectable backend flag value: the tag passed on the command line and its display label.
pub struct Choice {
    pub tag: &'static str,
    pub label: &'static str,
}

pub const TUNNEL_MODES: &[Choice] = &[
    Choice {
        tag: "auto",
        label: "Automatic (recommended)",
    },
    Choice {
        tag: "punch",
        label: "Direct path only",
    },
    Choice {
        tag: "libp2p",
        label: "libp2p relay only",
    },
];

pub const CONNECTION_MODES: &[Choice] = &[
    Choice {
        tag: "direct-first",
        label: "Direct first, then relay",
    },
    Choice {
        tag: "direct-only",
        label: "Direct only",
    },
    Choice {
        tag: "relay-only",
        label: "Relay only",
    },
];

pub const TRANSPORTS: &[Choice] = &[
    Choice {
        tag: "default",
        label: "Automatic (recommended)",
    },
    Choice {
        tag: "quic",
        label: "QUIC",
    },
    Choice {
        tag: "tcp",
        label: "TCP",
    },
];

pub const DHT_MODES: &[Choice] = &[
    Choice {
        tag: "close-after-connect",
        label: "Close after connecting (recommended)",
    },
    Choice {
        tag: "no-refresh",
        label: "Keep open without refresh",
    },
    Choice {
        tag: "current",
        label: "Keep open with refresh",
    },
];

pub const NETWORKS: &[&str] = &["tcp", "udp"];

/// The backend's command line, as data.
///
/// `tunnel_mode` selects the path that carries each session's QUIC packets: the punched UDP path,
/// the libp2p floor, or the punched path falling back to the floor. The connection mode,
/// transport, DHT mode, and direct timeout only govern libp2p, which also carries the floor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TunnelConfiguration {
    pub connection_mode: String,
    pub transport: String,
    pub dht_mode: String,
    pub tunnel_mode: String,
    pub direct_timeout_seconds: u32,
    pub punch_attempts: u32,
    pub punch_timeout_seconds: u32,
    pub punch_gather_timeout_seconds: u32,
    pub handshake_timeout_seconds: u32,
    pub relay_addresses: String,
    pub diagnostic: bool,
}

impl Default for TunnelConfiguration {
    fn default() -> Self {
        Preset::Stable.configuration()
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigurationError {
    #[error("Host port must be between 1 and 65535.")]
    HostPort,
    #[error("Network must be tcp or udp.")]
    Network,
    #[error("A connection token is required.")]
    Token,
    #[error("Unsupported {0}.")]
    Unsupported(&'static str),
    #[error("{0} must be positive.")]
    NotPositive(&'static str),
    #[error("Punch attempts must be between 1 and {MAX_PUNCH_ATTEMPTS}.")]
    PunchAttempts,
    #[error("{0} must be at most {1} seconds.")]
    TooLong(&'static str, u32),
}

impl TunnelConfiguration {
    pub fn host_arguments(
        &self,
        port: u16,
        network: &str,
    ) -> Result<Vec<String>, ConfigurationError> {
        if port == 0 {
            return Err(ConfigurationError::HostPort);
        }
        if !NETWORKS.contains(&network) {
            return Err(ConfigurationError::Network);
        }

        let mut arguments = vec![
            "--port".to_owned(),
            port.to_string(),
            "--network".to_owned(),
            network.to_owned(),
        ];
        arguments.extend(self.common_arguments()?);

        let relays = self.relay_addresses.trim();
        if !relays.is_empty() {
            arguments.extend(["--relays".to_owned(), relays.to_owned()]);
        }
        if self.diagnostic {
            arguments.push("--diagnostic".to_owned());
        }
        Ok(arguments)
    }

    /// Port 0 lets the backend pick a free local port.
    pub fn client_arguments(
        &self,
        token: &str,
        port: u16,
    ) -> Result<Vec<String>, ConfigurationError> {
        if token.trim().is_empty() {
            return Err(ConfigurationError::Token);
        }

        let mut arguments = vec![
            "--token".to_owned(),
            token.to_owned(),
            "--port".to_owned(),
            port.to_string(),
        ];
        arguments.extend(self.common_arguments()?);

        if self.diagnostic {
            arguments.push("--diagnostic".to_owned());
        }
        Ok(arguments)
    }

    fn common_arguments(&self) -> Result<Vec<String>, ConfigurationError> {
        self.validate()?;

        let seconds = |value: u32| format!("{value}s");
        Ok(vec![
            "--connection-mode".to_owned(),
            self.connection_mode.clone(),
            "--transport".to_owned(),
            self.transport.clone(),
            "--dht-mode".to_owned(),
            self.dht_mode.clone(),
            "--tunnel-mode".to_owned(),
            self.tunnel_mode.clone(),
            "--direct-timeout".to_owned(),
            seconds(self.direct_timeout_seconds),
            "--punch-attempts".to_owned(),
            self.punch_attempts.to_string(),
            "--punch-timeout".to_owned(),
            seconds(self.punch_timeout_seconds),
            "--punch-gather-timeout".to_owned(),
            seconds(self.punch_gather_timeout_seconds),
            "--handshake-timeout".to_owned(),
            seconds(self.handshake_timeout_seconds),
        ])
    }

    fn validate(&self) -> Result<(), ConfigurationError> {
        let known = |choices: &[Choice], value: &str| choices.iter().any(|c| c.tag == value);

        if !known(CONNECTION_MODES, &self.connection_mode) {
            return Err(ConfigurationError::Unsupported("connection mode"));
        }
        if !known(TRANSPORTS, &self.transport) {
            return Err(ConfigurationError::Unsupported("transport"));
        }
        if !known(DHT_MODES, &self.dht_mode) {
            return Err(ConfigurationError::Unsupported("DHT mode"));
        }
        if !known(TUNNEL_MODES, &self.tunnel_mode) {
            return Err(ConfigurationError::Unsupported("tunnel mode"));
        }
        if !(1..=MAX_PUNCH_ATTEMPTS).contains(&self.punch_attempts) {
            return Err(ConfigurationError::PunchAttempts);
        }

        for (value, name) in [
            (self.direct_timeout_seconds, "Direct timeout"),
            (self.punch_timeout_seconds, "Punch timeout"),
            (self.punch_gather_timeout_seconds, "Punch gather timeout"),
            (self.handshake_timeout_seconds, "Handshake timeout"),
        ] {
            if value == 0 {
                return Err(ConfigurationError::NotPositive(name));
            }
        }
        for (value, maximum, name) in [
            (
                self.direct_timeout_seconds,
                MAX_DIRECT_TIMEOUT_SECONDS,
                "Direct timeout",
            ),
            (
                self.handshake_timeout_seconds,
                MAX_HANDSHAKE_TIMEOUT_SECONDS,
                "Handshake timeout",
            ),
        ] {
            if value > maximum {
                return Err(ConfigurationError::TooLong(name, maximum));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Stable,
    Gaming,
    LowLatency,
    Relay,
    Custom,
}

impl Preset {
    pub const ALL: [Self; 5] = [
        Self::Stable,
        Self::Gaming,
        Self::LowLatency,
        Self::Relay,
        Self::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Gaming => "Gaming",
            Self::LowLatency => "Low latency",
            Self::Relay => "Relay",
            Self::Custom => "Custom",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Stable => "Direct path, then libp2p relay.",
            Self::Gaming => "Direct path only, more hole punch retries.",
            Self::LowLatency => "Like Stable, with a 5 s relay fallback.",
            Self::Relay => "libp2p relay only, no hole punch.",
            Self::Custom => "Every setting chosen manually.",
        }
    }

    /// Presets keep transport at "default" and the DHT at "close-after-connect": a forced
    /// transport must match on both peers, which only Custom should be able to opt into.
    pub fn configuration(self) -> TunnelConfiguration {
        let (tunnel_mode, connection_mode, direct_timeout_seconds, punch_attempts) = match self {
            Self::Stable | Self::Custom => ("auto", "direct-first", 15, DEFAULT_PUNCH_ATTEMPTS),
            Self::Gaming => ("punch", "direct-first", 15, 4),
            Self::LowLatency => ("auto", "direct-first", 5, 3),
            Self::Relay => ("libp2p", "relay-only", 15, 1),
        };

        TunnelConfiguration {
            connection_mode: connection_mode.to_owned(),
            transport: "default".to_owned(),
            dht_mode: "close-after-connect".to_owned(),
            tunnel_mode: tunnel_mode.to_owned(),
            direct_timeout_seconds,
            punch_attempts,
            punch_timeout_seconds: DEFAULT_PUNCH_TIMEOUT_SECONDS,
            punch_gather_timeout_seconds: DEFAULT_PUNCH_GATHER_TIMEOUT_SECONDS,
            handshake_timeout_seconds: DEFAULT_HANDSHAKE_TIMEOUT_SECONDS,
            relay_addresses: String::new(),
            diagnostic: false,
        }
    }
}

/// The persisted connection settings: the chosen preset plus the last Custom values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub preset: Preset,
    pub custom: TunnelConfiguration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            preset: Preset::Stable,
            custom: Preset::Custom.configuration(),
        }
    }
}

impl Settings {
    pub fn configuration(&self) -> TunnelConfiguration {
        match self.preset {
            Preset::Custom => self.custom.clone(),
            preset => preset.configuration(),
        }
    }

    /// Missing or unreadable settings fall back to the defaults.
    pub fn load() -> Self {
        settings_path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = settings_path().ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(path, data)
    }
}

fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("MTunnel").join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_arguments_include_relays_and_diagnostic() {
        let mut configuration = Preset::Stable.configuration();
        configuration.relay_addresses = "  /ip4/1.2.3.4/p2p/abc ".to_owned();
        configuration.diagnostic = true;

        let arguments = configuration.host_arguments(25565, "udp").unwrap();

        assert_eq!(&arguments[..4], ["--port", "25565", "--network", "udp"]);
        assert!(
            arguments
                .windows(2)
                .any(|w| w == ["--direct-timeout", "15s"])
        );
        assert!(
            arguments
                .windows(2)
                .any(|w| w == ["--relays", "/ip4/1.2.3.4/p2p/abc"])
        );
        assert_eq!(arguments.last().unwrap(), "--diagnostic");
    }

    #[test]
    fn client_arguments_skip_relays() {
        let mut configuration = Preset::Gaming.configuration();
        configuration.relay_addresses = "/ip4/1.2.3.4".to_owned();

        let arguments = configuration.client_arguments("tok", 0).unwrap();

        assert_eq!(&arguments[..4], ["--token", "tok", "--port", "0"]);
        assert!(
            arguments
                .windows(2)
                .any(|w| w == ["--tunnel-mode", "punch"])
        );
        assert!(arguments.windows(2).any(|w| w == ["--punch-attempts", "4"]));
        assert!(!arguments.iter().any(|a| a == "--relays"));
    }

    #[test]
    fn invalid_values_are_rejected() {
        let stable = Preset::Stable.configuration();
        assert_eq!(
            stable.host_arguments(0, "tcp"),
            Err(ConfigurationError::HostPort)
        );
        assert_eq!(
            stable.host_arguments(80, "icmp"),
            Err(ConfigurationError::Network)
        );
        assert_eq!(
            stable.client_arguments("  ", 80),
            Err(ConfigurationError::Token)
        );

        let mut bad = stable.clone();
        bad.transport = "carrier-pigeon".to_owned();
        assert_eq!(
            bad.client_arguments("tok", 0),
            Err(ConfigurationError::Unsupported("transport"))
        );

        let mut bad = stable.clone();
        bad.punch_attempts = 0;
        assert_eq!(
            bad.client_arguments("tok", 0),
            Err(ConfigurationError::PunchAttempts)
        );

        let mut bad = stable.clone();
        bad.handshake_timeout_seconds = 0;
        assert_eq!(
            bad.client_arguments("tok", 0),
            Err(ConfigurationError::NotPositive("Handshake timeout"))
        );

        let mut bad = stable.clone();
        bad.direct_timeout_seconds = MAX_DIRECT_TIMEOUT_SECONDS + 1;
        assert_eq!(
            bad.client_arguments("tok", 0),
            Err(ConfigurationError::TooLong(
                "Direct timeout",
                MAX_DIRECT_TIMEOUT_SECONDS
            ))
        );

        let mut bad = stable;
        bad.handshake_timeout_seconds = MAX_HANDSHAKE_TIMEOUT_SECONDS + 1;
        assert_eq!(
            bad.client_arguments("tok", 0),
            Err(ConfigurationError::TooLong(
                "Handshake timeout",
                MAX_HANDSHAKE_TIMEOUT_SECONDS
            ))
        );
    }

    #[test]
    fn settings_use_custom_values_only_for_custom_preset() {
        let mut settings = Settings::default();
        settings.custom.tunnel_mode = "punch".to_owned();
        assert_eq!(settings.configuration().tunnel_mode, "auto");

        settings.preset = Preset::Custom;
        assert_eq!(settings.configuration().tunnel_mode, "punch");
    }

    #[test]
    fn settings_round_trip_through_json() {
        let mut settings = Settings {
            preset: Preset::LowLatency,
            ..Settings::default()
        };
        settings.custom.diagnostic = true;

        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"low-latency\""));
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }
}
