// Global variable to track if we started the daemon
static mut DAEMON_STARTED_BY_US: bool = false;

pub fn ensure_daemon_running() -> anyhow::Result<()> {
    println!("🔍 Checking if transmission-daemon is running...");

    let output = std::process::Command::new("pgrep")
        .arg("-f")
        .arg("transmission-daemon")
        .output();

    match output {
        Ok(output) if output.status.success() && !output.stdout.is_empty() => {
            println!("✅ Transmission daemon process found");

            // Proveri da li stvarno odgovara na RPC
            if is_daemon_responsive() {
                println!("✅ Daemon is responding");
                Ok(())
            } else {
                println!("⚠️ Daemon process exists but not responding");
                Err(anyhow::anyhow!(
                    "Transmission daemon not responding. Try Reconnect to fix this issue."
                ))
            }
        }
        _ => {
            println!("❌ Transmission daemon not running, starting it...");

            let start_result = std::process::Command::new("transmission-daemon")
                .arg("--foreground")
                .arg("--log-info")
                .spawn();

            match start_result {
                Ok(child) => {
                    println!("🚀 Started transmission-daemon (PID: {})", child.id());
                    unsafe {
                        DAEMON_STARTED_BY_US = true;
                    }

                    std::thread::sleep(std::time::Duration::from_millis(1000));
                    println!("✅ Transmission daemon started successfully");
                    Ok(())
                }
                Err(e) => {
                    let error_msg = format!("Failed to start transmission-daemon: {}", e);
                    eprintln!("❌ {}", error_msg);
                    Err(anyhow::anyhow!(error_msg))
                }
            }
        }
    }
}

fn is_daemon_responsive() -> bool {
    let client = reqwest::blocking::Client::new();
    let result = client
        .post("http://localhost:9091/transmission/rpc")
        .timeout(std::time::Duration::from_secs(2))
        .json(&serde_json::json!({
            "method": "session-get",
            "arguments": {},
            "tag": 1
        }))
        .send();

    match result {
        Ok(response) => response.status() == 409 || response.status().is_success(),
        Err(_) => false,
    }
}

pub fn stop_daemon_if_started_by_us() {
    let started_by_us = unsafe { DAEMON_STARTED_BY_US };
    println!("🔍 Checking if we should stop daemon... DAEMON_STARTED_BY_US = {}", started_by_us);

    unsafe {
        if DAEMON_STARTED_BY_US {
            println!("🛑 Stopping transmission-daemon...");

            let result = std::process::Command::new("pkill")
                .arg("-f")
                .arg("transmission-daemon")
                .output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        println!("✅ Transmission daemon stopped");
                    } else {
                        println!("⚠️ pkill returned non-zero exit code");
                    }
                    // Give daemon time to cleanup
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                Err(e) => eprintln!("❌ Failed to stop daemon: {}", e),
            }

            DAEMON_STARTED_BY_US = false;
        } else {
            println!("ℹ️ Daemon was not started by us, leaving it running");
        }
    }
}
