//! Transmission RPC from the UI: reqwest needs a Tokio reactor, GPUI has its own
//! executor. Every RPC runs on one shared Tokio runtime; the UI awaits the JoinHandle
//! (a JoinHandle can be awaited from any executor).

use std::future::Future;
use std::sync::LazyLock;
use torrenter_core::config::transmission_url;
use torrenter_core::transmission::TransmissionClient;

pub static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Tokio runtime")
});

/// Run `fut` on the Tokio runtime and wait for it from the UI
pub async fn run<F>(fut: F) -> Option<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match RUNTIME.spawn(fut).await {
        Ok(output) => Some(output),
        Err(e) => {
            eprintln!("❌ Tokio task failed: {}", e);
            None
        }
    }
}

/// One RPC call with the shared client (keeps the session ID); error as text
pub async fn call<T, F, Fut>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(TransmissionClient) -> Fut + Send + 'static,
    Fut: Future<Output = (TransmissionClient, anyhow::Result<T>)> + Send + 'static,
{
    run(async move {
        let url = transmission_url();
        let client = torrenter_core::get_transmission_client(&url).map_err(|e| e.to_string())?;
        let (client, result) = f(client).await;
        if let Some(sid) = &client.session_id {
            torrenter_core::update_client_session_id(&url, sid.clone());
        }
        result.map_err(|e| e.to_string())
    })
    .await
    .unwrap_or_else(|| Err("The request was cancelled".into()))
}
