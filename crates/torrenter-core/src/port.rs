//! Is the listening port reachable from the internet (Peers tab of the Tabs layout and
//! Preferences › Network). The test asks an external server through Transmission, so the
//! result is kept and checked again only after RECHECK or on click.

use crate::transmission::{SessionSettings, TransmissionClient};
use std::time::Duration;

/// Older results are checked again when the Peers tab is shown
pub const RECHECK: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortStatus {
    pub port: u16,
    /// `None` = the test could not be done (no internet, the server did not answer)
    pub open: Option<bool>,
    /// UPnP / NAT-PMP is turned on
    pub forwarding: bool,
}

impl PortStatus {
    pub async fn check(client: &mut TransmissionClient) -> anyhow::Result<PortStatus> {
        let settings = tokio::time::timeout(Duration::from_secs(5), client.get_session_settings())
            .await
            .map_err(|_| anyhow::anyhow!("Transmission did not respond within 5 s"))??;
        Ok(Self::test(client, &settings).await)
    }

    /// The test alone, for a caller that already has the settings
    pub async fn test(client: &mut TransmissionClient, settings: &SessionSettings) -> PortStatus {
        let open = tokio::time::timeout(Duration::from_secs(15), client.port_test()).await.ok().and_then(|r| r.ok());
        PortStatus { port: settings.peer_port, open, forwarding: settings.port_forwarding_enabled }
    }

    /// "Port 51413 open"; the dot before it shows `open`
    pub fn text(&self) -> String {
        let state = match self.open {
            Some(true) => "open",
            Some(false) => "closed",
            None => "not checked",
        };
        format!("Port {} {}", self.port, state)
    }

    /// Properties › Health, where every value has such a mark
    pub fn health_text(&self) -> String {
        let state = match self.open {
            Some(true) => "open ✅",
            Some(false) => "closed ❌",
            None => "not checked",
        };
        format!("{} {}", self.port, state)
    }

    pub fn tooltip(&self) -> String {
        let reach = match self.open {
            Some(true) => "Peers can connect to you from the internet",
            Some(false) => "Peers cannot connect to you, you can only connect to them",
            None => "The port test did not answer",
        };
        format!(
            "{}\nPort forwarding (UPnP / NAT-PMP): {}\nClick to check again",
            reach,
            if self.forwarding { "on" } else { "off" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::PortStatus;

    #[test]
    fn texts() {
        let status = PortStatus { port: 51413, open: Some(true), forwarding: true };
        assert_eq!(status.text(), "Port 51413 open");
        assert_eq!(status.health_text(), "51413 open ✅");
        assert!(status.tooltip().contains("NAT-PMP): on"));
        assert_eq!(PortStatus { open: None, ..status }.text(), "Port 51413 not checked");
    }
}
