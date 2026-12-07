use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use sixm_proto::{FLAG_NO_STOCK_BLIPS, FLAG_NO_STOCK_NPCS, Packet, PlayerState};

#[derive(Clone, Debug)]
struct Player {
    state: PlayerState,
    name: String,
    last_logged_pos: [f32; 3],
    last_seen: Instant,
    last_pos_log: Instant,
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) if v.trim() == "0" || v.eq_ignore_ascii_case("false") => false,
        Ok(v) if v.trim() == "1" || v.eq_ignore_ascii_case("true") => true,
        _ => default,
    }
}

fn main() -> std::io::Result<()> {
    let bind = std::env::var("EZ_SIXM_BIND").unwrap_or_else(|_| "127.0.0.1:30120".to_string());
    let mut world_flags: u32 = 0;
    if env_flag("EZ_SIXM_NO_STOCK_BLIPS", true) {
        world_flags |= FLAG_NO_STOCK_BLIPS;
    }
    if env_flag("EZ_SIXM_NO_STOCK_NPCS", true) {
        world_flags |= FLAG_NO_STOCK_NPCS;
    }

    let socket = UdpSocket::bind(&bind)?;
    socket.set_read_timeout(Some(Duration::from_millis(25)))?;
    println!(
        "[sixm-server] listening on {bind} (proto=v1 flags=0x{world_flags:x})"
    );

    let mut next_id: u32 = 1;
    let mut peers: HashMap<SocketAddr, Player> = HashMap::new();
    let mut buf = [0u8; 4096];
    let mut tick: u32 = 0;
    let mut last_tick = Instant::now();

    loop {
        match socket.recv_from(&mut buf) {
            Ok((len, addr)) => {
                if let Some(pkt) = Packet::decode(&buf[..len]) {
                    match pkt {
                        Packet::Hello { name } => {
                            let clean_name = if name.trim().is_empty() {
                                "player".to_string()
                            } else {
                                name.trim().to_string()
                            };
                            let entry = peers.entry(addr).or_insert_with(|| {
                                let id = next_id;
                                next_id += 1;
                                println!("[sixm-server] + peer #{id} ({clean_name}) from {addr}");
                                Player {
                                    state: PlayerState {
                                        net_id: id,
                                        ..Default::default()
                                    },
                                    name: clean_name.clone(),
                                    last_logged_pos: [0.0; 3],
                                    last_seen: Instant::now(),
                                    last_pos_log: Instant::now() - Duration::from_secs(10),
                                }
                            });
                            entry.last_seen = Instant::now();
                            let reply = Packet::Welcome {
                                net_id: entry.state.net_id,
                                server_tick: tick,
                                world_flags,
                            }
                            .encode();
                            let _ = socket.send_to(&reply, addr);
                        }
                        Packet::Ping { client_ms } => {
                            if let Some(p) = peers.get_mut(&addr) {
                                p.last_seen = Instant::now();
                            }
                            let reply = Packet::Pong {
                                client_ms,
                                server_tick: tick,
                            }
                            .encode();
                            let _ = socket.send_to(&reply, addr);
                        }
                        Packet::State(mut s) => {
                            if let Some(p) = peers.get_mut(&addr) {
                                p.last_seen = Instant::now();
                                s.net_id = p.state.net_id;
                                p.state = s;
                                let dx = s.x - p.last_logged_pos[0];
                                let dy = s.y - p.last_logged_pos[1];
                                let dz = s.z - p.last_logged_pos[2];
                                let dist_sq = dx * dx + dy * dy + dz * dz;
                                if (dist_sq > 9.0 && p.last_pos_log.elapsed() >= Duration::from_secs(2))
                                    || (p.last_pos_log.elapsed() >= Duration::from_secs(10)
                                        && (s.x != 0.0 || s.y != 0.0 || s.z != 0.0))
                                {
                                    p.last_logged_pos = [s.x, s.y, s.z];
                                    p.last_pos_log = Instant::now();
                                    println!(
                                        "[sixm-server] peer #{} ({}) pos=({:.2}, {:.2}, {:.2})",
                                        p.state.net_id, p.name, s.x, s.y, s.z
                                    );
                                }
                            }
                        }
                        Packet::Chat { text, .. } => {
                            let clean = text.trim();
                            if !clean.is_empty() {
                                if let Some(sender) = peers.get(&addr) {
                                    println!("[sixm-server] chat <{}> {}", sender.name, clean);
                                    let out = Packet::Chat {
                                        sender_id: sender.state.net_id,
                                        name: sender.name.clone(),
                                        text: clean.to_string(),
                                    }
                                    .encode();
                                    for peer_addr in peers.keys() {
                                        let _ = socket.send_to(&out, peer_addr);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e),
        }

        if last_tick.elapsed() >= Duration::from_millis(33) {
            last_tick = Instant::now();
            tick = tick.wrapping_add(1);
            let now = Instant::now();
            peers.retain(|addr, p| {
                let alive = now.duration_since(p.last_seen) < Duration::from_secs(15);
                if !alive {
                    println!("[sixm-server] - peer #{} ({}) timed out", p.state.net_id, addr);
                }
                alive
            });
            if peers.len() > 1 {
                let snap = Packet::Snapshot {
                    server_tick: tick,
                    peers: peers.values().map(|p| p.state).collect(),
                }
                .encode();
                for addr in peers.keys() {
                    let _ = socket.send_to(&snap, addr);
                }
            }
        }
    }
}
