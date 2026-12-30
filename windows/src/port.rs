//! Da li je port dostupan spolja (Linux: port_status.rs): zaglavlje Peers taba i red u
//! Preferences › Network. Test pita spoljni server, pa se ishod pamti (`RECHECK`).

use crate::AppView;
use crate::rpc;
use gpui_kit::*;
use std::time::{Duration, Instant};
use torrenter_core::health::Dot;
use torrenter_core::port::{PortStatus, RECHECK};

#[derive(Default)]
pub struct Port {
    pub status: Option<PortStatus>,
    pub checking: bool,
    checked: Option<Instant>,
}

impl Port {
    pub fn text(&self) -> String {
        match self.status {
            _ if self.checking => "Checking port…".to_string(),
            Some(status) => status.text(),
            None => "Port not checked".to_string(),
        }
    }

    /// Boja tačkice; siva dok se proverava
    pub fn dot(&self) -> Dot {
        self.status.filter(|_| !self.checking).and_then(|s| s.open).into()
    }

    pub fn tooltip(&self) -> String {
        self.status.map_or_else(|| "Click to check".to_string(), |s| s.tooltip())
    }
}

impl AppView {
    /// Proveri ako nije skoro provereno
    pub fn check_port_if_old(&mut self, cx: &mut Context<Self>) {
        if self.port.checked.is_none_or(|t| t.elapsed() > RECHECK) {
            self.check_port(cx);
        }
    }

    /// Port ili port forwarding je upravo promenjen: daemon prvo mora da ga otvori
    pub fn check_port_soon(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| this.check_port(cx));
        })
        .detach();
    }

    pub fn check_port(&mut self, cx: &mut Context<Self>) {
        if self.port.checking {
            return;
        }
        self.port.checking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = rpc::call(|mut c| async move {
                let r = PortStatus::check(&mut c).await;
                (c, r)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = &result {
                    eprintln!("⚠️ Port check failed: {}", e);
                }
                // Bez odgovora daemona: sledeća provera ne čeka RECHECK, ali ni svaki tick
                let checked = if result.is_ok() { Some(Instant::now()) } else { Instant::now().checked_sub(RECHECK - Duration::from_secs(30)) };
                this.port = Port { status: result.ok(), checking: false, checked };
                cx.notify();
            });
        })
        .detach();
    }
}
