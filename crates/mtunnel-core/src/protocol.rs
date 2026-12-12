use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
#[serde(tag = "action", rename_all = "UPPERCASE")]
pub enum Command<'a> {
    Disconnect { session_id: &'a str },
    Shutdown,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "UPPERCASE")]
pub enum Event {
    Token {
        token: String,
    },
    Connected {
        session_id: String,
        #[serde(default)]
        port: Option<u16>,
        #[serde(default)]
        addr: Option<String>,
        #[serde(default)]
        tier: Option<String>,
    },
    Disconnect {
        session_id: String,
    },
    List {
        #[serde(default)]
        sessions: Vec<String>,
    },
    Error {
        error: String,
    },
    Shutdown,
}

pub fn encode(command: &Command<'_>) -> String {
    serde_json::to_string(command).expect("control commands always serialize")
}

pub fn decode(line: &str) -> serde_json::Result<Event> {
    serde_json::from_str(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_encode_as_backend_json() {
        assert_eq!(encode(&Command::Shutdown), r#"{"action":"SHUTDOWN"}"#);
        assert_eq!(
            encode(&Command::Disconnect { session_id: "abc" }),
            r#"{"action":"DISCONNECT","session_id":"abc"}"#
        );
    }

    #[test]
    fn events_decode_from_backend_json() {
        let event = decode(r#"{"action":"CONNECTED","session_id":"s","port":8080,"tier":"punch"}"#);
        assert!(matches!(
            event,
            Ok(Event::Connected { port: Some(8080), tier: Some(ref tier), .. }) if tier == "punch"
        ));
        assert!(decode(r#"{"action":"BOGUS"}"#).is_err());
        assert!(decode("not json").is_err());
    }
}
