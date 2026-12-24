use clap::{Parser, Subcommand};
use client_core::{
    DEFAULT_DNS, VpnConfig, connect, elevate_self, enable_virtual_terminal, is_elevated,
    load_saved_psk_hex, load_saved_server, psk_config_path, resolve_ipv4_endpoint, save_psk_hex,
    save_server, server_config_path, validate_server_input,
};
use serde::Serialize;
use shared::{
    DEFAULT_PORT, DEFAULT_TUN_GATEWAY, DEFAULT_TUN_IP, DEFAULT_TUN_MTU, DEFAULT_TUN_NETMASK,
    Direction, KEY_LEN, Message, ReplayTracker, TunnelCipher, generate_key_hex, open_message,
    parse_key_hex, seal_message,
};
use std::fs;
use std::io::{self, Write};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(
    name = "Xvpn",
    version = "1.0.0",
    about = "An XChaCha20-Poly1305 encrypted VPN client"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Connect to the VPN server (default action)
    Connect {
        #[arg(long)]
        server: Option<String>,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        #[arg(long, env = "XVPN_PSK")]
        psk: Option<String>,
        #[arg(long, default_value = DEFAULT_TUN_IP)]
        tun_ip: Ipv4Addr,
        #[arg(long, default_value = DEFAULT_TUN_NETMASK)]
        tun_netmask: Ipv4Addr,
        #[arg(long, default_value = DEFAULT_TUN_GATEWAY)]
        tun_gateway: Ipv4Addr,
        #[arg(long, default_value = DEFAULT_DNS)]
        dns: Ipv4Addr,
        #[arg(long, default_value_t = DEFAULT_TUN_MTU)]
        mtu: u16,
    },
    /// Generate a random 256-bit pre-shared key (64 hex chars)
    GenerateKey,
    /// Run an encrypted UDP RTT benchmark against the server
    Benchmark {
        #[arg(default_value = "udp")]
        protocol: String,
        #[arg(long)]
        host: String,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        #[arg(long, env = "XVPN_PSK")]
        psk: Option<String>,
        #[arg(long, default_value_t = 10000)]
        packets: u64,
        #[arg(long, default_value_t = 64)]
        payload: usize,
    },
}

#[derive(Serialize)]
struct BenchmarkResult {
    test: String,
    packets: u64,
    payload_bytes: usize,
    min_ms: f64,
    avg_ms: f64,
    median_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    jitter_ms: f64,
    packet_loss_percent: f64,
    packets_per_sec: f64,
}

fn print_banner() {
    println!();
    println!("  ╔══════════════════════════════════════╗");
    println!("  ║         \x1b[36m🔒 Xvpn Client v1.0\x1b[0m          ║");
    println!("  ╚══════════════════════════════════════╝");
    println!("  \x1b[32mEncryption:\x1b[0m XChaCha20-Poly1305 (256-bit PSK)\n");
}

fn ensure_admin() {
    if !is_elevated() {
        println!("  \x1b[33mAdmin privileges required. Requesting elevation...\x1b[0m\n");
        match elevate_self() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("  \x1b[31m{}\x1b[0m", e);
                eprintln!("  Please right-click and choose 'Run as Administrator'.");
                std::process::exit(1);
            }
        }
    }
}

fn resolve_server(provided: Option<String>) -> String {
    if let Some(s) = provided {
        return validate_server_input(&s).unwrap_or_else(|e| {
            eprintln!("  \x1b[31mError: {}\x1b[0m", e);
            std::process::exit(1);
        });
    }

    if let Some(saved) = load_saved_server() {
        println!(
            "  \x1b[36mUsing server from {}:\x1b[0m {}",
            server_config_path().display(),
            saved
        );
        return saved;
    }

    println!("  \x1b[33mServer IP not found in server.txt.\x1b[0m");
    print!("  Enter your VPN server IP or domain: ");
    let _ = io::stdout().flush();

    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap_or_else(|e| {
        eprintln!("  \x1b[31mFailed to read input: {}\x1b[0m", e);
        std::process::exit(1);
    });

    let server = validate_server_input(&input).unwrap_or_else(|e| {
        eprintln!("  \x1b[31mError: {}\x1b[0m", e);
        std::process::exit(1);
    });

    match save_server(&server) {
        Ok(path) => println!("  \x1b[32mSaved to {}!\x1b[0m", path.display()),
        Err(e) => eprintln!("  \x1b[33mWarning: {}\x1b[0m", e),
    }

    server
}

