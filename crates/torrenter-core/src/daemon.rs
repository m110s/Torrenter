// Upravljanje transmission-daemon procesom.
//
// Start:
//   1. Probaj RPC direktno — ako daemon već odgovara, koristi ga (bez pgrep-a).
//   2. Ako je daemon iz PRETHODNOG pokretanja još u gašenju (pid fajl), sačekaj da izađe.
//   3. Pokreni daemon i proveravaj RPC na svakih 50ms dok ne odgovori
//      (umesto fiksnog sleep-a) — tipično ~200ms.
//
// Gašenje:
//   - SIGTERM samo NAŠEM daemonu (po PID-u), nikad `pkill -f`.
//   - Ne čekamo da daemon završi (resume fajlovi + tracker announce mogu trajati sekundama);
//     PID ostaje u pid fajlu pa sledeći start sačeka da se stari daemon ugasi.
//   - Windows nema SIGTERM: naš daemon (sopstveni port i config-dir) se gasi preko RPC
//     `session-close`, a TerminateProcess samo kad ne odgovara (Reconnect).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Dok nov daemon radi, čekamo ga: posle paljenja računara sa diskovima koji spavaju prvi
// odgovor stigne tek posle 10-ak sekundi (izmereno), na slabom laptopu i kasnije
const READY_TIMEOUT: Duration = Duration::from_secs(90);
// Transmission pri gašenju čeka "stopped" announce ka trackerima (do ~15-20s kod mrtvih trackera)
const STALE_EXIT_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
// Pri Reconnect-u i izlazu: daemon koji čeka disk odgovori tek kad disk završi
const PATIENT_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_SPAWN_ATTEMPTS: u32 = 5;

/// PID daemona koji smo MI pokrenuli (u ovom ili prethodnom pokretanju aplikacije).
static OWNED_DAEMON_PID: Mutex<Option<u32>> = Mutex::new(None);

/// true dok čekamo da se daemon iz prethodnog pokretanja ugasi (UI prikazuje poruku)
pub static WAITING_FOR_OLD_DAEMON: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// true od izlaska iz aplikacije: osvežavanje u toku ne sme ponovo da pokrene daemon
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sprečava da startup i Reconnect istovremeno pokreću daemon.
static ENSURE_LOCK: Mutex<()> = Mutex::new(());

/// Adresa iz config-a (Preferences → Transmission URL)
fn rpc_url_string() -> String {
    crate::config::transmission_url()
}

/// Lokalni daemon pokrećemo samo ako adresa pokazuje na ovaj računar
pub fn is_local_url(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', ':'])
        .next()
        .unwrap_or("");
    // "[" = IPv6 adresa tipa [::1]:9091
    matches!(host, "localhost" | "127.0.0.1" | "[")
}

fn pid_file() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("torrenter").join("daemon.pid"))
}

fn write_pid_file(pid: u32) {
    if let Some(path) = pid_file() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, pid.to_string()) {
            eprintln!("⚠️ Could not write daemon pid file: {}", e);
        }
    }
}

