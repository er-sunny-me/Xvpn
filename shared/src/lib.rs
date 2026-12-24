use bincode::Options;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

pub mod crypto;

pub use crypto::{
    CryptoError, Direction, KEY_HEX_LEN, KEY_LEN, ReplayTracker, TunnelCipher, WIRE_OVERHEAD,
    generate_key, generate_key_hex, key_to_hex, parse_key_hex,
};

pub const DEFAULT_PORT: u16 = 51820;
pub const DEFAULT_TUN_IP: &str = "10.8.0.2";
pub const DEFAULT_TUN_SERVER_IP: &str = "10.8.0.1";
pub const DEFAULT_TUN_NETMASK: &str = "255.255.255.0";
pub const DEFAULT_TUN_GATEWAY: &str = "10.8.0.1";
/// Conservative MTU so IPv4 + UDP + bincode + XChaCha20-Poly1305 overhead stays well under 1500 B.
pub const DEFAULT_TUN_MTU: u16 = 1380;
pub const MAX_IP_PACKET_SIZE: usize = 65535;
/// Upper bound for a serialized `Message` before encryption (enum tag + length/seq + max IP packet).
pub const MAX_WIRE_MESSAGE_SIZE: usize = MAX_IP_PACKET_SIZE + 64;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Ping { seq: u64, payload: Vec<u8> },
    Pong { seq: u64, payload: Vec<u8> },
    IpPacket { payload: Vec<u8> },
}

/// Serializes a `Message` using fixed-int little-endian bincode while enforcing `MAX_WIRE_MESSAGE_SIZE`.
pub fn encode_message(msg: &Message) -> Result<Vec<u8>, bincode::Error> {
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(MAX_WIRE_MESSAGE_SIZE as u64)
        .serialize(msg)
}

/// Deserializes a `Message` using bounded fixed-int little-endian bincode and rejects trailing bytes.
pub fn decode_message(bytes: &[u8]) -> Result<Message, bincode::Error> {
    if bytes.len() > MAX_WIRE_MESSAGE_SIZE {
        return Err(Box::new(bincode::ErrorKind::SizeLimit));
    }
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .reject_trailing_bytes()
        .with_limit(MAX_WIRE_MESSAGE_SIZE as u64)
        .deserialize(bytes)
}

/// Serializes and encrypts a `Message` using XChaCha20-Poly1305.
pub fn seal_message(
    cipher: &TunnelCipher,
    direction: Direction,
    msg: &Message,
) -> Result<Vec<u8>, String> {
    let plaintext = encode_message(msg).map_err(|e| format!("Serialize error: {}", e))?;
    cipher
        .seal(direction, &plaintext)
        .map_err(|e| e.to_string())
}

/// Decrypts, authenticates, checks anti-replay, and decodes a `Message`.
pub fn open_message(
    cipher: &TunnelCipher,
    replay: &mut ReplayTracker,
    expected_direction: Direction,
    frame: &[u8],
) -> Result<Message, String> {
    let (session_id, counter, plaintext) = cipher
        .open(expected_direction, frame)
        .map_err(|e| e.to_string())?;
    if !replay.verify(session_id, counter, std::time::Instant::now()) {
        return Err(CryptoError::ReplayDetected.to_string());
    }
    decode_message(&plaintext).map_err(|e| format!("Decode error: {}", e))
}

/// Validates an IPv4 packet header and returns `(src, dst)` if well-formed.
pub fn parse_ipv4_endpoints(packet: &[u8]) -> Option<(Ipv4Addr, Ipv4Addr)> {
    if packet.len() < 20 {
        return None;
    }
    let version = packet[0] >> 4;
    if version != 4 {
        return None;
    }
    let ihl = (packet[0] & 0x0f) as usize * 4;
    if ihl < 20 || packet.len() < ihl {
        return None;
    }
    let total_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    if total_len < ihl || total_len > packet.len() {
        return None;
    }
    let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
    let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
    Some((src, dst))
}

/// Checks whether `ip` is inside the IPv4 subnet defined by `network` and `netmask`.
pub fn is_in_ipv4_subnet(ip: Ipv4Addr, network: Ipv4Addr, netmask: Ipv4Addr) -> bool {
    (u32::from(ip) & u32::from(netmask)) == (u32::from(network) & u32::from(netmask))
}

