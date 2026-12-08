use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use sixm_proto::{
    FLAG_FRIENDLY_FIRE, FLAG_NO_STOCK_BLIPS, FLAG_NO_STOCK_NPCS, FLAG_SHARE_WAYPOINTS,
    FLAG_SYNC_WORLD, Packet, PlayerState, ResourceInfo, RosterMember, SessionConfig, VehicleState,
};

#[derive(Clone, Debug)]
struct Player {
    state: PlayerState,
    name: String,
    session_id: u32,
    model_hash: u32,
    ping_ms: u16,
    last_logged_pos: [f32; 3],
    last_seen: Instant,
    last_pos_log: Instant,
}

#[derive(Clone, Debug)]
struct Session {
    password_hash: u64,
    host_id: u32,
    epoch: u32,
    config: SessionConfig,
    time_weather: Option<(u8, u8, u32, u32)>,
    vehicles: HashMap<u32, VehicleState>,
}

struct ServerCfg {
    hostname: String,
    max_clients: u16,
    bind: String,
    resources: Vec<ResourceInfo>,
}

fn load_server_cfg() -> ServerCfg {
    let mut cfg = ServerCfg {
        hostname: "EZ VI - Leonida FreeRoam".to_string(),
        max_clients: 32,
        bind: "127.0.0.1:30120".to_string(),
        resources: Vec::new(),
    };
    let candidates = [
        std::env::var("EZ_SIXM_CFG").ok().map(std::path::PathBuf::from),
        Some(std::path::PathBuf::from("server.cfg")),
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("server.cfg"))),
    ];
    let Some(cfg_path) = candidates.into_iter().flatten().find(|p| p.exists()) else {
        return cfg;
    };
    let base_dir = cfg_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let Ok(text) = std::fs::read_to_string(&cfg_path) else {
        return cfg;
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("sv_hostname ") {
            cfg.hostname = rest.trim().trim_matches('"').to_string();
        } else if let Some(rest) = line.strip_prefix("sv_maxclients ") {
            if let Ok(n) = rest.trim().parse::<u16>() {
                cfg.max_clients = n.max(1);
            }
        } else if let Some(rest) = line.strip_prefix("endpoint_add_udp ") {
            cfg.bind = rest.trim().trim_matches('"').to_string();
        } else if let Some(rest) = line.strip_prefix("ensure ").or_else(|| line.strip_prefix("start ")) {
            let name = rest.trim();
            if name.is_empty() {
                continue;
            }
            let res_dir = base_dir.join("resources").join(name);
            let stream_dir = res_dir.join("stream");
            let stream_files = std::fs::read_dir(&stream_dir)
                .map(|rd| rd.filter_map(Result::ok).filter(|e| e.path().is_file()).count() as u32)
                .unwrap_or(0);
            let has_manifest = res_dir.join("fxmanifest.lua").exists();
            println!("[sixm-server] ensure {name} (manifest={has_manifest} stream_files={stream_files})");
            cfg.resources.push(ResourceInfo {
                name: name.to_string(),
                stream_files,
            });
        }
    }
    cfg
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) if v.trim() == "0" || v.eq_ignore_ascii_case("false") => false,
        Ok(v) if v.trim() == "1" || v.eq_ignore_ascii_case("true") => true,
        _ => default,
    }
}

fn env_u16(name: &str, default: u16) -> u16 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn broadcast_roster(
    socket: &UdpSocket,
    session_id: u32,
    session: &Session,
    peers: &HashMap<SocketAddr, Player>,
) {
    let mut members = Vec::new();
    let mut addrs = Vec::new();
    for (addr, p) in peers {
        if p.session_id == session_id {
            addrs.push(*addr);
            members.push(RosterMember {
                net_id: p.state.net_id,
                name: p.name.clone(),
                model_hash: p.model_hash,
                ping_ms: p.ping_ms,
            });
        }
    }
    if addrs.is_empty() {
        return;
    }
    members.sort_by_key(|m| m.net_id);
    let pkt = Packet::Roster {
        session_id,
        epoch: session.epoch,
        host_id: session.host_id,
        config: session.config,
        members,
    }
    .encode();
    for addr in addrs {
        let _ = socket.send_to(&pkt, addr);
    }
}

