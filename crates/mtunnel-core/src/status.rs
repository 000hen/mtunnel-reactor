use crate::diagnostics::{self, Record};

const MAX_FALLBACKS: usize = 4;

/// How far along the backend is. Only moves forward until a reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Discovering,
    Punching,
    Negotiating,
    Connected,
    Stopped,
}

impl Phase {
    pub fn text(self) -> &'static str {
        match self {
            Self::Idle => "Not connected",
            Self::Starting => "Starting the tunnel…",
            Self::Discovering => "Looking for the peer…",
            Self::Punching => "Opening a direct path…",
            Self::Negotiating => "Agreeing on a tunnel type…",
            Self::Connected => "Connected",
            Self::Stopped => "Stopped",
        }
    }
}

/// What the backend streams add up to: the tier carrying traffic, why faster tiers were skipped,
/// and live throughput when diagnostics are on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    /// The negotiated data-plane tier: wireguard, quic, libp2p, or empty if unknown.
    pub tier: String,
    fallbacks: Vec<String>,
    pub has_live_metrics: bool,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub rate_in: i64,
    pub rate_out: i64,
    pub peers: i64,
    pub direct_connections: i64,
    pub relay_connections: i64,
}

impl Status {
    /// Traffic riding the libp2p relay floor works but is markedly slower than either tier above.
    pub fn is_on_floor(&self) -> bool {
        self.tier == "libp2p"
    }

    /// Why the faster tiers were skipped, in the order they dropped out.
    pub fn fallback_reason(&self) -> Option<String> {
        (!self.fallbacks.is_empty()).then(|| self.fallbacks.join(" "))
    }

    pub fn tier_text(&self) -> String {
        let name = match self.tier.as_str() {
            "wireguard" => "WireGuard",
            "quic" => "QUIC",
            "libp2p" => "libp2p relay",
            "" => "Unknown",
            other => other,
        };
        // WireGuard and QUIC only exist on top of a successful hole punch, so they are direct.
        let path = match self.tier.as_str() {
            "wireguard" | "quic" => "direct",
            "libp2p" if self.relay_connections > 0 && self.direct_connections == 0 => "relayed",
            "libp2p" => "libp2p",
            _ => "",
        };
        if path.is_empty() {
            name.to_owned()
        } else {
            format!("{name} · {path}")
        }
    }

    pub fn throughput_text(&self) -> String {
        format!(
            "↓ {}   ↑ {}",
            diagnostics::rate_text(self.rate_in),
            diagnostics::rate_text(self.rate_out)
        )
    }

    pub fn totals_text(&self) -> String {
        format!(
            "{} in · {} out · {} peers",
            diagnostics::bytes_text(self.bytes_in),
            diagnostics::bytes_text(self.bytes_out),
            self.peers
        )
    }

    pub fn reset(&mut self) {
        *self = Self {
            phase: Phase::Starting,
            ..Self::default()
        };
    }

    pub fn mark_stopped(&mut self) -> bool {
        if self.phase == Phase::Stopped {
            return false;
        }
        self.phase = Phase::Stopped;
        self.has_live_metrics = false;
        self.rate_in = 0;
        self.rate_out = 0;
        true
    }

    /// A CONNECTED control event's tier is authoritative for the session.
    pub fn apply_connected(&mut self, tier: Option<&str>) -> bool {
        let mut changed = self.advance(Phase::Connected);
        if let Some(tier) = tier.filter(|tier| !tier.is_empty() && *tier != self.tier) {
            self.tier = tier.to_owned();
            changed = true;
        }
        changed
    }

    pub fn apply(&mut self, record: &Record) -> bool {
        if !record.is_structured() {
            return false;
        }

        match record.event.as_str() {
            "tunnel_nat_gather" | "tunnel_nat_punch" | "tunnel_punch_retry"
            | "tunnel_nat_probe" => self.advance(Phase::Punching),
            "tunnel_tier_negotiated" => {
                let changed = self.advance(Phase::Negotiating);
                self.set_tier(record.attribute("resolved_tier")) || changed
            }
            // Emitted even with diagnostics off; may land before CONNECTED on the client.
            "tunnel_tier_selected" => self.set_tier(record.attribute("tier")),
            "tunnel_tier_fallback" => {
                let elapsed = record
                    .attribute("duration_ms")
                    .and_then(|raw| raw.parse().ok())
                    .map(|ms| format!(" after {}", diagnostics::duration_text(ms)))
                    .unwrap_or_default();
                self.add_fallback(format!(
                    "{}: {}{elapsed}.",
                    diagnostics::tier_name(record.attribute("tier")),
                    record
                        .attribute("outcome")
                        .map_or("failed".to_owned(), |o| o.replace('-', " "))
                ))
            }
            "tunnel_substrate_abandoned" => self.add_fallback(format!(
                "{}: {}.",
                diagnostics::tier_name(record.attribute("tier")),
                record.attribute("reason").unwrap_or("connection lost")
            )),
            "tunnel_stream_path" => self.advance(Phase::Discovering),
            "tunnel_diagnostics" => {
                self.apply_metrics(record);
                true
            }
            _ => false,
        }
    }

