use shared::{
    DEFAULT_PORT, DEFAULT_TUN_GATEWAY, DEFAULT_TUN_IP, DEFAULT_TUN_MTU, DEFAULT_TUN_NETMASK,
    Direction, KEY_LEN, Message, ReplayTracker, TunnelCipher, open_message, parse_ipv4_endpoints,
    seal_message,
};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::mem::size_of;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub use shared::parse_key_hex;

/// Embedded Wintun driver binary (single canonical copy for both CLI and GUI).
pub const WINTUN_DLL: &[u8] = include_bytes!("../wintun.dll");
pub const ADAPTER_NAME: &str = "Xvpn";
pub const DEFAULT_DNS: &str = "8.8.8.8";

#[derive(Debug, Clone)]
pub struct VpnConfig {
    pub server: String,
    pub port: u16,
    pub tun_ip: Ipv4Addr,
    pub tun_netmask: Ipv4Addr,
    pub tun_gateway: Ipv4Addr,
    pub dns_server: Ipv4Addr,
    pub mtu: u16,
    pub psk: [u8; KEY_LEN],
}

impl VpnConfig {
    pub fn with_server_and_psk(server: impl Into<String>, psk: [u8; KEY_LEN]) -> Self {
        Self {
            server: server.into(),
            port: DEFAULT_PORT,
            tun_ip: DEFAULT_TUN_IP.parse().expect("valid default tun_ip"),
            tun_netmask: DEFAULT_TUN_NETMASK
                .parse()
                .expect("valid default tun_netmask"),
            tun_gateway: DEFAULT_TUN_GATEWAY
                .parse()
                .expect("valid default tun_gateway"),
            dns_server: DEFAULT_DNS.parse().expect("valid default dns"),
            mtu: DEFAULT_TUN_MTU,
            psk,
        }
    }
}

/// Active VPN tunnel handle. Stops worker threads and cleans up routes/DNS on `stop()` or drop.
pub struct VpnHandle {
    running: Arc<AtomicBool>,
    session: Arc<wintun::Session>,
    tx_thread: Option<JoinHandle<()>>,
    rx_thread: Option<JoinHandle<()>>,
    server_ip: String,
    cleaned_up: bool,
}

impl VpnHandle {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn stop(&mut self) {
        if self.cleaned_up {
            return;
        }
        self.cleaned_up = true;
        self.running.store(false, Ordering::SeqCst);

        // Unblock Wintun receive_blocking() immediately.
        let _ = self.session.shutdown();

        if let Some(handle) = self.tx_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.rx_thread.take() {
            let _ = handle.join();
        }

        cleanup_routes(&self.server_ip);
    }
}

impl Drop for VpnHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

// ─── Saved Config (exe-relative) ─────────────────────────────────

fn exe_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default()
}

pub fn server_config_path() -> PathBuf {
    exe_dir().join("server.txt")
}

pub fn psk_config_path() -> PathBuf {
    exe_dir().join("psk.txt")
}

pub fn load_saved_server() -> Option<String> {
    let contents = fs::read_to_string(server_config_path()).ok()?;
    let trimmed = contents.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn validate_server_input(server: &str) -> Result<String, String> {
    let trimmed = server.trim();
    if trimmed.is_empty() {
        return Err("Server IP or domain cannot be empty.".into());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Server IP or domain cannot contain whitespace or control characters.".into());
    }
    Ok(trimmed.to_string())
}

pub fn save_server(server: &str) -> Result<PathBuf, String> {
    let valid = validate_server_input(server)?;
    let path = server_config_path();
    fs::write(&path, &valid).map_err(|e| format!("Failed to save server.txt: {}", e))?;
    Ok(path)
}

pub fn load_saved_psk_hex() -> Option<String> {
    let contents = fs::read_to_string(psk_config_path()).ok()?;
    let trimmed = contents.trim();
    if parse_key_hex(trimmed).is_ok() {
        Some(trimmed.to_lowercase())
    } else {
        None
    }
}

pub fn save_psk_hex(hex: &str) -> Result<PathBuf, String> {
    let _ = parse_key_hex(hex).map_err(|e| e.to_string())?;
    let normalized = hex.trim().to_lowercase();
    let path = psk_config_path();
    fs::write(&path, &normalized).map_err(|e| format!("Failed to save psk.txt: {}", e))?;
    Ok(path)
}

// ─── Admin Elevation & Console (Windows API) ─────────────────────

pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Quotes a single Windows command-line argument safely per CommandLineToArgvW rules.
fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(ch);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Relaunches the current executable with UAC elevation using `ShellExecuteW` (no shell/PowerShell).
pub fn elevate_self() -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    const SW_SHOWNORMAL: i32 = 1;
    let exe = env::current_exe().map_err(|e| format!("Failed to get current exe path: {}", e))?;
    let args_joined = env::args()
        .skip(1)
        .map(|a| quote_windows_arg(&a))
        .collect::<Vec<_>>()
        .join(" ");

    let verb = to_wide_null(OsStr::new("runas"));
    let file = to_wide_null(exe.as_os_str());
    let params = to_wide_null(OsStr::new(&args_joined));
    let param_ptr = if args_joined.is_empty() {
        std::ptr::null()
    } else {
        params.as_ptr()
    };

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            param_ptr,
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    if (result as isize) <= 32 {
        return Err(format!(
            "Elevation failed or was cancelled (ShellExecuteW code {}).",
            result as isize
        ));
    }
    Ok(())
}

