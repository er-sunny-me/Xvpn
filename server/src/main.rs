use clap::Parser;
use shared::{
    DEFAULT_PORT, DEFAULT_TUN_MTU, DEFAULT_TUN_NETMASK, DEFAULT_TUN_SERVER_IP, Direction, KEY_LEN,
    Message, ReplayTracker, TunnelCipher, generate_key_hex, is_usable_subnet_host, open_message,
    parse_ipv4_endpoints, parse_key_hex, seal_message,
};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(version, about = "Xvpn encrypted Linux UDP-to-TUN server")]
struct Args {
    #[arg(long, default_value = "0.0.0.0")]
    host: String,

    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,

    #[arg(long, default_value = DEFAULT_TUN_SERVER_IP)]
    tun_ip: Ipv4Addr,

    #[arg(long, default_value = DEFAULT_TUN_NETMASK)]
    tun_netmask: Ipv4Addr,

    #[arg(long, default_value = "tun0")]
    tun_name: String,

    #[arg(long, default_value_t = DEFAULT_TUN_MTU)]
    mtu: u16,

    /// Seconds after which an idle client virtual-IP route expires.
    #[arg(long, default_value_t = 120)]
    session_timeout_secs: u64,

    /// 64-character hex 256-bit pre-shared key (prefer --psk-file or XVPN_PSK env var).
    #[arg(long, env = "XVPN_PSK")]
    psk: Option<String>,

    /// Path to a file containing the 64-character hex pre-shared key.
    #[arg(long)]
    psk_file: Option<PathBuf>,

    /// Print a newly generated 256-bit hex pre-shared key and exit.
    #[arg(long)]
    generate_key: bool,
}

#[derive(Clone, Copy, Debug)]
struct ClientEntry {
    addr: SocketAddr,
    last_seen: Instant,
}

/// Maps each client's virtual IPv4 address to its active UDP endpoint.
struct ClientTable {
    entries: HashMap<Ipv4Addr, ClientEntry>,
    timeout: Duration,
}