    fn set_tier(&mut self, tier: Option<&str>) -> bool {
        match tier {
            Some(tier) if !tier.is_empty() && tier != self.tier => {
                self.tier = tier.to_owned();
                true
            }
            _ => false,
        }
    }

    fn add_fallback(&mut self, reason: String) -> bool {
        if self.fallbacks.contains(&reason) {
            return false;
        }
        if self.fallbacks.len() >= MAX_FALLBACKS {
            self.fallbacks.remove(0);
        }
        self.fallbacks.push(reason);
        true
    }

    fn apply_metrics(&mut self, record: &Record) {
        let number = |key| diagnostics::number(record.attribute(key));
        self.bytes_in = number("bytes_received");
        self.bytes_out = number("bytes_sent");
        self.rate_in = number("receive_rate_bytes_per_sec");
        self.rate_out = number("send_rate_bytes_per_sec");
        self.peers = number("peers");
        self.direct_connections = number("target_direct_connections");
        self.relay_connections = number("target_relay_connections");
        // Keeps the badge honest on a host that moved a later session onto a different tier.
        if let Some(tier) = record
            .attribute("active_tunnel_tier")
            .filter(|t| !t.is_empty())
        {
            self.tier = tier.to_owned();
        }
        self.has_live_metrics = true;
    }

    /// A host serves many sessions, so a later client punching in must not drag an already
    /// connected display backwards.
    fn advance(&mut self, phase: Phase) -> bool {
        if self.phase >= phase || self.phase == Phase::Stopped {
            return false;
        }
        self.phase = phase;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::parse;

    fn started() -> Status {
        let mut status = Status::default();
        status.reset();
        status
    }

    #[test]
    fn phase_only_moves_forward() {
        let mut status = started();
        assert!(status.apply(&parse("INFO tunnel_nat_punch outcome=connected")));
        assert_eq!(status.phase, Phase::Punching);

        assert!(status.apply_connected(Some("wireguard")));
        assert!(!status.apply(&parse("INFO tunnel_stream_path event=opened")));
        assert_eq!(status.phase, Phase::Connected);

        assert!(status.mark_stopped());
        assert!(!status.mark_stopped());
        assert!(!status.apply_connected(None));
        assert_eq!(status.phase, Phase::Stopped);
    }

    #[test]
    fn tier_text_reports_the_path() {
        let mut status = started();
        assert_eq!(status.tier_text(), "Unknown");

        status.apply(&parse("INFO tunnel_tier_selected tier=quic"));
        assert_eq!(status.tier_text(), "QUIC · direct");

        status.apply(&parse(
            "INFO tunnel_diagnostics active_tunnel_tier=libp2p target_relay_connections=1 target_direct_connections=0",
        ));
        assert!(status.is_on_floor());
        assert_eq!(status.tier_text(), "libp2p relay · relayed");
    }

    #[test]
    fn fallbacks_are_deduplicated_and_bounded() {
        let mut status = started();
        let fallback = parse(
            "WARN tunnel_tier_fallback tier=wireguard outcome=handshake-timeout duration_ms=6000",
        );
        assert!(status.apply(&fallback));
        assert!(!status.apply(&fallback));
        assert_eq!(
            status.fallback_reason().unwrap(),
            "WireGuard: handshake timeout after 6.0 s."
        );

        for reason in ["a", "b", "c", "d"] {
            status.apply(&parse(&format!(
                "WARN tunnel_substrate_abandoned tier=quic reason={reason}"
            )));
        }
        assert_eq!(
            status.fallback_reason().unwrap(),
            "QUIC: a. QUIC: b. QUIC: c. QUIC: d."
        );
    }

    #[test]
    fn metrics_populate_display_text() {
        let mut status = started();
        status.apply(&parse(
            "INFO tunnel_diagnostics bytes_received=2048 bytes_sent=0 receive_rate_bytes_per_sec=1024 send_rate_bytes_per_sec=0 peers=3",
        ));
        assert!(status.has_live_metrics);
        assert_eq!(status.throughput_text(), "↓ 1.0 kB/s   ↑ 0 B/s");
        assert_eq!(status.totals_text(), "2.0 kB in · 0 B out · 3 peers");

        status.mark_stopped();
        assert!(!status.has_live_metrics);
    }
}