/// Enables ANSI escape sequence processing on Windows stdout.
pub fn enable_virtual_terminal() {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };

    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            return;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

// ─── Wintun DLL Extraction (verified byte-for-byte) ──────────────

fn wintun_dll_path() -> PathBuf {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    base.join("Xvpn").join("wintun.dll")
}

pub fn extract_wintun_dll() -> Result<PathBuf, String> {
    let dll_path = wintun_dll_path();
    if let Some(parent) = dll_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create DLL directory {:?}: {}", parent, e))?;
    }

    let matches_embedded = fs::read(&dll_path)
        .map(|existing| existing == WINTUN_DLL)
        .unwrap_or(false);

    if !matches_embedded {
        let tmp_path = dll_path.with_extension("dll.tmp");
        fs::write(&tmp_path, WINTUN_DLL)
            .map_err(|e| format!("Failed to write Wintun DLL: {}", e))?;
        if dll_path.exists() {
            let _ = fs::remove_file(&dll_path);
        }
        fs::rename(&tmp_path, &dll_path)
            .map_err(|e| format!("Failed to finalize Wintun DLL: {}", e))?;
    }

    Ok(dll_path)
}

// ─── Routing & DNS Helpers ───────────────────────────────────────

fn run_cmd(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run '{}': {}", program, e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(format!("{} {} failed: {}", program, args.join(" "), detail));
    }
    Ok(())
}

fn find_default_ipv4_gateway() -> Result<Option<Ipv4Addr>, String> {
    let output = Command::new("route")
        .args(["print", "-4", "0.0.0.0"])
        .output()
        .map_err(|e| format!("Failed to run 'route print': {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_default_gateway(&stdout))
}

pub fn parse_default_gateway(route_print_output: &str) -> Option<Ipv4Addr> {
    for line in route_print_output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0] == "0.0.0.0" && parts[1] == "0.0.0.0" {
            if let Ok(gw) = parts[2].parse::<Ipv4Addr>() {
                return Some(gw);
            }
        }
    }
    None
}

pub fn cleanup_routes(server_ip: &str) {
    let iface_arg = format!("interface={}", ADAPTER_NAME);
    let _ = Command::new("netsh")
        .args([
            "interface",
            "ipv4",
            "delete",
            "route",
            "0.0.0.0/1",
            &iface_arg,
        ])
        .output();
    let _ = Command::new("netsh")
        .args([
            "interface",
            "ipv4",
            "delete",
            "route",
            "128.0.0.0/1",
            &iface_arg,
        ])
        .output();

    if !server_ip.is_empty() {
        let _ = Command::new("route").args(["delete", server_ip]).output();
    }

    let name_arg = format!("name={}", ADAPTER_NAME);
    let _ = Command::new("netsh")
        .args([
            "interface",
            "ipv4",
            "set",
            "dnsservers",
            &name_arg,
            "source=dhcp",
        ])
        .output();
}

/// Resolves a `host:port` string to its first IPv4 `SocketAddr`.
pub fn resolve_ipv4_endpoint(server: &str, port: u16) -> Result<SocketAddr, String> {
    let valid = validate_server_input(server)?;
    let addr_str = format!("{}:{}", valid, port);
    addr_str
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed for '{}': {}", valid, e))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| format!("No IPv4 address found for '{}'", valid))
}

// ─── Tunnel Lifecycle ────────────────────────────────────────────

