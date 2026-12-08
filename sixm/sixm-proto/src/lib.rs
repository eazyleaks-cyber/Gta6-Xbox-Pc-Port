pub const MAGIC: [u8; 4] = *b"SIXM";
pub const VERSION: u8 = 2;

pub const FLAG_NO_STOCK_BLIPS: u32 = 1 << 0;
pub const FLAG_NO_STOCK_NPCS: u32 = 1 << 1;
pub const FLAG_FRIENDLY_FIRE: u32 = 1 << 2;
pub const FLAG_SYNC_WORLD: u32 = 1 << 3;
pub const FLAG_SHARE_WAYPOINTS: u32 = 1 << 4;

pub const STATE_HAVE_PED: u32 = 1 << 0;
pub const STATE_CROUCH: u32 = 1 << 1;
pub const STATE_AIMING: u32 = 1 << 2;
pub const STATE_IN_VEHICLE: u32 = 1 << 3;
pub const STATE_DEAD: u32 = 1 << 4;

pub fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in s.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn fnv1a32(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in s.as_bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerState {
    pub net_id: u32,
    pub tick: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionConfig {
    pub session_id: u32,
    pub friendly_fire: bool,
    pub sync_world: bool,
    pub shared_radius_m: u16,
    pub share_blips: bool,
    pub share_waypoints: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterMember {
    pub net_id: u32,
    pub name: String,
    pub model_hash: u32,
    pub ping_ms: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VehicleState {
    pub veh_net_id: u32,
    pub owner_id: u32,
    pub model_hash: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub seat: i8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceInfo {
    pub name: String,
    pub stream_files: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldEventKind {
    Explosion {
        x: f32,
        y: f32,
        z: f32,
        exp_type: u16,
    },
    Wanted {
        stars: u8,
    },
    PedKill {
        slot: u32,
        x: f32,
        y: f32,
        weapon_hash: u32,
    },
    VehicleWreck {
        model_hash: u32,
        x: f32,
        y: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Packet {
    Hello {
        name: String,
    },
    Welcome {
        net_id: u32,
        server_tick: u32,
        world_flags: u32,
    },
    Ping {
        client_ms: u64,
    },
    Pong {
        client_ms: u64,
        server_tick: u32,
    },
    State(PlayerState),
    Snapshot {
        server_tick: u32,
        peers: Vec<PlayerState>,
    },
    Chat {
        sender_id: u32,
        name: String,
        text: String,
    },
    Join {
        name: String,
        session_id: u32,
        password_hash: u64,
        model_hash: u32,
    },
    JoinDenied {
        reason: String,
    },
    Roster {
        session_id: u32,
        epoch: u32,
        host_id: u32,
        config: SessionConfig,
        members: Vec<RosterMember>,
    },
    TimeWeather {
        clock_hour: u8,
        clock_min: u8,
        clock_rate_ms: u32,
        weather_hash: u32,
    },
    Waypoint {
        net_id: u32,
        active: bool,
        x: f32,
        y: f32,
    },
    Summon {
        from_id: u32,
        target_id: u32,
        x: f32,
        y: f32,
        z: f32,
    },
    WorldEvent {
        sender_id: u32,
        kind: WorldEventKind,
    },
    VehicleSync {
        server_tick: u32,
        vehicles: Vec<VehicleState>,
    },
    ResourceManifest {
        server_name: String,
        max_clients: u16,
        resources: Vec<ResourceInfo>,
    },
}

fn push_str(buf: &mut Vec<u8>, s: &str, max_len: usize) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(max_len).min(u16::MAX as usize);
    buf.extend_from_slice(&(len as u16).to_le_bytes());
    buf.extend_from_slice(&bytes[..len]);
}

fn read_str(cur: &mut &[u8]) -> Option<String> {
    let len = read_u16(cur)? as usize;
    if cur.len() < len {
        return None;
    }
    let (head, rest) = cur.split_at(len);
    *cur = rest;
    Some(String::from_utf8_lossy(head).into_owned())
}

fn read_u8(cur: &mut &[u8]) -> Option<u8> {
    let (&b, rest) = cur.split_first()?;
    *cur = rest;
    Some(b)
}

fn read_bool(cur: &mut &[u8]) -> Option<bool> {
    Some(read_u8(cur)? != 0)
}

fn read_u16(cur: &mut &[u8]) -> Option<u16> {
    if cur.len() < 2 {
        return None;
    }
    let (head, rest) = cur.split_at(2);
    *cur = rest;
    Some(u16::from_le_bytes(head.try_into().ok()?))
}

fn read_u32(cur: &mut &[u8]) -> Option<u32> {
    if cur.len() < 4 {
        return None;
    }
    let (head, rest) = cur.split_at(4);
    *cur = rest;
    Some(u32::from_le_bytes(head.try_into().ok()?))
}

fn read_u64(cur: &mut &[u8]) -> Option<u64> {
    if cur.len() < 8 {
        return None;
    }
    let (head, rest) = cur.split_at(8);
    *cur = rest;
    Some(u64::from_le_bytes(head.try_into().ok()?))
}

fn read_f32(cur: &mut &[u8]) -> Option<f32> {
    let v = f32::from_le_bytes(read_u32(cur)?.to_le_bytes());
    v.is_finite().then_some(v)
}

fn push_state(buf: &mut Vec<u8>, s: &PlayerState) {
    buf.extend_from_slice(&s.net_id.to_le_bytes());
    buf.extend_from_slice(&s.tick.to_le_bytes());
    buf.extend_from_slice(&s.x.to_le_bytes());
    buf.extend_from_slice(&s.y.to_le_bytes());
    buf.extend_from_slice(&s.z.to_le_bytes());
    buf.extend_from_slice(&s.heading.to_le_bytes());
    buf.extend_from_slice(&s.vx.to_le_bytes());
    buf.extend_from_slice(&s.vy.to_le_bytes());
    buf.extend_from_slice(&s.vz.to_le_bytes());
    buf.extend_from_slice(&s.flags.to_le_bytes());
}

fn read_state(cur: &mut &[u8]) -> Option<PlayerState> {
    Some(PlayerState {
        net_id: read_u32(cur)?,
        tick: read_u32(cur)?,
        x: read_f32(cur)?,
        y: read_f32(cur)?,
        z: read_f32(cur)?,
        heading: read_f32(cur)?,
        vx: read_f32(cur)?,
        vy: read_f32(cur)?,
        vz: read_f32(cur)?,
        flags: read_u32(cur)?,
    })
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(96);
        buf.extend_from_slice(&MAGIC);
        buf.push(VERSION);
        match self {
            Packet::Hello { name } => {
                buf.push(1);
                push_str(&mut buf, name, 64);
            }
            Packet::Welcome {
                net_id,
                server_tick,
                world_flags,
            } => {
                buf.push(2);
                buf.extend_from_slice(&net_id.to_le_bytes());
                buf.extend_from_slice(&server_tick.to_le_bytes());
                buf.extend_from_slice(&world_flags.to_le_bytes());
            }
            Packet::Ping { client_ms } => {
                buf.push(3);
                buf.extend_from_slice(&client_ms.to_le_bytes());
            }
            Packet::Pong {
                client_ms,
                server_tick,
            } => {
                buf.push(4);
                buf.extend_from_slice(&client_ms.to_le_bytes());
                buf.extend_from_slice(&server_tick.to_le_bytes());
            }
            Packet::State(s) => {
                buf.push(5);
                push_state(&mut buf, s);
            }
            Packet::Snapshot { server_tick, peers } => {
                buf.push(6);
                buf.extend_from_slice(&server_tick.to_le_bytes());
                let count = peers.len().min(64) as u16;
                buf.extend_from_slice(&count.to_le_bytes());
                for p in peers.iter().take(count as usize) {
                    push_state(&mut buf, p);
                }
            }
            Packet::Chat {
                sender_id,
                name,
                text,
            } => {
                buf.push(7);
                buf.extend_from_slice(&sender_id.to_le_bytes());
                push_str(&mut buf, name, 64);
                push_str(&mut buf, text, 512);
            }
            Packet::Join {
                name,
                session_id,
                password_hash,
                model_hash,
            } => {
                buf.push(8);
                push_str(&mut buf, name, 64);
                buf.extend_from_slice(&session_id.to_le_bytes());
                buf.extend_from_slice(&password_hash.to_le_bytes());
                buf.extend_from_slice(&model_hash.to_le_bytes());
            }
            Packet::JoinDenied { reason } => {
                buf.push(9);
                push_str(&mut buf, reason, 128);
            }
            Packet::Roster {
                session_id,
                epoch,
                host_id,
                config,
                members,
            } => {
                buf.push(10);
                buf.extend_from_slice(&session_id.to_le_bytes());
                buf.extend_from_slice(&epoch.to_le_bytes());
                buf.extend_from_slice(&host_id.to_le_bytes());
                buf.extend_from_slice(&config.session_id.to_le_bytes());
                buf.push(u8::from(config.friendly_fire));
                buf.push(u8::from(config.sync_world));
                buf.extend_from_slice(&config.shared_radius_m.to_le_bytes());
                buf.push(u8::from(config.share_blips));
                buf.push(u8::from(config.share_waypoints));
                let count = members.len().min(64) as u16;
                buf.extend_from_slice(&count.to_le_bytes());
                for m in members.iter().take(count as usize) {
                    buf.extend_from_slice(&m.net_id.to_le_bytes());
                    push_str(&mut buf, &m.name, 64);
                    buf.extend_from_slice(&m.model_hash.to_le_bytes());
                    buf.extend_from_slice(&m.ping_ms.to_le_bytes());
                }
            }
            Packet::TimeWeather {
                clock_hour,
                clock_min,
                clock_rate_ms,
                weather_hash,
            } => {
                buf.push(11);
                buf.push(*clock_hour);
                buf.push(*clock_min);
                buf.extend_from_slice(&clock_rate_ms.to_le_bytes());
                buf.extend_from_slice(&weather_hash.to_le_bytes());
            }
            Packet::Waypoint {
                net_id,
                active,
                x,
                y,
            } => {
                buf.push(12);
                buf.extend_from_slice(&net_id.to_le_bytes());
                buf.push(u8::from(*active));
                buf.extend_from_slice(&x.to_le_bytes());
                buf.extend_from_slice(&y.to_le_bytes());
            }
            Packet::Summon {
                from_id,
                target_id,
                x,
                y,
                z,
            } => {
                buf.push(13);
                buf.extend_from_slice(&from_id.to_le_bytes());
                buf.extend_from_slice(&target_id.to_le_bytes());
                buf.extend_from_slice(&x.to_le_bytes());
                buf.extend_from_slice(&y.to_le_bytes());
                buf.extend_from_slice(&z.to_le_bytes());
            }
            Packet::WorldEvent { sender_id, kind } => {
                buf.push(14);
                buf.extend_from_slice(&sender_id.to_le_bytes());
                match kind {
                    WorldEventKind::Explosion { x, y, z, exp_type } => {
                        buf.push(1);
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                        buf.extend_from_slice(&z.to_le_bytes());
                        buf.extend_from_slice(&exp_type.to_le_bytes());
                    }
                    WorldEventKind::Wanted { stars } => {
                        buf.push(2);
                        buf.push(*stars);
                    }
                    WorldEventKind::PedKill {
                        slot,
                        x,
                        y,
                        weapon_hash,
                    } => {
                        buf.push(3);
                        buf.extend_from_slice(&slot.to_le_bytes());
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                        buf.extend_from_slice(&weapon_hash.to_le_bytes());
                    }
                    WorldEventKind::VehicleWreck { model_hash, x, y } => {
                        buf.push(4);
                        buf.extend_from_slice(&model_hash.to_le_bytes());
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                    }
                }
            }
            Packet::VehicleSync { server_tick, vehicles } => {
                buf.push(15);
                buf.extend_from_slice(&server_tick.to_le_bytes());
                let count = vehicles.len().min(64) as u16;
                buf.extend_from_slice(&count.to_le_bytes());
                for v in vehicles.iter().take(64) {
                    buf.extend_from_slice(&v.veh_net_id.to_le_bytes());
                    buf.extend_from_slice(&v.owner_id.to_le_bytes());
                    buf.extend_from_slice(&v.model_hash.to_le_bytes());
                    buf.extend_from_slice(&v.x.to_le_bytes());
                    buf.extend_from_slice(&v.y.to_le_bytes());
                    buf.extend_from_slice(&v.z.to_le_bytes());
                    buf.extend_from_slice(&v.heading.to_le_bytes());
                    buf.extend_from_slice(&v.vx.to_le_bytes());
                    buf.extend_from_slice(&v.vy.to_le_bytes());
                    buf.extend_from_slice(&v.vz.to_le_bytes());
                    buf.push(v.seat as u8);
                }
            }
            Packet::ResourceManifest {
                server_name,
                max_clients,
                resources,
            } => {
                buf.push(16);
                push_str(&mut buf, server_name, 64);
                buf.extend_from_slice(&max_clients.to_le_bytes());
                let count = resources.len().min(64) as u16;
                buf.extend_from_slice(&count.to_le_bytes());
                for r in resources.iter().take(64) {
                    push_str(&mut buf, &r.name, 48);
                    buf.extend_from_slice(&r.stream_files.to_le_bytes());
                }
            }
        }
        buf
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 6 || bytes[..4] != MAGIC || bytes[4] != VERSION {
            return None;
        }
        let mut cur = &bytes[5..];
        let kind = read_u8(&mut cur)?;
        match kind {
            1 => Some(Packet::Hello {
                name: read_str(&mut cur)?,
            }),
            2 => Some(Packet::Welcome {
                net_id: read_u32(&mut cur)?,
                server_tick: read_u32(&mut cur)?,
                world_flags: read_u32(&mut cur)?,
            }),
            3 => Some(Packet::Ping {
                client_ms: read_u64(&mut cur)?,
            }),
            4 => Some(Packet::Pong {
                client_ms: read_u64(&mut cur)?,
                server_tick: read_u32(&mut cur)?,
            }),
            5 => Some(Packet::State(read_state(&mut cur)?)),
            6 => {
                let server_tick = read_u32(&mut cur)?;
                let count = read_u16(&mut cur)? as usize;
                let mut peers = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    peers.push(read_state(&mut cur)?);
                }
                Some(Packet::Snapshot { server_tick, peers })
            }
            7 => Some(Packet::Chat {
                sender_id: read_u32(&mut cur)?,
                name: read_str(&mut cur)?,
                text: read_str(&mut cur)?,
            }),
            8 => Some(Packet::Join {
                name: read_str(&mut cur)?,
                session_id: read_u32(&mut cur)?,
                password_hash: read_u64(&mut cur)?,
                model_hash: read_u32(&mut cur)?,
            }),
            9 => Some(Packet::JoinDenied {
                reason: read_str(&mut cur)?,
            }),
            10 => {
                let session_id = read_u32(&mut cur)?;
                let epoch = read_u32(&mut cur)?;
                let host_id = read_u32(&mut cur)?;
                let config = SessionConfig {
                    session_id: read_u32(&mut cur)?,
                    friendly_fire: read_bool(&mut cur)?,
                    sync_world: read_bool(&mut cur)?,
                    shared_radius_m: read_u16(&mut cur)?,
                    share_blips: read_bool(&mut cur)?,
                    share_waypoints: read_bool(&mut cur)?,
                };
                let count = read_u16(&mut cur)? as usize;
                let mut members = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    members.push(RosterMember {
                        net_id: read_u32(&mut cur)?,
                        name: read_str(&mut cur)?,
                        model_hash: read_u32(&mut cur)?,
                        ping_ms: read_u16(&mut cur)?,
                    });
                }
                Some(Packet::Roster {
                    session_id,
                    epoch,
                    host_id,
                    config,
                    members,
                })
            }
            11 => Some(Packet::TimeWeather {
                clock_hour: read_u8(&mut cur)?,
                clock_min: read_u8(&mut cur)?,
                clock_rate_ms: read_u32(&mut cur)?,
                weather_hash: read_u32(&mut cur)?,
            }),
            12 => Some(Packet::Waypoint {
                net_id: read_u32(&mut cur)?,
                active: read_bool(&mut cur)?,
                x: read_f32(&mut cur)?,
                y: read_f32(&mut cur)?,
            }),
            13 => Some(Packet::Summon {
                from_id: read_u32(&mut cur)?,
                target_id: read_u32(&mut cur)?,
                x: read_f32(&mut cur)?,
                y: read_f32(&mut cur)?,
                z: read_f32(&mut cur)?,
            }),
            14 => {
                let sender_id = read_u32(&mut cur)?;
                let ev_kind = read_u8(&mut cur)?;
                let kind = match ev_kind {
                    1 => WorldEventKind::Explosion {
                        x: read_f32(&mut cur)?,
                        y: read_f32(&mut cur)?,
                        z: read_f32(&mut cur)?,
                        exp_type: read_u16(&mut cur)?,
                    },
                    2 => WorldEventKind::Wanted {
                        stars: read_u8(&mut cur)?,
                    },
                    3 => WorldEventKind::PedKill {
                        slot: read_u32(&mut cur)?,
                        x: read_f32(&mut cur)?,
                        y: read_f32(&mut cur)?,
                        weapon_hash: read_u32(&mut cur)?,
                    },
                    4 => WorldEventKind::VehicleWreck {
                        model_hash: read_u32(&mut cur)?,
                        x: read_f32(&mut cur)?,
                        y: read_f32(&mut cur)?,
                    },
                    _ => return None,
                };
                Some(Packet::WorldEvent { sender_id, kind })
            }
            15 => {
                let server_tick = read_u32(&mut cur)?;
                let count = read_u16(&mut cur)? as usize;
                let mut vehicles = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    vehicles.push(VehicleState {
                        veh_net_id: read_u32(&mut cur)?,
                        owner_id: read_u32(&mut cur)?,
                        model_hash: read_u32(&mut cur)?,
                        x: read_f32(&mut cur)?,
                        y: read_f32(&mut cur)?,
                        z: read_f32(&mut cur)?,
                        heading: read_f32(&mut cur)?,
                        vx: read_f32(&mut cur)?,
                        vy: read_f32(&mut cur)?,
                        vz: read_f32(&mut cur)?,
                        seat: read_u8(&mut cur)? as i8,
                    });
                }
                Some(Packet::VehicleSync { server_tick, vehicles })
            }
            16 => {
                let server_name = read_str(&mut cur)?;
                let max_clients = read_u16(&mut cur)?;
                let count = read_u16(&mut cur)? as usize;
                let mut resources = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    resources.push(ResourceInfo {
                        name: read_str(&mut cur)?,
                        stream_files: read_u32(&mut cur)?,
                    });
                }
                Some(Packet::ResourceManifest {
                    server_name,
                    max_clients,
                    resources,
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_packets() {
        let cases = [
            Packet::Hello {
                name: "ez-vi".to_string(),
            },
            Packet::Welcome {
                net_id: 7,
                server_tick: 420,
                world_flags: FLAG_NO_STOCK_BLIPS | FLAG_NO_STOCK_NPCS | FLAG_FRIENDLY_FIRE,
            },
            Packet::Ping {
                client_ms: 123456789,
            },
            Packet::Pong {
                client_ms: 123456789,
                server_tick: 421,
            },
            Packet::State(PlayerState {
                net_id: 7,
                tick: 99,
                x: -2355.5,
                y: -5521.25,
                z: 6.75,
                heading: 1.5,
                vx: 0.1,
                vy: -0.2,
                vz: 0.0,
                flags: STATE_HAVE_PED | STATE_AIMING,
            }),
            Packet::Snapshot {
                server_tick: 500,
                peers: vec![PlayerState {
                    net_id: 1,
                    tick: 10,
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                    heading: 0.5,
                    vx: 0.0,
                    vy: 0.0,
                    vz: 0.0,
                    flags: 0,
                }],
            },
            Packet::Chat {
                sender_id: 1,
                name: "ez-vi".to_string(),
                text: "sixm live".to_string(),
            },
            Packet::Join {
                name: "eazy".to_string(),
                session_id: 6767,
                password_hash: fnv1a64("vice"),
                model_hash: 0x1234_5678,
            },
            Packet::JoinDenied {
                reason: "wrong session password".to_string(),
            },
            Packet::Roster {
                session_id: 6767,
                epoch: 3,
                host_id: 1,
                config: SessionConfig {
                    session_id: 6767,
                    friendly_fire: true,
                    sync_world: true,
                    shared_radius_m: 350,
                    share_blips: true,
                    share_waypoints: true,
                },
                members: vec![RosterMember {
                    net_id: 1,
                    name: "eazy".to_string(),
                    model_hash: 0x1234_5678,
                    ping_ms: 24,
                }],
            },
            Packet::TimeWeather {
                clock_hour: 21,
                clock_min: 45,
                clock_rate_ms: 2000,
                weather_hash: 0xdead_beef,
            },
            Packet::Waypoint {
                net_id: 1,
                active: true,
                x: 420.5,
                y: -120.25,
            },
            Packet::Summon {
                from_id: 1,
                target_id: 2,
                x: 10.0,
                y: 20.0,
                z: 30.0,
            },
            Packet::WorldEvent {
                sender_id: 1,
                kind: WorldEventKind::Explosion {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                    exp_type: 9,
                },
            },
            Packet::WorldEvent {
                sender_id: 2,
                kind: WorldEventKind::Wanted { stars: 3 },
            },
            Packet::WorldEvent {
                sender_id: 1,
                kind: WorldEventKind::PedKill {
                    slot: 44,
                    x: 5.0,
                    y: 6.0,
                    weapon_hash: 0x1b06_d571,
                },
            },
            Packet::WorldEvent {
                sender_id: 2,
                kind: WorldEventKind::VehicleWreck {
                    model_hash: 0xabcd_1234,
                    x: -10.0,
                    y: 25.0,
                },
            },
        ];

        for pkt in cases {
            let encoded = pkt.encode();
            let decoded = Packet::decode(&encoded).expect("decode failed");
            assert_eq!(pkt, decoded);
        }
        assert!(Packet::decode(b"BAD!").is_none());
    }
}