fn resolve_psk(provided: Option<String>) -> [u8; KEY_LEN] {
    if let Some(hex) = provided {
        return parse_key_hex(&hex).unwrap_or_else(|e| {
            eprintln!("  \x1b[31mInvalid encryption key: {}\x1b[0m", e);
            std::process::exit(1);
        });
    }

    if let Some(saved) = load_saved_psk_hex() {
        println!(
            "  \x1b[36mUsing encryption key from {}\x1b[0m\n",
            psk_config_path().display()
        );
        return parse_key_hex(&saved).expect("validated saved key");
    }

    println!("\n  \x1b[33mEncryption key not found in psk.txt.\x1b[0m");
    println!("  (Find it on your server via: sudo cat /etc/xvpn/psk.key)");
    print!("  Paste 64-char hex encryption key: ");
    let _ = io::stdout().flush();

    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap_or_else(|e| {
        eprintln!("  \x1b[31mFailed to read key: {}\x1b[0m", e);
        std::process::exit(1);
    });

    let key = parse_key_hex(&input).unwrap_or_else(|e| {
        eprintln!("  \x1b[31mInvalid encryption key: {}\x1b[0m", e);
        std::process::exit(1);
    });

    match save_psk_hex(&input) {
        Ok(path) => println!("  \x1b[32mSaved key to {}!\x1b[0m\n", path.display()),
        Err(e) => eprintln!("  \x1b[33mWarning: {}\x1b[0m\n", e),
    }

    key
}

fn run_cli_tunnel(config: VpnConfig) {
    let mut handle = match connect(&config, |msg| println!("  \x1b[36m->\x1b[0m {}", msg)) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("\n  \x1b[31mConnection failed: {}\x1b[0m", e);
            std::process::exit(1);
        }
    };

    println!();
    println!("  \x1b[32m✅ VPN Connected (Encrypted)!\x1b[0m");
    println!("     Server: \x1b[36m{}:{}\x1b[0m", config.server, config.port);
    println!("     VPN IP: \x1b[36m{}\x1b[0m (MTU {})", config.tun_ip, config.mtu);
    println!("     Cipher: \x1b[32mXChaCha20-Poly1305\x1b[0m");
    println!();
    println!("  Press \x1b[33mCtrl+C\x1b[0m to disconnect...");
    println!();

    let stop_flag = Arc::new(AtomicBool::new(false));
    let flag_clone = Arc::clone(&stop_flag);
    ctrlc::set_handler(move || {
        flag_clone.store(true, Ordering::SeqCst);
    })
    .expect("Error setting Ctrl-C handler");

    while !stop_flag.load(Ordering::SeqCst) && handle.is_running() {
        thread::sleep(Duration::from_millis(200));
    }

    println!("\n  \x1b[33mDisconnecting...\x1b[0m");
    handle.stop();
    println!("  \x1b[32mRoutes & DNS cleaned up.\x1b[0m");
    println!("  \x1b[32mVPN Disconnected. Your internet is back to normal.\x1b[0m");
}