fn read_pid_file() -> Option<u32> {
    let path = pid_file()?;
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn remove_pid_file() {
    if let Some(path) = pid_file() {
        let _ = std::fs::remove_file(path);
    }
}

fn wait_until_dead(pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        os::reap(pid);
        if !os::is_daemon_process_alive(pid) {
            break;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    true
}

fn http_client(timeout: Duration) -> reqwest::blocking::Client {
    let builder = reqwest::blocking::Client::builder().timeout(timeout);
    #[cfg(windows)]
    let builder = builder.resolve("localhost", crate::client::LOCALHOST);
    builder.build().unwrap_or_else(|_| reqwest::blocking::Client::new())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Probe {
    Answers,
    /// Prima veze, ali ne stiže da odgovori (čeka disk): radi, ne dirati ga
    Busy,
    Down,
}

/// Proveri da li daemon odgovara na RPC. Usput sačuva session ID iz 409 odgovora
/// u globalni klijent — prvi pravi zahtev onda ne mora da prolazi kroz 409 krug.
fn probe_rpc(http: &reqwest::blocking::Client) -> Probe {
    let rpc_url = rpc_url_string();
    let result = http
        .post(&rpc_url)
        .json(&serde_json::json!({ "method": "session-get", "arguments": {}, "tag": 1 }))
        .send();

    match result {
        Ok(response) => {
            let status = response.status();
            if status == 409 {
                if let Some(sid) = response
                    .headers()
                    .get("X-Transmission-Session-Id")
                    .and_then(|v| v.to_str().ok())
                {
                    if crate::client::get_transmission_client(&rpc_url).is_ok() {
                        crate::client::update_client_session_id(&rpc_url, sid.to_string());
                    }
                }
            }
            if status == 409 || status.is_success() { Probe::Answers } else { Probe::Down }
        }
        Err(e) if e.is_timeout() && accepts_connections(&rpc_url) => Probe::Busy,
        Err(_) => Probe::Down,
    }
}

/// Sistem prima veze umesto procesa koji je zauzet, a odbija ih čim proces ne postoji
fn accepts_connections(url: &str) -> bool {
    use std::net::ToSocketAddrs;
    let Some(host_port) = url.split("://").nth(1).and_then(|r| r.split('/').next()) else { return false };
    let host_port = if rpc_port(url).is_some() { host_port.to_string() } else { format!("{host_port}:80") };
    let Ok(addresses) = host_port.to_socket_addrs() else { return false };
    let mut addresses: Vec<_> = addresses.collect();
    addresses.sort_by_key(|a| a.is_ipv6());
    // Na ovom računaru se veza prima odmah; Windows zatvoren port odbija tek posle 2 s
    let (count, timeout) = if is_local_url(url) { (1, Duration::from_millis(200)) } else { (addresses.len(), PROBE_TIMEOUT) };
    addresses.iter().take(count).any(|a| std::net::TcpStream::connect_timeout(a, timeout).is_ok())
}

/// Naš daemon se ugasio sam od sebe (pao je), pa ga treba ponovo pokrenuti
pub fn died() -> bool {
    if CLOSING.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let Some(pid) = *OWNED_DAEMON_PID.lock().unwrap() else { return false };
    os::reap(pid);
    !os::is_daemon_process_alive(pid)
}

/// Port iz RPC adrese (http://localhost:9092/… → 9092)
fn rpc_port(url: &str) -> Option<u16> {
    let host_port = url.split("://").nth(1)?.split('/').next()?;
    host_port.rsplit_once(':')?.1.parse().ok()
}

fn spawn_daemon() -> anyhow::Result<std::process::Child> {
    let mut cmd = os::daemon_command();
    cmd.arg("--foreground").arg("--log-level=info");
    // Daemon sluša na portu iz podešavanja aplikacije (ranije uvek svoj podrazumevani 9091)
    if let Some(port) = rpc_port(&rpc_url_string()) {
        cmd.arg("--port").arg(port.to_string());
    }
    cmd
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to start transmission-daemon: {}", e))
}

/// Blokirajuće — pozivati SAMO iz pozadinskog threada, nikad sa GTK main threada.
/// Vraća Ok čim daemon odgovara na RPC.
pub fn ensure_daemon_running() -> anyhow::Result<()> {
    let _guard = ENSURE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_running()
}

/// Pod `ENSURE_LOCK`-om
fn ensure_running() -> anyhow::Result<()> {
    let started = Instant::now();
    let http = http_client(PROBE_TIMEOUT);

    // 1. Daemon već radi? (Zauzet daemon takođe radi: osvežavanje će sačekati odgovor)
    if probe_rpc(&http) != Probe::Down {
        // Ako je to daemon koji smo mi pokrenuli ranije (npr. app je pala), preuzmi ga
        if let Some(pid) = read_pid_file() {
            if os::is_daemon_process_alive(pid) {
                *OWNED_DAEMON_PID.lock().unwrap() = Some(pid);
                println!("✅ Adopted transmission-daemon from previous run (PID: {})", pid);
            } else {
                remove_pid_file();
            }
        }
        println!("✅ Transmission daemon is running ({} ms)", started.elapsed().as_millis());
        return Ok(());
    }

    // Udaljeni Transmission (druga mašina) — ne pokrećemo lokalni daemon
    let url = rpc_url_string();
    if !is_local_url(&url) {
        return Err(anyhow::anyhow!("Transmission at {} is not reachable", url));
    }

    // 2. Daemon iz prethodnog pokretanja se još gasi? Sačekaj ga
    //    (u suprotnom novi daemon ne može da zauzme port / čita nedovršene resume fajlove).
    if let Some(pid) = read_pid_file() {
        if os::is_daemon_process_alive(pid) {
            println!("⏳ Waiting for previous transmission-daemon (PID: {}) to exit...", pid);
            WAITING_FOR_OLD_DAEMON.store(true, std::sync::atomic::Ordering::SeqCst);
            let waited = Instant::now();
            if wait_until_dead(pid, STALE_EXIT_TIMEOUT) {
                println!("✅ Previous daemon exited after {} ms", waited.elapsed().as_millis());
            } else {
                eprintln!("⚠️ Previous daemon still running after {:?}", STALE_EXIT_TIMEOUT);
            }
            WAITING_FOR_OLD_DAEMON.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        remove_pid_file();
    }

    // 3. Pokreni daemon i čekaj da odgovori na RPC
    println!("🚀 Starting transmission-daemon...");
    let deadline = Instant::now() + READY_TIMEOUT;
    let mut attempts = 1;
    let mut child = spawn_daemon()?;

    loop {
        if probe_rpc(&http) != Probe::Down {
            // Da li odgovara NAŠ daemon? (možda je neki drugi u međuvremenu zauzeo port)
            match child.try_wait() {
                Ok(None) => {
                    let pid = child.id();
                    *OWNED_DAEMON_PID.lock().unwrap() = Some(pid);
                    write_pid_file(pid);
                    println!(
                        "✅ Transmission daemon ready (PID: {}) in {} ms",
                        pid,
                        started.elapsed().as_millis()
                    );
                    keep_file_names();
                }
                _ => println!("✅ Another transmission-daemon is responding, using it"),
            }
            return Ok(());
        }

        // Naš daemon je izašao pre nego što je odgovorio (npr. port još zauzet) — probaj ponovo
        if let Ok(Some(status)) = child.try_wait() {
            if attempts >= MAX_SPAWN_ATTEMPTS || Instant::now() >= deadline {
                return Err(anyhow::anyhow!(
                    "transmission-daemon exited ({}) before accepting RPC requests",
                    status
                ));
            }
            eprintln!("⚠️ transmission-daemon exited early ({}), retrying...", status);
            std::thread::sleep(Duration::from_millis(300));
            attempts += 1;
            child = spawn_daemon()?;
            continue;
        }

        if Instant::now() >= deadline {
            // Daemon živi ali ne odgovara — zapamti ga da bismo ga ugasili pri izlazu
            let pid = child.id();
            *OWNED_DAEMON_PID.lock().unwrap() = Some(pid);
            write_pid_file(pid);
            return Err(anyhow::anyhow!(
                "Transmission daemon not responding. Try Reconnect to fix this issue."
            ));
        }

        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Reconnect. Daemon koji odgovara se ne dira; koji ni posle 10 s ne odgovori se gasi (SIGTERM,
/// pa SIGKILL tek ako ne izađe) i pokreće ponovo. Blokirajuće — pozivati iz pozadinskog threada.
pub fn reconnect() -> anyhow::Result<()> {
    let _guard = ENSURE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if probe_rpc(&http_client(PATIENT_TIMEOUT)) == Probe::Answers {
        println!("✅ Daemon is already working fine");
        return Ok(());
    }
    if !is_local_url(&rpc_url_string()) {
        return ensure_running();
    }
    println!("⚠️ Daemon not responding, restarting it...");
    let mut pids: Vec<u32> = Vec::new();
    if let Some(pid) = OWNED_DAEMON_PID.lock().unwrap().take() {
        pids.push(pid);
    }
    // Daemon koji nije naš a ne odgovara (blokira port) — po imenu procesa iz /proc,
    // ne `pkill -f` (koji hvata svaki proces sa tim tekstom u komandnoj liniji)
    for pid in os::find_daemon_pids() {
        if !pids.contains(&pid) {
            pids.push(pid);
        }
    }

    if cfg!(windows) && !pids.is_empty() {
        close_daemon_via_rpc();
    }
    for &pid in &pids {
        println!("🛑 Stopping transmission-daemon (PID: {})...", pid);
        os::terminate(pid);
    }
    for &pid in &pids {
        // Snima resume podatke na isti spori disk: bez njih bi posle proveravao sve torrente
        if !wait_until_dead(pid, STALE_EXIT_TIMEOUT) {
            eprintln!("⚠️ Daemon {} did not exit, killing it", pid);
            os::kill(pid);
            wait_until_dead(pid, Duration::from_secs(2));
        }
    }
    remove_pid_file();

    ensure_running()
}

/// U Flatpak-u i na Windows-u je daemon na podrazumevanoj adresi (port 9092, sopstveni
/// config-dir) uvek "naš" — i kad je ostao iz prethodnog pokretanja koje je palo (u Flatpak-u
/// njegov PID važi samo u tom, starom sandbox-u)
fn is_own_bundled_daemon() -> bool {
    (cfg!(windows) || std::path::Path::new("/.flatpak-info").exists())
        && rpc_url_string() == crate::config::default_transmission_url()
}

/// Jedan RPC bez Tokio-a (daemon se pokreće i gasi iz obične niti)
fn send_rpc(method: &str, arguments: serde_json::Value) {
    let http = http_client(PATIENT_TIMEOUT);
    let url = rpc_url_string();
    let body = serde_json::json!({ "method": method, "arguments": arguments, "tag": 2 });
    let Ok(first) = http.post(&url).json(&body).send() else { return };
    // Prvi zahtev obično dobije 409 + session ID
    let sid = first
        .headers()
        .get("X-Transmission-Session-Id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if first.status() == 409 {
        if let Some(sid) = sid {
            let _ = http.post(&url).header("X-Transmission-Session-Id", sid).json(&body).send();
        }
    }
}

/// Ugasi daemon preko RPC-a (`session-close`) — ne zavisi od PID-a
fn close_daemon_via_rpc() {
    send_rpc("session-close", serde_json::json!({}));
    println!("🛑 Asked transmission-daemon to close (session-close)");
}

/// Nedovršeni fajlovi bez „.part“ u imenu: na Windows-u i iz Flatpak-a sistem bira plejer po
/// imenu fajla, pa Play ne bi mogao da pusti film koji se još preuzima. Na Linuxu izvan
/// Flatpak-a plejer biramo sami, pa se podešavanja korisnikovog daemona ne diraju.
fn keep_file_names() {
    if is_own_bundled_daemon() {
        send_rpc("session-set", serde_json::json!({ "rename-partial-files": false }));
    }
}

/// Pozvati pri izlazu iz aplikacije. Gasi samo naš daemon i NE čeka —
/// daemon sam završava snimanje (pid fajl ostaje za sledeći start).
pub fn stop_daemon_if_started_by_us() {
    CLOSING.store(true, std::sync::atomic::Ordering::SeqCst);
    match OWNED_DAEMON_PID.lock().unwrap().take() {
        Some(_) if cfg!(windows) => close_daemon_via_rpc(),
        Some(pid) if os::is_daemon_process_alive(pid) => {
            println!("🛑 Sending SIGTERM to transmission-daemon (PID: {})", pid);
            os::terminate(pid);
        }
        Some(_) => remove_pid_file(),
        None if is_own_bundled_daemon() => close_daemon_via_rpc(),
        None => println!("ℹ️ Daemon was not started by us, leaving it running"),
    }
}

#[cfg(unix)]
mod os {
    /// Da li proces sa datim PID-om postoji, nije zombie i jeste transmission-daemon.
    pub fn is_daemon_process_alive(pid: u32) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{}/stat", pid)) else {
            return false;
        };
        // Format: "pid (comm) state ..." — comm može sadržati razmake, pa tražimo poslednju ')'
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else {
            return false;
        };
        let comm = &stat[open + 1..close];
        let state = stat[close + 1..].trim_start().chars().next().unwrap_or('X');
        // /proc comm je skraćen na 15 karaktera: "transmission-da"
        comm.starts_with("transmission-d") && state != 'Z' && state != 'X'
    }

    /// Svi živi transmission-daemon procesi trenutnog korisnika.
    pub fn find_daemon_pids() -> Vec<u32> {
        let uid = unsafe { libc::getuid() };
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
            .filter(|&pid| {
                use std::os::unix::fs::MetadataExt;
                std::fs::metadata(format!("/proc/{}", pid))
                    .map(|m| m.uid() == uid)
                    .unwrap_or(false)
                    && is_daemon_process_alive(pid)
            })
            .collect()
    }

    /// Ako je naš child — pokupi ga da ne ostane zombie (za tuđi proces vraća ECHILD, bezopasno)
    pub fn reap(pid: u32) {
        unsafe {
            libc::waitpid(pid as libc::pid_t, std::ptr::null_mut(), libc::WNOHANG);
        }
    }

    pub fn terminate(pid: u32) {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }

    pub fn kill(pid: u32) {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }

    pub fn daemon_command() -> std::process::Command {
        std::process::Command::new("transmission-daemon")
    }
}

#[cfg(windows)]
mod os {
    use std::path::PathBuf;
    use winapi::shared::minwindef::{DWORD, FALSE};
    use winapi::um::handleapi::{CloseHandle, INVALID_HANDLE_VALUE};
    use winapi::um::processthreadsapi::{GetExitCodeProcess, OpenProcess, TerminateProcess};
    use winapi::um::tlhelp32::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use winapi::um::winnt::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};

    const STILL_ACTIVE: DWORD = 259;
    const DAEMON_EXE: &str = "transmission-daemon.exe";

    /// Imena svih procesa (PID → ime .exe fajla)
    fn processes() -> Vec<(u32, String)> {
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    out.push((entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..len])));
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out
    }

    pub fn is_daemon_process_alive(pid: u32) -> bool {
        let running = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
            if handle.is_null() {
                return false;
            }
            let mut code: DWORD = 0;
            let ok = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE;
            CloseHandle(handle);
            ok
        };
        // PID se na Windows-u brzo ponovo koristi — proveri i ime procesa
        running && processes().iter().any(|(p, name)| *p == pid && name.eq_ignore_ascii_case(DAEMON_EXE))
    }

    pub fn find_daemon_pids() -> Vec<u32> {
        processes()
            .into_iter()
            .filter(|(_, name)| name.eq_ignore_ascii_case(DAEMON_EXE))
            .map(|(pid, _)| pid)
            .collect()
    }

    pub fn reap(_pid: u32) {}

    /// Nema blagog gašenja po PID-u (to radi RPC session-close) — ovde ništa
    pub fn terminate(_pid: u32) {}

    pub fn kill(pid: u32) {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, FALSE, pid);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }

    /// transmission-daemon.exe: `bin\` pored aplikacije (instalacija), pored aplikacije,
    /// Program Files\Transmission, pa PATH. Sopstveni config-dir (%LOCALAPPDATA%\torrenter\
    /// transmission) — ne deli torrente sa instaliranim Transmission-om.
    pub fn daemon_command() -> std::process::Command {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = &exe_dir {
            candidates.push(dir.join("bin").join(DAEMON_EXE));
            candidates.push(dir.join(DAEMON_EXE));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(pf).join("Transmission").join(DAEMON_EXE));
        }
        let program = candidates.into_iter().find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(DAEMON_EXE));

        let mut cmd = std::process::Command::new(program);
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(dir) = super::daemon_config_dir() {
            let _ = std::fs::create_dir_all(&dir);
            cmd.arg("--config-dir").arg(dir);
        }
        cmd
    }
}

/// Config folder našeg daemona na Windows-u (torrenti, resume, settings.json)
pub fn daemon_config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        dirs::data_local_dir().map(|d| d.join("torrenter").join("transmission"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{accepts_connections, rpc_port};

    /// A busy daemon does not answer, but the system still accepts connections for it
    #[test]
    fn busy_or_down() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://localhost:{}/transmission/rpc", silent.local_addr().unwrap().port());
        assert!(accepts_connections(&url));
        drop(silent);
        assert!(!accepts_connections(&url));
    }

    #[test]
    fn port_from_rpc_url() {
        assert_eq!(rpc_port("http://localhost:9092/transmission/rpc"), Some(9092));
        assert_eq!(rpc_port("http://127.0.0.1:9091/transmission/rpc"), Some(9091));
        assert_eq!(rpc_port("http://[::1]:9093/transmission/rpc"), Some(9093));
        assert_eq!(rpc_port("http://localhost/transmission/rpc"), None);
    }
}
