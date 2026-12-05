use std::{
    net::SocketAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum TicketError {
    #[error("invalid pairing ticket")]
    Invalid,
    #[error("pairing ticket has expired")]
    Expired,
    #[error("random source failed: {0}")]
    Random(String),
    #[error("ticket encoding failed: {0}")]
    Encoding(#[from] serde_json::Error),
}

/// URL-safe ticket: destination node ID, single-use pairing secret, and expiry.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PairingTicket {
    pub node_id: String,
    pub secret: String,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<SocketAddr>,
}

impl PairingTicket {
    pub fn new(node_id: String, lifetime: Duration) -> Result<Self, TicketError> {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|error| TicketError::Random(error.to_string()))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TicketError::Invalid)?
            .as_secs();
        let expires_at = now
            .checked_add(lifetime.as_secs())
            .ok_or(TicketError::Invalid)?;
        Ok(Self {
            node_id,
            secret: URL_SAFE_NO_PAD.encode(secret),
            expires_at,
            addresses: Vec::new(),
        })
    }

    pub fn encode(&self) -> Result<String, TicketError> {
        Ok(URL_SAFE_NO_PAD.encode(serde_json::to_vec(self)?))
    }

    pub fn decode(encoded: &str) -> Result<Self, TicketError> {
        if encoded.len() > 2048 {
            return Err(TicketError::Invalid);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| TicketError::Invalid)?;
        let ticket: Self = serde_json::from_slice(&bytes).map_err(|_| TicketError::Invalid)?;
        let node_valid = ticket.node_id.parse::<iroh::EndpointId>().is_ok();
        let secret_valid = URL_SAFE_NO_PAD
            .decode(&ticket.secret)
            .is_ok_and(|secret| secret.len() == 32);
        if !node_valid || !secret_valid || ticket.expires_at == 0 || ticket.addresses.len() > 8 {
            return Err(TicketError::Invalid);
        }
        Ok(ticket)
    }

    pub fn ensure_valid(&self) -> Result<(), TicketError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TicketError::Invalid)?
            .as_secs();
        if self.expires_at <= now {
            return Err(TicketError::Expired);
        }
        Ok(())
    }
}

pub(crate) fn secret_matches(expected: &str, received: &str) -> bool {
    let mut difference = expected.len() ^ received.len();
    for (left, right) in expected
        .bytes()
        .chain(std::iter::repeat(0))
        .zip(received.bytes().chain(std::iter::repeat(0)))
        .take(expected.len().max(received.len()))
    {
        difference |= usize::from(left ^ right);
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_round_trips_url_safe_encoding() {
        let ticket = PairingTicket::new(
            iroh::SecretKey::generate().public().to_string(),
            Duration::from_secs(60),
        )
        .unwrap();
        let encoded = ticket.encode().unwrap();
        let decoded = PairingTicket::decode(&encoded).unwrap();
        assert_eq!(decoded.node_id, ticket.node_id);
        assert_eq!(decoded.secret, ticket.secret);
        assert!(!encoded.contains('='));
        assert!(!encoded.contains('+'));
        assert!(!encoded.contains('/'));
    }

    #[test]
    fn ticket_expiry_is_checked() {
        let ticket = PairingTicket {
            node_id: iroh::SecretKey::generate().public().to_string(),
            secret: URL_SAFE_NO_PAD.encode([1u8; 32]),
            expires_at: 1,
            addresses: Vec::new(),
        };
        assert!(matches!(ticket.ensure_valid(), Err(TicketError::Expired)));
    }
}