/// Returns true if `ip` is a usable host address (not network or broadcast) in the subnet.
pub fn is_usable_subnet_host(ip: Ipv4Addr, network: Ipv4Addr, netmask: Ipv4Addr) -> bool {
    let mask = u32::from(netmask);
    let addr = u32::from(ip);
    let net = u32::from(network) & mask;
    let bcast = net | !mask;
    is_in_ipv4_subnet(ip, network, netmask) && addr != net && addr != bcast
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ipv4_packet(src: Ipv4Addr, dst: Ipv4Addr) -> Vec<u8> {
        let mut pkt = vec![0u8; 20];
        pkt[0] = 0x45; // IPv4, IHL = 5 (20 bytes)
        pkt[2..4].copy_from_slice(&(20u16).to_be_bytes());
        pkt[12..16].copy_from_slice(&src.octets());
        pkt[16..20].copy_from_slice(&dst.octets());
        pkt
    }

    #[test]
    fn wire_format_matches_legacy_bincode() {
        let msg = Message::Ping {
            seq: 42,
            payload: vec![1, 2, 3, 4],
        };
        let legacy = bincode::serialize(&msg).unwrap();
        let bounded = encode_message(&msg).unwrap();
        assert_eq!(legacy, bounded);
        assert_eq!(decode_message(&legacy).unwrap(), msg);
    }

    #[test]
    fn decode_rejects_trailing_bytes() {
        let msg = Message::Pong {
            seq: 7,
            payload: vec![9],
        };
        let mut encoded = encode_message(&msg).unwrap();
        encoded.push(0xAA);
        assert!(decode_message(&encoded).is_err());
    }

    #[test]
    fn decode_rejects_crafted_huge_length() {
        let mut forged = Vec::new();
        forged.extend_from_slice(&2u32.to_le_bytes());
        forged.extend_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode_message(&forged).is_err());
    }

    #[test]
    fn encrypted_message_roundtrip_and_replay_protection() {
        let key = generate_key().unwrap();
        let client = TunnelCipher::new(&key).unwrap();
        let server = TunnelCipher::new(&key).unwrap();
        let mut server_replay = ReplayTracker::new(std::time::Duration::from_secs(60), 16);

        let msg = Message::IpPacket {
            payload: sample_ipv4_packet(Ipv4Addr::new(10, 8, 0, 2), Ipv4Addr::new(1, 1, 1, 1)),
        };
        let frame = seal_message(&client, Direction::ClientToServer, &msg).unwrap();

        let opened =
            open_message(&server, &mut server_replay, Direction::ClientToServer, &frame).unwrap();
        assert_eq!(opened, msg);

        // Exact replay must be blocked
        assert!(
            open_message(&server, &mut server_replay, Direction::ClientToServer, &frame).is_err()
        );
    }

    #[test]
    fn parse_ipv4_valid_and_invalid() {
        let src = Ipv4Addr::new(10, 8, 0, 2);
        let dst = Ipv4Addr::new(1, 1, 1, 1);
        let pkt = sample_ipv4_packet(src, dst);
        assert_eq!(parse_ipv4_endpoints(&pkt), Some((src, dst)));

        assert_eq!(parse_ipv4_endpoints(&pkt[..10]), None);

        let mut ipv6 = pkt.clone();
        ipv6[0] = 0x60;
        assert_eq!(parse_ipv4_endpoints(&ipv6), None);

        let mut bad_len = pkt.clone();
        bad_len[2..4].copy_from_slice(&(100u16).to_be_bytes());
        assert_eq!(parse_ipv4_endpoints(&bad_len), None);
    }

    #[test]
    fn subnet_host_checks() {
        let net = Ipv4Addr::new(10, 8, 0, 1);
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        assert!(!is_usable_subnet_host(Ipv4Addr::new(10, 8, 0, 0), net, mask));
        assert!(!is_usable_subnet_host(Ipv4Addr::new(10, 8, 0, 255), net, mask));
        assert!(is_usable_subnet_host(Ipv4Addr::new(10, 8, 0, 2), net, mask));
        assert!(!is_usable_subnet_host(Ipv4Addr::new(192, 168, 1, 2), net, mask));
    }
}
