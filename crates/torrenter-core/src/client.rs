//! One shared Transmission client (keeps the session ID between requests).

use crate::transmission::TransmissionClient;
use std::sync::{LazyLock, Mutex};

static TRANSMISSION_CLIENT: LazyLock<Mutex<Option<TransmissionClient>>> = LazyLock::new(|| Mutex::new(None));

/// Client for `url` (a copy of the shared one; a new one when the URL changed)
pub fn get_transmission_client(url: &str) -> anyhow::Result<TransmissionClient> {
    let mut client_opt = TRANSMISSION_CLIENT.lock().unwrap();
    if let Some(ref client) = *client_opt {
        if client.url == url {
            return Ok(client.clone());
        }
    }
    let new_client = TransmissionClient::new(url)?;
    *client_opt = Some(new_client.clone());
    Ok(new_client)
}

/// Remember the session ID a copy of the client received (409 response)
pub fn update_client_session_id(url: &str, session_id: String) {
    let mut client_opt = TRANSMISSION_CLIENT.lock().unwrap();
    if let Some(ref mut client) = *client_opt {
        if client.url == url {
            client.session_id = Some(session_id);
        }
    }
}