fn run_udp_benchmark(host: &str, port: u16, psk: [u8; KEY_LEN], packets: u64, payload_size: usize) {
    let cipher = TunnelCipher::new(&psk).unwrap_or_else(|e| {
        eprintln!("Cipher init error: {}", e);
        std::process::exit(1);
    });
    let mut replay = ReplayTracker::new(Duration::from_secs(60), 8);

    let addr = resolve_ipv4_endpoint(host, port).unwrap_or_else(|e| {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    });
    let socket = UdpSocket::bind("0.0.0.0:0").expect("Failed to bind socket");
    socket
        .set_read_timeout(Some(Duration::from_millis(100)))
        .expect("Failed to set read timeout");

    let payload_data = vec![0u8; payload_size];
    let mut rtts = Vec::with_capacity(packets as usize);
    let mut lost = 0u64;

    let mut buf = [0u8; 65535];
    let test_start = Instant::now();

    for seq in 0..packets {
        let msg = Message::Ping {
            seq,
            payload: payload_data.clone(),
        };
        let frame = match seal_message(&cipher, Direction::ClientToServer, &msg) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("Encryption/encoding error: {}", e);
                std::process::exit(1);
            }
        };

        let send_time = Instant::now();
        if socket.send_to(&frame, addr).is_err() {
            lost += 1;
            continue;
        }

        match socket.recv_from(&mut buf) {
            Ok((size, from)) if from == addr => {
                match open_message(&cipher, &mut replay, Direction::ServerToClient, &buf[..size]) {
                    Ok(Message::Pong {
                        seq: recv_seq, ..
                    }) if recv_seq == seq => {
                        rtts.push(send_time.elapsed().as_secs_f64() * 1000.0);
                    }
                    _ => lost += 1,
                }
            }
            _ => lost += 1,
        }
    }

    let test_duration = test_start.elapsed();
    if rtts.is_empty() {
        eprintln!("All packets lost or server unreachable.");
        return;
    }

    let mut sorted_rtts = rtts.clone();
    sorted_rtts.sort_by(|a, b| a.total_cmp(b));

    let min_ms = sorted_rtts[0];
    let max_ms = sorted_rtts[sorted_rtts.len() - 1];
    let sum_ms: f64 = sorted_rtts.iter().sum();
    let avg_ms = sum_ms / sorted_rtts.len() as f64;
    let median_ms = sorted_rtts[sorted_rtts.len() / 2];

    let p95_idx = (sorted_rtts.len() as f64 * 0.95) as usize;
    let p99_idx = (sorted_rtts.len() as f64 * 0.99) as usize;
    let p95_ms = sorted_rtts[p95_idx.min(sorted_rtts.len() - 1)];
    let p99_ms = sorted_rtts[p99_idx.min(sorted_rtts.len() - 1)];

    let mut jitter_sum = 0.0;
    for i in 1..rtts.len() {
        jitter_sum += (rtts[i] - rtts[i - 1]).abs();
    }
    let jitter_ms = if rtts.len() > 1 {
        jitter_sum / (rtts.len() - 1) as f64
    } else {
        0.0
    };

    let packet_loss_percent = (lost as f64 / packets.max(1) as f64) * 100.0;
    let packets_per_sec = packets as f64 / test_duration.as_secs_f64().max(f64::EPSILON);

    let result = BenchmarkResult {
        test: "udp_rtt_encrypted".to_string(),
        packets,
        payload_bytes: payload_size,
        min_ms,
        avg_ms,
        median_ms,
        p95_ms,
        p99_ms,
        max_ms,
        jitter_ms,
        packet_loss_percent,
        packets_per_sec,
    };

    let json = serde_json::to_string_pretty(&result).unwrap();
    println!("{}", json);

    let _ = fs::create_dir_all("results");
    let result_path = format!(
        "results/udp_benchmark_{}.json",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );
    if let Err(e) = fs::write(&result_path, &json) {
        eprintln!("Warning: failed to save results to {}: {}", result_path, e);
    } else {
        println!("Saved to {}", result_path);
    }
}

fn main() {
    enable_virtual_terminal();

    let cli = Cli::parse();
    match cli.command {
        Some(Commands::GenerateKey) => match generate_key_hex() {
            Ok(hex) => println!("{}", hex),
            Err(e) => {
                eprintln!("Failed to generate key: {}", e);
                std::process::exit(1);
            }
        },
        Some(Commands::Benchmark {
            protocol,
            host,
            port,
            psk,
            packets,
            payload,
        }) => {
            if protocol == "udp" {
                let key = resolve_psk(psk);
                run_udp_benchmark(&host, port, key, packets, payload);
            } else {
                eprintln!("Unsupported protocol: {}", protocol);
                std::process::exit(1);
            }
        }
        Some(Commands::Connect {
            server,
            port,
            psk,
            tun_ip,
            tun_netmask,
            tun_gateway,
            dns,
            mtu,
        }) => {
            print_banner();
            ensure_admin();
            let final_server = resolve_server(server);
            let key = resolve_psk(psk);
            run_cli_tunnel(VpnConfig {
                server: final_server,
                port,
                tun_ip,
                tun_netmask,
                tun_gateway,
                dns_server: dns,
                mtu,
                psk: key,
            });
        }
        None => {
            print_banner();
            ensure_admin();
            let final_server = resolve_server(None);
            let key = resolve_psk(None);
            run_cli_tunnel(VpnConfig::with_server_and_psk(final_server, key));
        }
    }
}