impl ClientTable {
    fn new(timeout: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            timeout,
        }
    }

    fn upsert(&mut self, virtual_ip: Ipv4Addr, addr: SocketAddr, now: Instant) -> bool {
        let changed = match self.entries.get(&virtual_ip) {
            Some(prev) => prev.addr != addr,
            None => true,
        };
        self.entries
            .insert(virtual_ip, ClientEntry { addr, last_seen: now });
        changed
    }

    fn lookup(&mut self, virtual_ip: Ipv4Addr, now: Instant) -> Option<SocketAddr> {
        match self.entries.get(&virtual_ip) {
            Some(entry) if now.duration_since(entry.last_seen) <= self.timeout => Some(entry.addr),
            Some(_) => {
                self.entries.remove(&virtual_ip);
                None
            }
            None => None,
        }
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn load_psk(args: &Args) -> Result<[u8; KEY_LEN], String> {
    if let Some(hex) = &args.psk {
        return parse_key_hex(hex).map_err(|e| format!("Invalid --psk / XVPN_PSK: {}", e));
    }
    if let Some(path) = &args.psk_file {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read --psk-file {:?}: {}", path, e))?;
        return parse_key_hex(&raw).map_err(|e| format!("Invalid key in {:?}: {}", path, e));
    }
    let default_path = PathBuf::from("/etc/xvpn/psk.key");
    if default_path.exists() {
        let raw = fs::read_to_string(&default_path)
            .map_err(|e| format!("Failed to read {:?}: {}", default_path, e))?;
        return parse_key_hex(&raw)
            .map_err(|e| format!("Invalid key in {:?}: {}", default_path, e));
    }
    Err(
        "No encryption key provided. Pass --psk-file /etc/xvpn/psk.key or set XVPN_PSK. Generate one with: server --generate-key"
            .into(),
    )
}

fn main() {
    let args = Args::parse();

    if args.generate_key {
        match generate_key_hex() {
            Ok(hex) => {
                println!("{}", hex);
                return;
            }
            Err(e) => {
                eprintln!("Failed to generate key: {}", e);
                std::process::exit(1);
            }
        }
    }

    let psk = load_psk(&args).unwrap_or_else(|e| {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    });
    let cipher = Arc::new(TunnelCipher::new(&psk).unwrap_or_else(|e| {
        eprintln!("Failed to initialize cipher: {}", e);
        std::process::exit(1);
    }));

    let addr = format!("{}:{}", args.host, args.port);
    let socket = UdpSocket::bind(&addr).unwrap_or_else(|e| {
        eprintln!("Failed to bind UDP socket on {}: {}", addr, e);
        std::process::exit(1);
    });
    println!(
        "Server listening on {} (XChaCha20-Poly1305, MTU {}, session timeout {}s)",
        addr, args.mtu, args.session_timeout_secs
    );

    let mut config = tun::Configuration::default();
    config
        .address(args.tun_ip)
        .netmask(args.tun_netmask)
        .tun_name(&args.tun_name)
        .mtu(args.mtu)
        .up();

    let tun_device = tun::create(&config).unwrap_or_else(|e| {
        eprintln!(
            "Failed to create TUN device '{}': {}. Are you running as root?",
            args.tun_name, e
        );
        std::process::exit(1);
    });
    println!(
        "TUN device '{}' ({}/{}) created successfully.",
        args.tun_name, args.tun_ip, args.tun_netmask
    );
    let (mut tun_reader, mut tun_writer) = tun_device.split();

    let socket = Arc::new(socket);
    let socket_rx = Arc::clone(&socket);
    let socket_tx = Arc::clone(&socket);

    let cipher_rx = Arc::clone(&cipher);
    let cipher_tx = Arc::clone(&cipher);

    let session_timeout = Duration::from_secs(args.session_timeout_secs);
    let clients = Arc::new(Mutex::new(ClientTable::new(session_timeout)));
    let clients_rx = Arc::clone(&clients);
    let clients_tx = Arc::clone(&clients);

    let tun_ip = args.tun_ip;
    let tun_netmask = args.tun_netmask;

    // Thread 1: Read from UDP, decrypt + authenticate + anti-replay, validate IP, write to TUN
    thread::spawn(move || {
        let mut buf = [0u8; 65535];
        let mut replay = ReplayTracker::new(session_timeout, 1024);

        loop {
            match socket_rx.recv_from(&mut buf) {
                Ok((size, src)) => {
                    let msg = match open_message(
                        &cipher_rx,
                        &mut replay,
                        Direction::ClientToServer,
                        &buf[..size],
                    ) {
                        Ok(m) => m,
                        Err(_) => continue,
                    };

                    match msg {
                        Message::Ping { seq, payload } => {
                            let pong = Message::Pong { seq, payload };
                            if let Ok(frame) =
                                seal_message(&cipher_rx, Direction::ServerToClient, &pong)
                            {
                                let _ = socket_rx.send_to(&frame, src);
                            }
                        }
                        Message::IpPacket { payload } => {
                            let (src_ip, _dst_ip) = match parse_ipv4_endpoints(&payload) {
                                Some(pair) => pair,
                                None => continue,
                            };

                            if src_ip == tun_ip
                                || !is_usable_subnet_host(src_ip, tun_ip, tun_netmask)
                            {
                                continue;
                            }

                            let changed = {
                                let mut table = lock_unpoisoned(&clients_rx);
                                table.upsert(src_ip, src, Instant::now())
                            };
                            if changed {
                                println!("Mapped authenticated virtual IP {} -> {}", src_ip, src);
                            }

                            if let Err(e) = tun_writer.write_all(&payload) {
                                eprintln!("Error writing to TUN: {}", e);
                            }
                        }
                        Message::Pong { .. } => {}
                    }
                }
                Err(e) => {
                    eprintln!("Error receiving UDP data: {}", e);
                }
            }
        }
    });

    // Thread 2 (Main thread): Read from TUN, route to owning client, encrypt & send over UDP
    let mut tun_buf = [0u8; 65535];
    loop {
        match tun_reader.read(&mut tun_buf) {
            Ok(size) if size > 0 => {
                let packet = &tun_buf[..size];
                let (_src_ip, dst_ip) = match parse_ipv4_endpoints(packet) {
                    Some(pair) => pair,
                    None => continue,
                };

                let dest = {
                    let mut table = lock_unpoisoned(&clients_tx);
                    table.lookup(dst_ip, Instant::now())
                };

                if let Some(client_addr) = dest {
                    let msg = Message::IpPacket {
                        payload: packet.to_vec(),
                    };
                    if let Ok(frame) = seal_message(&cipher_tx, Direction::ServerToClient, &msg) {
                        let _ = socket_tx.send_to(&frame, client_addr);
                    }
                }
            }
            Ok(_) => {}
            Err(e) => {
                if e.kind() != std::io::ErrorKind::WouldBlock {
                    eprintln!("Error reading from TUN: {}", e);
                } else {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_table_routes_multiple_clients_and_expires() {
        let mut table = ClientTable::new(Duration::from_secs(10));
        let t0 = Instant::now();
        let ip1 = Ipv4Addr::new(10, 8, 0, 2);
        let ip2 = Ipv4Addr::new(10, 8, 0, 3);
        let addr1: SocketAddr = "1.2.3.4:1111".parse().unwrap();
        let addr2: SocketAddr = "5.6.7.8:2222".parse().unwrap();

        assert!(table.upsert(ip1, addr1, t0));
        assert!(table.upsert(ip2, addr2, t0));
        assert!(!table.upsert(ip1, addr1, t0));

        assert_eq!(table.lookup(ip1, t0 + Duration::from_secs(5)), Some(addr1));
        assert_eq!(table.lookup(ip2, t0 + Duration::from_secs(5)), Some(addr2));
        assert_eq!(table.lookup(ip1, t0 + Duration::from_secs(11)), None);
        assert_eq!(table.lookup(Ipv4Addr::new(10, 8, 0, 99), t0), None);
    }
}
