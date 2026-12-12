use crate::diagnostics::{self, Record};

const MAX_FALLBACKS: usize = 4;

/// How far along the backend is. Only moves forward until a reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Punching,
    Connected,
    Stopped,
}

impl Phase {
    pub fn text(self) -> &'static str {
        match self {
            Self::Idle => "Not connected",
            Self::Starting => "Starting the tunnel…",
            Self::Punching => "Opening a direct path…",
            Self::Connected => "Connected",
            Self::Stopped => "Stopped",
        }
    }
}

/// What the backend streams add up to: the path carrying traffic and why the punched path was
/// skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    /// The negotiated session path: punch, libp2p, or empty if unknown.
    pub tier: String,
    fallbacks: Vec<String>,
}

impl Status {
    /// Traffic riding the libp2p relay floor works but is markedly slower than the punched path.
    pub fn is_on_floor(&self) -> bool {
        self.tier == "libp2p"
    }

    /// Why the punched path was skipped, in the order the reasons arrived.
    pub fn fallback_reason(&self) -> Option<String> {
        (!self.fallbacks.is_empty()).then(|| self.fallbacks.join(" "))
    }

    pub fn tier_text(&self) -> &str {
        match self.tier.as_str() {
            "punch" => "Direct path",
            "libp2p" => "libp2p relay",
            "" => "Unknown",
            other => other,
        }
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
            "tunnel_nat_punch" | "tunnel_punch_retry" => self.advance(Phase::Punching),
            // Emitted even with diagnostics off; may land before CONNECTED on the client.
            "tunnel_tier_selected" => self.set_tier(record.attribute("tier")),
            "tunnel_tier_fallback" => {
                let elapsed = record
                    .attribute("duration_ms")
                    .and_then(|raw| raw.parse().ok())
                    .map(|ms| format!(" after {}", diagnostics::duration_text(ms)))
                    .unwrap_or_default();
                self.add_fallback(format!(
                    "{} on {}{elapsed}.",
                    diagnostics::humanise(record.attribute("outcome"))
                        .unwrap_or_else(|| "Failed".to_owned()),
                    diagnostics::tier_name(record.attribute("tier")),
                ))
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

        assert!(status.apply_connected(Some("punch")));
        assert!(!status.apply(&parse("INFO tunnel_nat_punch outcome=connected")));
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

        status.apply(&parse("INFO tunnel_tier_selected tier=punch"));
        assert_eq!(status.tier_text(), "Direct path");

        status.apply(&parse("INFO tunnel_tier_selected tier=libp2p"));
        assert!(status.is_on_floor());
        assert_eq!(status.tier_text(), "libp2p relay");
    }

    #[test]
    fn fallbacks_are_deduplicated_and_bounded() {
        let mut status = started();
        let fallback =
            parse("WARN tunnel_tier_fallback tier=punch outcome=handshake-failed duration_ms=6000");
        assert!(status.apply(&fallback));
        assert!(!status.apply(&fallback));
        assert_eq!(
            status.fallback_reason().unwrap(),
            "Handshake failed on the direct path after 6.0 s."
        );

        for outcome in ["a", "b", "c", "d"] {
            status.apply(&parse(&format!(
                "WARN tunnel_tier_fallback tier=punch outcome={outcome}"
            )));
        }
        assert_eq!(
            status.fallback_reason().unwrap(),
            "A on the direct path. B on the direct path. C on the direct path. D on the direct path."
        );
    }
}