/// Establishes an XChaCha20-Poly1305 encrypted VPN tunnel, verifies authenticated server Pong,
/// configures routes/MTU/DNS, and starts cleanly stoppable TX/RX forwarding threads.
pub fn connect<F>(config: &VpnConfig, mut on_status: F) -> Result<VpnHandle, String>
where
    F: FnMut(&str),
{
    let cipher = Arc::new(TunnelCipher::new(&config.psk).map_err(|e| e.to_string())?);
    let mut replay = ReplayTracker::new(Duration::from_secs(120), 8);

    on_status("Loading Wintun driver...");
    let dll_path = extract_wintun_dll()?;
    let wintun = unsafe { wintun::load_from_path(&dll_path) }
        .map_err(|e| format!("Wintun load failed: {}", e))?;

    on_status("Creating VPN adapter...");
    let adapter = wintun::Adapter::create(&wintun, ADAPTER_NAME, ADAPTER_NAME, None)
        .or_else(|_| wintun::Adapter::open(&wintun, ADAPTER_NAME))
        .map_err(|e| format!("Adapter error: {}", e))?;

    thread::sleep(Duration::from_secs(2));

    on_status("Configuring IP address and MTU...");
    let name_arg = format!("name={}", ADAPTER_NAME);
    let ip_str = config.tun_ip.to_string();
    let mask_str = config.tun_netmask.to_string();
    run_cmd(
        "netsh",
        &[
            "interface",
            "ipv4",
            "set",
            "address",
            &name_arg,
            "source=static",
            &ip_str,
            &mask_str,
            "none",
        ],
    )?;

    let mtu_arg = format!("mtu={}", config.mtu);
    let _ = run_cmd(
        "netsh",
        &[
            "interface",
            "ipv4",
            "set",
            "subinterface",
            ADAPTER_NAME,
            &mtu_arg,
            "store=active",
        ],
    );

    let session = Arc::new(
        adapter
            .start_session(wintun::MAX_RING_CAPACITY)
            .map_err(|e| format!("Failed to start Wintun session: {}", e))?,
    );

    thread::sleep(Duration::from_secs(1));

    on_status("Performing encrypted handshake...");
    let server_addr = resolve_ipv4_endpoint(&config.server, config.port)?;
    let socket = Arc::new(
        UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("Failed to bind UDP socket: {}", e))?,
    );

    let ping_msg = Message::Ping {
        seq: 0,
        payload: vec![],
    };
    let sealed_ping = seal_message(&cipher, Direction::ClientToServer, &ping_msg)?;
    socket
        .send_to(&sealed_ping, server_addr)
        .map_err(|e| format!("Failed to reach server: {}", e))?;

    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| format!("Failed to set handshake timeout: {}", e))?;

    let mut ping_buf = [0u8; 65535];
    match socket.recv_from(&mut ping_buf) {
        Ok((size, from)) => {
            if from != server_addr {
                return Err(format!("Unexpected handshake reply from {}", from));
            }
            match open_message(
                &cipher,
                &mut replay,
                Direction::ServerToClient,
                &ping_buf[..size],
            ) {
                Ok(Message::Pong { seq: 0, .. }) => {}
                Ok(_) => return Err("Invalid handshake response from server".into()),
                Err(e) => {
                    return Err(format!(
                        "Authentication failed (wrong key or server error): {}",
                        e
                    ));
                }
            }
        }
        Err(_) => {
            return Err("Server not responding (timeout — check IP, port 51820/udp, and encryption key)".into());
        }
    }

    // Use a short read timeout so the RX thread exits cleanly on stop().
    socket
        .set_read_timeout(Some(Duration::from_millis(250)))
        .map_err(|e| format!("Failed to set socket read timeout: {}", e))?;

    on_status("Setting up routes and DNS...");
    let dns_arg = format!("address={}", config.dns_server);
    let _ = run_cmd(
        "netsh",
        &[
            "interface",
            "ipv4",
            "set",
            "dnsservers",
            &name_arg,
            "source=static",
            &dns_arg,
            "register=primary",
        ],
    );

    let gateway = find_default_ipv4_gateway()?;
    let server_ip = server_addr.ip().to_string();

    if let Some(gw) = gateway {
        let gw_str = gw.to_string();
        if let Err(e) = run_cmd("route", &["add", &server_ip, "mask", "255.255.255.255", &gw_str])
        {
            cleanup_routes(&server_ip);
            return Err(format!("Failed to add server bypass route: {}", e));
        }
    }

    let iface_arg = format!("interface={}", ADAPTER_NAME);
    let nexthop_arg = format!("nexthop={}", config.tun_gateway);
    if let Err(e) = run_cmd(
        "netsh",
        &[
            "interface",
            "ipv4",
            "add",
            "route",
            "0.0.0.0/1",
            &iface_arg,
            &nexthop_arg,
            "metric=5",
        ],
    ) {
        cleanup_routes(&server_ip);
        return Err(e);
    }
    if let Err(e) = run_cmd(
        "netsh",
        &[
            "interface",
            "ipv4",
            "add",
            "route",
            "128.0.0.0/1",
            &iface_arg,
            &nexthop_arg,
            "metric=5",
        ],
    ) {
        cleanup_routes(&server_ip);
        return Err(e);
    }

    let running = Arc::new(AtomicBool::new(true));

    // Thread: Wintun -> Encrypt -> UDP
    let tx_running = Arc::clone(&running);
    let tx_session = Arc::clone(&session);
    let tx_socket = Arc::clone(&socket);
    let tx_cipher = Arc::clone(&cipher);
    let tx_thread = thread::spawn(move || {
        while tx_running.load(Ordering::SeqCst) {
            match tx_session.receive_blocking() {
                Ok(packet) => {
                    let bytes = packet.bytes();
                    if parse_ipv4_endpoints(bytes).is_none() {
                        continue;
                    }
                    let msg = Message::IpPacket {
                        payload: bytes.to_vec(),
                    };
                    if let Ok(frame) = seal_message(&tx_cipher, Direction::ClientToServer, &msg) {
                        let _ = tx_socket.send_to(&frame, server_addr);
                    }
                }
                Err(_) => break,
            }
        }
    });

    // Thread: UDP -> Decrypt/Verify -> Wintun
    let rx_running = Arc::clone(&running);
    let rx_session = Arc::clone(&session);
    let rx_socket = Arc::clone(&socket);
    let rx_cipher = Arc::clone(&cipher);
    let rx_thread = thread::spawn(move || {
        let mut buf = [0u8; 65535];
        while rx_running.load(Ordering::SeqCst) {
            match rx_socket.recv_from(&mut buf) {
                Ok((size, from)) => {
                    if from != server_addr {
                        continue;
                    }
                    if let Ok(Message::IpPacket { payload }) = open_message(
                        &rx_cipher,
                        &mut replay,
                        Direction::ServerToClient,
                        &buf[..size],
                    ) {
                        if payload.len() > u16::MAX as usize
                            || parse_ipv4_endpoints(&payload).is_none()
                        {
                            continue;
                        }
                        if let Ok(mut packet) =
                            rx_session.allocate_send_packet(payload.len() as u16)
                        {
                            packet.bytes_mut().copy_from_slice(&payload);
                            rx_session.send_packet(packet);
                        }
                    }
                }
                Err(e) => {
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) {
                        continue;
                    }
                    break;
                }
            }
        }
    });

    Ok(VpnHandle {
        running,
        session,
        tx_thread: Some(tx_thread),
        rx_thread: Some(rx_thread),
        server_ip,
        cleaned_up: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_args_handles_spaces_and_quotes() {
        assert_eq!(quote_windows_arg("connect"), "connect");
        assert_eq!(
            quote_windows_arg("C:\\My Folder\\Xvpn.exe"),
            "\"C:\\My Folder\\Xvpn.exe\""
        );
        assert_eq!(quote_windows_arg("a'b"), "a'b");
        assert_eq!(quote_windows_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
    }

    #[test]
    fn parse_default_gateway_extracts_ipv4() {
        let sample = "\
Active Routes:
Network Destination        Netmask          Gateway       Interface  Metric
          0.0.0.0          0.0.0.0      192.168.1.1    192.168.1.42     25
        127.0.0.0        255.0.0.0         On-link         127.0.0.1    331
";
        assert_eq!(
            parse_default_gateway(sample),
            Some(Ipv4Addr::new(192, 168, 1, 1))
        );
    }

    #[test]
    fn validate_server_rejects_empty_and_whitespace() {
        assert!(validate_server_input("").is_err());
        assert!(validate_server_input("   ").is_err());
        assert!(validate_server_input("1.2.3.4; whoami").is_err());
        assert_eq!(
            validate_server_input(" 203.0.113.10 ").unwrap(),
            "203.0.113.10"
        );
    }
}
