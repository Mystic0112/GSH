use std::net::SocketAddr;

use gsh_link::{PairingTicket, TicketError};
use iroh::{EndpointAddr, EndpointId, SecretKey};
use serde::{Deserialize, Serialize};

use crate::{ClientError, Failure};

const MAX_STORED_BYTES: usize = 2048;

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct PairingInfo {
    pub node_id: String,
    pub addresses: Vec<String>,
    pub expires_at: u64,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SecureStoreError {
    #[error("SecureStoreUnavailable")]
    Unavailable,
}

#[uniffi::export(with_foreign)]
pub trait SecureStore: Send + Sync {
    fn load(&self) -> Result<Option<Vec<u8>>, SecureStoreError>;
    fn save(&self, value: Vec<u8>) -> Result<(), SecureStoreError>;
    fn delete(&self) -> Result<(), SecureStoreError>;
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Device {
    host: EndpointId,
    addresses: Vec<SocketAddr>,
    key: [u8; 32],
}

impl Device {
    pub(crate) fn load(store: &dyn SecureStore) -> Result<Option<Self>, Failure> {
        let bytes = store.load().map_err(|_| Failure::SecureStorage)?;
        bytes
            .map(|bytes| {
                if bytes.len() > MAX_STORED_BYTES {
                    return Err(Failure::SecureStorage);
                }
                let device: Self =
                    serde_json::from_slice(&bytes).map_err(|_| Failure::SecureStorage)?;
                if device.addresses.len() > 8 {
                    return Err(Failure::SecureStorage);
                }
                Ok(device)
            })
            .transpose()
    }

    pub(crate) fn prepare(
        store: &dyn SecureStore,
        ticket: &PairingTicket,
    ) -> Result<Self, Failure> {
        ticket.ensure_valid().map_err(|_| Failure::ExpiredTicket)?;
        let host = ticket.node_id.parse().map_err(|_| Failure::Protocol)?;
        let key = match Self::load(store)? {
            Some(saved) if saved.host == host => saved.key,
            Some(_) => return Err(Failure::AlreadyPairedToAnotherHost),
            None => SecretKey::generate().to_bytes(),
        };
        let device = Self {
            host,
            addresses: ticket.addresses.clone(),
            key,
        };
        let bytes = serde_json::to_vec(&device).map_err(|_| Failure::SecureStorage)?;
        // Save the identity before the host consumes the single-use ticket.
        store.save(bytes).map_err(|_| Failure::SecureStorage)?;
        Ok(device)
    }

    pub(crate) fn address(&self) -> EndpointAddr {
        self.addresses
            .iter()
            .copied()
            .fold(EndpointAddr::new(self.host), EndpointAddr::with_ip_addr)
    }

    pub(crate) fn key(&self) -> SecretKey {
        SecretKey::from_bytes(&self.key)
    }
}

pub(crate) fn parse_ticket(payload: &str) -> Result<PairingTicket, ClientError> {
    let ticket = PairingTicket::decode(payload.trim()).map_err(|_| ClientError::InvalidTicket)?;
    ticket.ensure_valid().map_err(|error| match error {
        TicketError::Expired => ClientError::ExpiredTicket,
        _ => ClientError::InvalidTicket,
    })?;
    Ok(ticket)
}

#[uniffi::export]
pub fn parse_pairing_qr(payload: String) -> Result<PairingInfo, ClientError> {
    let ticket = parse_ticket(&payload)?;
    Ok(PairingInfo {
        node_id: ticket.node_id,
        expires_at: ticket.expires_at,
        addresses: ticket.addresses.iter().map(ToString::to_string).collect(),
    })
}