fn main() -> std::io::Result<()> {
    let srv_cfg = load_server_cfg();
    let bind = std::env::var("EZ_SIXM_BIND").unwrap_or_else(|_| srv_cfg.bind.clone());
    let manifest_pkt = Packet::ResourceManifest {
        server_name: srv_cfg.hostname.clone(),
        max_clients: srv_cfg.max_clients,
        resources: srv_cfg.resources.clone(),
    }
    .encode();
    let friendly_fire = env_flag("EZ_SIXM_FRIENDLY_FIRE", true);
    let sync_world = env_flag("EZ_SIXM_SYNC_WORLD", true);
    let share_blips = env_flag("EZ_SIXM_SHARE_BLIPS", true);
    let share_waypoints = env_flag("EZ_SIXM_SHARE_WAYPOINTS", true);
    let shared_radius_m = env_u16("EZ_SIXM_SHARED_RADIUS_M", 350);

    let mut world_flags: u32 = 0;
    if env_flag("EZ_SIXM_NO_STOCK_BLIPS", true) {
        world_flags |= FLAG_NO_STOCK_BLIPS;
    }
    if env_flag("EZ_SIXM_NO_STOCK_NPCS", true) {
        world_flags |= FLAG_NO_STOCK_NPCS;
    }
    if friendly_fire {
        world_flags |= FLAG_FRIENDLY_FIRE;
    }
    if sync_world {
        world_flags |= FLAG_SYNC_WORLD;
    }
    if share_waypoints {
        world_flags |= FLAG_SHARE_WAYPOINTS;
    }

    let socket = UdpSocket::bind(&bind)?;
    socket.set_read_timeout(Some(Duration::from_millis(25)))?;
    println!(
        "[sixm-server] '{}' listening on {bind} (max_clients={} resources={} proto=v2 flags=0x{world_flags:x})",
        srv_cfg.hostname,
        srv_cfg.max_clients,
        srv_cfg.resources.len()
    );

    let mut next_id: u32 = 1;
    let mut peers: HashMap<SocketAddr, Player> = HashMap::new();
    let mut sessions: HashMap<u32, Session> = HashMap::new();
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
                            let is_new = !peers.contains_key(&addr);
                            let entry = peers.entry(addr).or_insert_with(|| {
                                let id = next_id;
                                next_id += 1;
                                println!(
                                    "[sixm-server] + peer #{id} ({clean_name}) session=0 from {addr}"
                                );
                                Player {
                                    state: PlayerState {
                                        net_id: id,
                                        ..Default::default()
                                    },
                                    name: clean_name.clone(),
                                    session_id: 0,
                                    model_hash: 0,
                                    ping_ms: 0,
                                    last_logged_pos: [0.0; 3],
                                    last_seen: Instant::now(),
                                    last_pos_log: Instant::now() - Duration::from_secs(10),
                                }
                            });
                            entry.last_seen = Instant::now();
                            let net_id = entry.state.net_id;
                            let session = sessions.entry(0).or_insert_with(|| Session {
                                password_hash: 0,
                                host_id: net_id,
                                epoch: 0,
                                config: SessionConfig {
                                    session_id: 0,
                                    friendly_fire,
                                    sync_world,
                                    shared_radius_m,
                                    share_blips,
                                    share_waypoints,
                                },
                                time_weather: None,
                                vehicles: HashMap::new(),
                            });
                            if is_new {
                                session.epoch = session.epoch.wrapping_add(1);
                            }
                            let reply = Packet::Welcome {
                                net_id,
                                server_tick: tick,
                                world_flags,
                            }
                            .encode();
                            let _ = socket.send_to(&reply, addr);
                            let _ = socket.send_to(&manifest_pkt, addr);
                            if is_new {
                                broadcast_roster(&socket, 0, session, &peers);
                                if let Some((h, m, rate, w)) = session.time_weather {
                                    let tw = Packet::TimeWeather {
                                        clock_hour: h,
                                        clock_min: m,
                                        clock_rate_ms: rate,
                                        weather_hash: w,
                                    }
                                    .encode();
                                    let _ = socket.send_to(&tw, addr);
                                }
                            }
                        }
                        Packet::Join {
                            name,
                            session_id,
                            password_hash,
                            model_hash,
                        } => {
                            let clean_name = if name.trim().is_empty() {
                                "player".to_string()
                            } else {
                                name.trim().to_string()
                            };
                            if let Some(existing) = sessions.get(&session_id) {
                                if existing.password_hash != 0
                                    && existing.password_hash != password_hash
                                {
                                    let denied = Packet::JoinDenied {
                                        reason: "wrong session password".to_string(),
                                    }
                                    .encode();
                                    let _ = socket.send_to(&denied, addr);
                                    continue;
                                }
                            }
                            let is_new = !peers.contains_key(&addr);
                            let entry = peers.entry(addr).or_insert_with(|| {
                                let id = next_id;
                                next_id += 1;
                                println!(
                                    "[sixm-server] + peer #{id} ({clean_name}) session=0x{session_id:08x} from {addr}"
                                );
                                Player {
                                    state: PlayerState {
                                        net_id: id,
                                        ..Default::default()
                                    },
                                    name: clean_name.clone(),
                                    session_id,
                                    model_hash,
                                    ping_ms: 0,
                                    last_logged_pos: [0.0; 3],
                                    last_seen: Instant::now(),
                                    last_pos_log: Instant::now() - Duration::from_secs(10),
                                }
                            });
                            entry.last_seen = Instant::now();
                            entry.session_id = session_id;
                            entry.model_hash = model_hash;
                            let net_id = entry.state.net_id;

                            let session = sessions.entry(session_id).or_insert_with(|| Session {
                                password_hash,
                                host_id: net_id,
                                epoch: 0,
                                config: SessionConfig {
                                    session_id,
                                    friendly_fire,
                                    sync_world,
                                    shared_radius_m,
                                    share_blips,
                                    share_waypoints,
                                },
                                time_weather: None,
                                vehicles: HashMap::new(),
                            });
                            if is_new {
                                session.epoch = session.epoch.wrapping_add(1);
                            }
                            let reply = Packet::Welcome {
                                net_id,
                                server_tick: tick,
                                world_flags,
                            }
                            .encode();
                            let _ = socket.send_to(&reply, addr);
                            let _ = socket.send_to(&manifest_pkt, addr);
                            if is_new {
                                broadcast_roster(&socket, session_id, session, &peers);
                                if let Some((h, m, rate, w)) = session.time_weather {
                                    let tw = Packet::TimeWeather {
                                        clock_hour: h,
                                        clock_min: m,
                                        clock_rate_ms: rate,
                                        weather_hash: w,
                                    }
                                    .encode();
                                    let _ = socket.send_to(&tw, addr);
                                }
                            }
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
                                        "[sixm-server] peer #{} ({}) s=0x{:x} pos=({:.2}, {:.2}, {:.2})",
                                        p.state.net_id, p.name, p.session_id, s.x, s.y, s.z
                                    );
                                }
                            }
                        }
                        Packet::Chat { text, .. } => {
                            let clean = text.trim();
                            if !clean.is_empty() {
                                if let Some(sender) = peers.get(&addr) {
                                    let sid = sender.session_id;
                                    println!("[sixm-server] chat [0x{sid:x}] <{}> {}", sender.name, clean);
                                    let out = Packet::Chat {
                                        sender_id: sender.state.net_id,
                                        name: sender.name.clone(),
                                        text: clean.to_string(),
                                    }
                                    .encode();
                                    for (peer_addr, peer) in &peers {
                                        if peer.session_id == sid {
                                            let _ = socket.send_to(&out, peer_addr);
                                        }
                                    }
                                }
                            }
                        }
                        Packet::TimeWeather {
                            clock_hour,
                            clock_min,
                            clock_rate_ms,
                            weather_hash,
                        } => {
                            if let Some(sender) = peers.get(&addr) {
                                let sid = sender.session_id;
                                let is_host = sessions
                                    .get(&sid)
                                    .is_some_and(|s| s.host_id == sender.state.net_id);
                                if is_host {
                                    if let Some(s) = sessions.get_mut(&sid) {
                                        s.time_weather =
                                            Some((clock_hour, clock_min, clock_rate_ms, weather_hash));
                                    }
                                    let out = Packet::TimeWeather {
                                        clock_hour,
                                        clock_min,
                                        clock_rate_ms,
                                        weather_hash,
                                    }
                                    .encode();
                                    for (peer_addr, peer) in &peers {
                                        if peer.session_id == sid && *peer_addr != addr {
                                            let _ = socket.send_to(&out, peer_addr);
                                        }
                                    }
                                }
                            }
                        }
                        Packet::Waypoint { active, x, y, .. } => {
                            if let Some(sender) = peers.get(&addr) {
                                let sid = sender.session_id;
                                let out = Packet::Waypoint {
                                    net_id: sender.state.net_id,
                                    active,
                                    x,
                                    y,
                                }
                                .encode();
                                for (peer_addr, peer) in &peers {
                                    if peer.session_id == sid && *peer_addr != addr {
                                        let _ = socket.send_to(&out, peer_addr);
                                    }
                                }
                            }
                        }
                        Packet::Summon {
                            target_id, x, y, z, ..
                        } => {
                            if let Some(sender) = peers.get(&addr) {
                                let sid = sender.session_id;
                                let out = Packet::Summon {
                                    from_id: sender.state.net_id,
                                    target_id,
                                    x,
                                    y,
                                    z,
                                }
                                .encode();
                                for (peer_addr, peer) in &peers {
                                    if peer.session_id == sid
                                        && (target_id == 0 || peer.state.net_id == target_id)
                                    {
                                        let _ = socket.send_to(&out, peer_addr);
                                    }
                                }
                            }
                        }
                        Packet::WorldEvent { kind, .. } => {
                            if let Some(sender) = peers.get(&addr) {
                                let sid = sender.session_id;
                                let out = Packet::WorldEvent {
                                    sender_id: sender.state.net_id,
                                    kind,
                                }
                                .encode();
                                for (peer_addr, peer) in &peers {
                                    if peer.session_id == sid && *peer_addr != addr {
                                        let _ = socket.send_to(&out, peer_addr);
                                    }
                                }
                            }
                        }
                        Packet::VehicleSync { vehicles, .. } => {
                            if let Some(sender) = peers.get_mut(&addr) {
                                sender.last_seen = Instant::now();
                                let sid = sender.session_id;
                                let pid = sender.state.net_id;
                                if let Some(s) = sessions.get_mut(&sid) {
                                    for mut v in vehicles {
                                        v.owner_id = pid;
                                        let key = if v.veh_net_id != 0 { v.veh_net_id } else { pid };
                                        v.veh_net_id = key;
                                        s.vehicles.insert(key, v);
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
            let mut dirty_sessions = Vec::new();
            peers.retain(|addr, p| {
                let alive = now.duration_since(p.last_seen) < Duration::from_secs(15);
                if !alive {
                    println!(
                        "[sixm-server] - peer #{} ({}) timed out",
                        p.state.net_id, addr
                    );
                    if !dirty_sessions.contains(&p.session_id) {
                        dirty_sessions.push(p.session_id);
                    }
                }
                alive
            });

            for sid in dirty_sessions {
                let remaining: Vec<u32> = peers
                    .values()
                    .filter(|p| p.session_id == sid)
                    .map(|p| p.state.net_id)
                    .collect();
                if remaining.is_empty() {
                    sessions.remove(&sid);
                } else if let Some(s) = sessions.get_mut(&sid) {
                    if !remaining.contains(&s.host_id) {
                        s.host_id = *remaining.iter().min().unwrap_or(&0);
                    }
                    s.epoch = s.epoch.wrapping_add(1);
                    broadcast_roster(&socket, sid, s, &peers);
                }
            }

            for &sid in sessions.keys() {
                let mut session_peers = Vec::new();
                let mut addrs = Vec::new();
                for (addr, p) in &peers {
                    if p.session_id == sid {
                        session_peers.push(p.state);
                        addrs.push(*addr);
                    }
                }
                if session_peers.len() > 1 {
                    let snap = Packet::Snapshot {
                        server_tick: tick,
                        peers: session_peers,
                    }
                    .encode();
                    for addr in &addrs {
                        let _ = socket.send_to(&snap, addr);
                    }
                    if let Some(s) = sessions.get(&sid)
                        && !s.vehicles.is_empty()
                    {
                        let vsync = Packet::VehicleSync {
                            server_tick: tick,
                            vehicles: s.vehicles.values().copied().collect(),
                        }
                        .encode();
                        for addr in &addrs {
                            let _ = socket.send_to(&vsync, addr);
                        }
                    }
                }
            }
        }
    }
}
