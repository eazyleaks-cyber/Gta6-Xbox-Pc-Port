pub const MAGIC: [u8; 4] = *b"SIXM";
pub const VERSION: u8 = 1;

pub const FLAG_NO_STOCK_BLIPS: u32 = 1 << 0;
pub const FLAG_NO_STOCK_NPCS: u32 = 1 << 1;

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
        let mut buf = Vec::with_capacity(64);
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
                world_flags: FLAG_NO_STOCK_BLIPS | FLAG_NO_STOCK_NPCS,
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
                flags: 1,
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
        ];

        for pkt in cases {
            let encoded = pkt.encode();
            let decoded = Packet::decode(&encoded).expect("decode failed");
            assert_eq!(pkt, decoded);
        }
        assert!(Packet::decode(b"BAD!").is_none());
    }
}
