use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use sixm_proto::{
    FLAG_NO_STOCK_BLIPS, FLAG_NO_STOCK_NPCS, Packet, PlayerState, RosterMember, STATE_HAVE_PED,
    STATE_IN_VEHICLE, SessionConfig, VehicleState, fnv1a32, fnv1a64,
};

const DLL_PROCESS_ATTACH: u32 = 1;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

const INGAME_TICK_RVA: usize = 0x0081_2620;
const INGAME_TICK_SIG: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x30];
const CREATE_PED_RVA: usize = 0x024A_6520;
const CREATE_PED_SIG: [u8; 5] = [0x41, 0x57, 0x41, 0x56, 0x56];
const MAP_MGR_RVA: usize = 0x074F_C260;
const BLIP_POOL_RVA: usize = 0x07BC_6828;
const BLIP_MGR_RVA: usize = 0x0999_ABD0;
const GET_BLIP_BY_ID_RVA: usize = 0x00C1_A850;
const LOCAL_PLAYER_MGR_RVA: usize = 0x0AB5_6E38;
const HANDLE_TO_PED_RVA: usize = 0x04DA_6540;
const ENTITY_POOL_RVA: usize = 0x099A_AFF8;
const REQUEST_MODEL_RVA: usize = 0x0446_1060;
const HAS_MODEL_LOADED_RVA: usize = 0x04F1_6110;
const CHEAT_SPAWN_VEHICLE_RVA: usize = 0x0301_1D30;
const CLOCK_SET_TIME_RVA: usize = 0x01AB_9B20;
const WEATHER_SET_NOW_PERSIST_RVA: usize = 0x0237_1E60;
const VEHICLE_REQUEST_FIX_RVA: usize = 0x01D1_B1C0;
const VEHICLE_DELETE_RVA: usize = 0x009E_A7E0;
const PLAYER_VEHICLE_PTR_RVA: usize = 0x0AB7_60C8;
const VT_SET_POSITION: usize = 0x178;

static PENDING_TIME_WEATHER: Mutex<Option<(u8, u8, u32)>> = Mutex::new(None);
static PENDING_TELEPORT: Mutex<Option<[f32; 3]>> = Mutex::new(None);
static PENDING_FIX_VEH: AtomicBool = AtomicBool::new(false);
static PENDING_DEL_VEH: AtomicBool = AtomicBool::new(false);
static LOCAL_IN_VEH: AtomicBool = AtomicBool::new(false);
static REMOTE_VEHICLES: Mutex<Vec<VehicleState>> = Mutex::new(Vec::new());

#[repr(C)]
struct CallContext {
    args: *mut u64,
    results: *mut u64,
    arg_cells: u32,
    result_cells: u32,
    rest: [u64; 16],
}

fn joaat(s: &str) -> u32 {
    let mut hash: u32 = 0;
    for b in s.bytes() {
        hash = hash.wrapping_add(u32::from(b.to_ascii_lowercase()));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

struct PendingSpawn {
    model: u64,
    requested: bool,
    started: Instant,
}

static PENDING_SPAWN: Mutex<Option<PendingSpawn>> = Mutex::new(None);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateThread(
        attrs: *mut c_void,
        stack_size: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        param: *mut c_void,
        flags: u32,
        thread_id: *mut u32,
    ) -> *mut c_void;
    fn VirtualAlloc(addr: *mut c_void, size: usize, alloc_type: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_protect: u32, old_protect: *mut u32) -> i32;
    fn FlushInstructionCache(proc: *mut c_void, base: *const c_void, size: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetModuleHandleA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

fn chat_push(msg: &str) {
    type PushFn = unsafe extern "C" fn(*const u8, usize);
    static FN: LazyLock<Option<PushFn>> = LazyLock::new(|| unsafe {
        let m = GetModuleHandleA(std::ptr::null());
        if m.is_null() {
            return None;
        }
        let p = GetProcAddress(m, b"ez_chat_push_message\0".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute::<*mut c_void, PushFn>(p))
        }
    });
    if let Some(f) = *FN {
        let bytes = msg.as_bytes();
        unsafe { f(bytes.as_ptr(), bytes.len()) };
    }
}

fn chat_poll() -> Option<String> {
    type PollFn = unsafe extern "C" fn(*mut u8, usize) -> usize;
    static FN: LazyLock<Option<PollFn>> = LazyLock::new(|| unsafe {
        let m = GetModuleHandleA(std::ptr::null());
        if m.is_null() {
            return None;
        }
        let p = GetProcAddress(m, b"ez_chat_poll_submitted\0".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute::<*mut c_void, PollFn>(p))
        }
    });
    let f = (*FN)?;
    let mut buf = [0u8; 256];
    let n = unsafe { f(buf.as_mut_ptr(), buf.len()) };
    if n == 0 {
        None
    } else {
        Some(String::from_utf8_lossy(&buf[..n]).into_owned())
    }
}

unsafe fn process_world_and_vehicle_actions(base: usize) {
    let cur_veh = unsafe { *((base + PLAYER_VEHICLE_PTR_RVA) as *const usize) };
    let in_veh = sane_ptr(cur_veh);
    LOCAL_IN_VEH.store(in_veh, Ordering::Relaxed);

    if PENDING_FIX_VEH.swap(false, Ordering::AcqRel) {
        if in_veh {
            let fix_ptr = base + VEHICLE_REQUEST_FIX_RVA;
            let sig_ok = unsafe { std::slice::from_raw_parts(fix_ptr as *const u8, 4) } == [0x56, 0x48, 0x83, 0xEC];
            if sig_ok {
                let fix_fn: extern "C" fn(usize) = unsafe { std::mem::transmute(fix_ptr) };
                fix_fn(cur_veh);
                chat_push("[SixM] Vehicle repaired.");
            }
        } else {
            chat_push("[SixM] Not in a vehicle.");
        }
    }

    if PENDING_DEL_VEH.swap(false, Ordering::AcqRel) {
        if in_veh {
            let del_ptr = base + VEHICLE_DELETE_RVA;
            let sig_ok = unsafe { std::slice::from_raw_parts(del_ptr as *const u8, 4) } == [0x56, 0x48, 0x83, 0xEC];
            if sig_ok {
                let del_fn: extern "C" fn(usize) = unsafe { std::mem::transmute(del_ptr) };
                del_fn(cur_veh);
                chat_push("[SixM] Vehicle deleted.");
            }
        } else {
            chat_push("[SixM] Not in a vehicle.");
        }
    }

    if let Ok(mut tp) = PENDING_TELEPORT.lock()
        && let Some([tx, ty, tz]) = tp.take()
    {
        let target_ent = if in_veh {
            cur_veh
        } else {
            let lp_mgr = unsafe { *((base + LOCAL_PLAYER_MGR_RVA) as *const usize) };
            let ped_handle = if sane_ptr(lp_mgr) {
                unsafe { *((lp_mgr + 0x9C) as *const u32) }
            } else {
                0
            };
            if ped_handle != 0 {
                let handle_to_ped: extern "C" fn(u32) -> usize =
                    unsafe { std::mem::transmute(base + HANDLE_TO_PED_RVA) };
                handle_to_ped(ped_handle)
            } else {
                0
            }
        };
        if sane_ptr(target_ent) {
            unsafe {
                let vt = *(target_ent as *const usize);
                if sane_ptr(vt) {
                    let fptr = *((vt + VT_SET_POSITION) as *const usize);
                    if sane_ptr(fptr) {
                        let set_pos: extern "C" fn(usize, *const [f32; 4], bool, bool, bool) =
                            std::mem::transmute(fptr);
                        let pos4 = [tx, ty, tz, 0.0f32];
                        set_pos(target_ent, &pos4, true, true, true);
                        chat_push(&format!("[SixM] Teleported to ({tx:.1}, {ty:.1}, {tz:.1})"));
                    }
                }
            }
        }
    }

    if let Ok(mut tw) = PENDING_TIME_WEATHER.lock()
        && let Some((h, m, w)) = tw.take()
    {
        unsafe {
            let clk_ptr = base + CLOCK_SET_TIME_RVA;
            if std::slice::from_raw_parts(clk_ptr as *const u8, 4) == [0x56, 0x57, 0x53, 0x48] {
                let set_clock: extern "C" fn(i32, i32, i32) = std::mem::transmute(clk_ptr);
                set_clock(i32::from(h % 24), i32::from(m % 60), 0);
            }
            if w != u32::MAX {
                let w_ptr = base + WEATHER_SET_NOW_PERSIST_RVA;
                if std::slice::from_raw_parts(w_ptr as *const u8, 4) == [0x56, 0x57, 0x48, 0x83] {
                    let set_weather: extern "C" fn(u32, u8) = std::mem::transmute(w_ptr);
                    set_weather(w, 0);
                }
            }
        }
    }
}

unsafe fn process_pending_spawn(base: usize) {
    let mut guard = match PENDING_SPAWN.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(mut req) = guard.take() else {
        return;
    };
    if req.started.elapsed() > Duration::from_secs(6) {
        chat_push("[SixM] Vehicle model load timed out.");
        return;
    }
    unsafe {
        let req_ptr = base + REQUEST_MODEL_RVA;
        let has_ptr = base + HAS_MODEL_LOADED_RVA;
        let spawn_ptr = base + CHEAT_SPAWN_VEHICLE_RVA;
        let has_sig = std::slice::from_raw_parts(has_ptr as *const u8, 4) == [0x41, 0x57, 0x41, 0x56];
        let spawn_sig = std::slice::from_raw_parts(spawn_ptr as *const u8, 4) == [0x56, 0x48, 0x81, 0xEC];
        if !has_sig || !spawn_sig {
            chat_push("[SixM] Vehicle spawner RVAs do not match binary.");
            return;
        }
        if !req.requested {
            let mut args = [req.model, 0u64];
            let mut results = [0u64; 4];
            let mut ctx = CallContext {
                args: args.as_mut_ptr(),
                results: results.as_mut_ptr(),
                arg_cells: 2,
                result_cells: 0,
                rest: [0; 16],
            };
            let req_fn: extern "C" fn(*mut CallContext) = std::mem::transmute(req_ptr);
            req_fn(&mut ctx);
            req.requested = true;
            *guard = Some(req);
            return;
        }
        let has_loaded: extern "C" fn(u32) -> bool = std::mem::transmute(has_ptr);
        if !has_loaded(req.model as u32) {
            *guard = Some(req);
            return;
        }
        let spawn_fn: extern "C" fn(u64) = std::mem::transmute(spawn_ptr);
        spawn_fn(req.model);
        chat_push(&format!("[SixM] Spawned 0x{:08X}", req.model as u32));
    }
}

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_INGAME_TICK: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_PED: AtomicUsize = AtomicUsize::new(0);
static HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static NO_STOCK_BLIPS: AtomicBool = AtomicBool::new(true);
static NO_STOCK_NPCS: AtomicBool = AtomicBool::new(true);
static TICK_COUNT: AtomicU64 = AtomicU64::new(0);
static BLIPS_HIDDEN_TOTAL: AtomicU64 = AtomicU64::new(0);
static NPCS_BLOCKED_TOTAL: AtomicU64 = AtomicU64::new(0);
static CREATE_PED_LOGS: AtomicU32 = AtomicU32::new(0);
static LAST_RTT_MS: AtomicU32 = AtomicU32::new(0);
static SESSION_HOST_ID: AtomicU32 = AtomicU32::new(0);
static SESSION_EPOCH: AtomicU32 = AtomicU32::new(0);
static ROSTER_MEMBERS: LazyLock<Mutex<Vec<RosterMember>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static SESSION_CFG: LazyLock<Mutex<SessionConfig>> =
    LazyLock::new(|| Mutex::new(SessionConfig::default()));
static PEER_WAYPOINTS: LazyLock<Mutex<HashMap<u32, (f32, f32)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static LOCAL_X: AtomicU32 = AtomicU32::new(0);
static LOCAL_Y: AtomicU32 = AtomicU32::new(0);
static LOCAL_Z: AtomicU32 = AtomicU32::new(0);
static LOCAL_H: AtomicU32 = AtomicU32::new(0);
static HAVE_PLAYER_PED: AtomicBool = AtomicBool::new(false);
static PROBE_DONE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug)]
struct RemotePeer {
    prev: PlayerState,
    curr: PlayerState,
    last_recv: Instant,
}

impl RemotePeer {
    fn interpolated(&self, now: Instant) -> [f32; 4] {
        let alpha = (now.duration_since(self.last_recv).as_secs_f32() / 0.033).clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * alpha;
        [
            lerp(self.prev.x, self.curr.x),
            lerp(self.prev.y, self.curr.y),
            lerp(self.prev.z, self.curr.z),
            lerp(self.prev.heading, self.curr.heading),
        ]
    }
}

static REMOTE_PEERS: LazyLock<Mutex<HashMap<u32, RemotePeer>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn log_line(msg: &str) {
    let path = std::env::var_os("EZ_SIXM_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("sixm_client.log"));
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{msg}");
    }
}

#[inline]
fn sane_ptr(p: usize) -> bool {
    p >= 0x1_0000 && (p >> 48) == 0
}

fn read_title_base() -> Option<usize> {
    let raw = std::env::var("EZ_TITLE_BASE").ok()?;
    let hex = raw.trim().strip_prefix("0x").unwrap_or(raw.trim());
    usize::from_str_radix(hex, 16).ok()
}

fn alloc_near(target: usize, size: usize) -> Option<*mut u8> {
    let step = 0x1_0000usize;
    let max_delta = 0x3FFF_0000usize;
    let mut delta = step;
    while delta <= max_delta {
        for cand in [target.saturating_add(delta), target.saturating_sub(delta)] {
            if cand < 0x1000_0000 {
                continue;
            }
            let p = unsafe {
                VirtualAlloc(
                    cand as *mut c_void,
                    size,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            if !p.is_null() {
                let diff = (p as isize) - (target as isize);
                if diff.abs() < 0x7FFF_0000 {
                    return Some(p as *mut u8);
                }
            }
        }
        delta = delta.saturating_add(step * 16);
    }
    None
}

unsafe fn write_abs_jmp(dst: *mut u8, target: usize) {
    let bytes = target.to_le_bytes();
    unsafe {
        *dst.add(0) = 0xFF;
        *dst.add(1) = 0x25;
        *dst.add(2) = 0x00;
        *dst.add(3) = 0x00;
        *dst.add(4) = 0x00;
        *dst.add(5) = 0x00;
        for (i, b) in bytes.iter().enumerate() {
            *dst.add(6 + i) = *b;
        }
    }
}

fn install_5byte_hook(
    base: usize,
    rva: usize,
    expected: &[u8; 5],
    orig_slot: &AtomicUsize,
    hook_fn: usize,
    name: &str,
) -> bool {
    let target = base + rva;
    let sig = unsafe { std::slice::from_raw_parts(target as *const u8, expected.len()) };
    let sig_ok = sig == expected;
    log_line(&format!(
        "[sixm-client] {name} (0x{target:x}) sig_ok={sig_ok}"
    ));
    if !sig_ok {
        return false;
    }
    let Some(tramp) = alloc_near(target, 64) else {
        log_line(&format!("[sixm-client] alloc_near failed for {name}"));
        return false;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(target as *const u8, tramp, 5);
        write_abs_jmp(tramp.add(5), target + 5);
        let relay = tramp.add(32);
        write_abs_jmp(relay, hook_fn);

        orig_slot.store(tramp as usize, Ordering::Release);

        let mut old_prot: u32 = 0;
        if VirtualProtect(target as *mut c_void, 5, PAGE_EXECUTE_READWRITE, &mut old_prot) == 0 {
            log_line(&format!("[sixm-client] VirtualProtect failed on {name}"));
            return false;
        }
        let rel = ((relay as isize) - ((target + 5) as isize)) as i32;
        let patch = [
            0xE9,
            (rel & 0xFF) as u8,
            ((rel >> 8) & 0xFF) as u8,
            ((rel >> 16) & 0xFF) as u8,
            ((rel >> 24) & 0xFF) as u8,
        ];
        std::ptr::copy_nonoverlapping(patch.as_ptr(), target as *mut u8, 5);
        let _ = VirtualProtect(target as *mut c_void, 5, old_prot, &mut old_prot);
        let _ = FlushInstructionCache(GetCurrentProcess(), target as *const c_void, 5);
    }
    log_line(&format!("[sixm-client] {name} hook active"));
    true
}

fn install_hooks(base: usize) -> bool {
    log_line(&format!("[sixm-client] title mapped @ 0x{base:x}"));
    let ok_tick = install_5byte_hook(
        base,
        INGAME_TICK_RVA,
        &INGAME_TICK_SIG,
        &ORIG_INGAME_TICK,
        hook_ingame_tick as *const () as usize,
        "ingame_tick",
    );
    let _ok_ped = install_5byte_hook(
        base,
        CREATE_PED_RVA,
        &CREATE_PED_SIG,
        &ORIG_CREATE_PED,
        hook_create_ped as *const () as usize,
        "create_ped",
    );
    if ok_tick {
        HOOK_INSTALLED.store(true, Ordering::Release);
    }
    ok_tick
}

unsafe fn sample_local_player_and_filter_blips(base: usize) {
    let map_mgr = unsafe { *((base + MAP_MGR_RVA) as *const usize) };
    let mut player_blip_id: u32 = 0;

    if sane_ptr(map_mgr) {
        player_blip_id = unsafe { *((map_mgr + 0x490) as *const u32) };
        let mut pos = [0.0f32; 4];

        let blip_mgr = unsafe { *((base + BLIP_MGR_RVA) as *const usize) };
        if sane_ptr(blip_mgr) && player_blip_id != 0 {
            let get_blip: extern "C" fn(usize, u32) -> usize =
                unsafe { std::mem::transmute(base + GET_BLIP_BY_ID_RVA) };
            let blip = get_blip(blip_mgr, player_blip_id);
            if sane_ptr(blip) {
                let prov = unsafe { *((blip + 0xB0) as *const usize) };
                if sane_ptr(prov) {
                    let vtbl = unsafe { *(prov as *const usize) };
                    if sane_ptr(vtbl) {
                        let get_pos: extern "C" fn(usize, *mut [f32; 4], u32) =
                            unsafe { std::mem::transmute(*((vtbl + 0x30) as *const usize)) };
                        get_pos(prov, &mut pos, 1);
                    }
                }
            }
        }

        if pos[0] == 0.0 && pos[1] == 0.0 && pos[2] == 0.0 {
            pos = unsafe { *((map_mgr + 0x420) as *const [f32; 4]) };
        }

        if pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite() {
            LOCAL_X.store(pos[0].to_bits(), Ordering::Relaxed);
            LOCAL_Y.store(pos[1].to_bits(), Ordering::Relaxed);
            LOCAL_Z.store(pos[2].to_bits(), Ordering::Relaxed);
            LOCAL_H.store(pos[3].to_bits(), Ordering::Relaxed);
        }
    }

    let lp_mgr = unsafe { *((base + LOCAL_PLAYER_MGR_RVA) as *const usize) };
    if sane_ptr(lp_mgr) {
        let ped_handle = unsafe { *((lp_mgr + 0x9C) as *const u32) };
        if ped_handle != 0 {
            let handle_to_ped: extern "C" fn(u32) -> usize =
                unsafe { std::mem::transmute(base + HANDLE_TO_PED_RVA) };
            let ped = handle_to_ped(ped_handle);
            let ped_ok = sane_ptr(ped);
            HAVE_PLAYER_PED.store(ped_ok, Ordering::Relaxed);
            let px = f32::from_bits(LOCAL_X.load(Ordering::Relaxed));
            let py = f32::from_bits(LOCAL_Y.load(Ordering::Relaxed));
            let pz = f32::from_bits(LOCAL_Z.load(Ordering::Relaxed));
            if ped_ok
                && (px.abs() > 1.0 || py.abs() > 1.0)
                && !PROBE_DONE.swap(true, Ordering::AcqRel)
            {
                let vtbl = unsafe { *(ped as *const usize) };
                let vtbl_rva = vtbl.saturating_sub(base);
                let mut pos_offs = Vec::new();
                for off in (0x20..0x600).step_by(4) {
                    let x = unsafe { *((ped + off) as *const f32) };
                    let y = unsafe { *((ped + off + 4) as *const f32) };
                    let z = unsafe { *((ped + off + 8) as *const f32) };
                    if x.is_finite()
                        && y.is_finite()
                        && z.is_finite()
                        && (x - px).abs() < 2.0
                        && (y - py).abs() < 2.0
                        && (z - pz).abs() < 4.0
                    {
                        pos_offs.push(format!("+0x{off:x}=({x:.2},{y:.2},{z:.2})"));
                    }
                }
                let epool = unsafe { *((base + ENTITY_POOL_RVA) as *const usize) };
                let mut epool_info = String::from("null");
                if sane_ptr(epool) {
                    let cap = unsafe { *((epool + 0x0C) as *const u32) };
                    let cnt = unsafe { *((epool + 0x10) as *const u32) };
                    let stride = unsafe { *((epool + 0x08) as *const u32) };
                    epool_info = format!("cap={cap} cnt={cnt} stride=0x{stride:x}");
                }
                log_line(&format!(
                    "[sixm-probe] ped=0x{ped:x} handle=0x{ped_handle:x} vtbl_rva=0x{vtbl_rva:x} pos_hits=[{}] epool=({epool_info})",
                    pos_offs.join(", ")
                ));
            }
        }
    }

    unsafe { process_pending_spawn(base) };
    unsafe { process_world_and_vehicle_actions(base) };

    if NO_STOCK_BLIPS.load(Ordering::Relaxed) {
        let pool = unsafe { *((base + BLIP_POOL_RVA) as *const usize) };
        if sane_ptr(pool) {
            let storage = unsafe { *(pool as *const usize) };
            let item_size = unsafe { *((pool + 0x08) as *const u32) } as usize;
            let capacity = unsafe { *((pool + 0x0C) as *const u32) } as usize;
            let flags = unsafe { *((pool + 0x28) as *const usize) };
            let free_mask = unsafe { *((pool + 0x30) as *const u32) };
            if sane_ptr(storage)
                && sane_ptr(flags)
                && item_size >= 0x150
                && item_size <= 0x1000
                && capacity <= 0x1_0000
            {
                let mut hidden = 0u64;
                for i in 0..capacity {
                    let f = unsafe { *((flags as *const u32).add(i)) };
                    if ((!f) & free_mask) != 0 {
                        continue;
                    }
                    let blip = storage + i * item_size;
                    let id = unsafe { *((blip + 0x140) as *const u32) };
                    if id != 0 && id != player_blip_id {
                        let active = (blip + 0x14A) as *mut u8;
                        if unsafe { *active } != 0 {
                            unsafe { *active = 0 };
                            hidden += 1;
                        }
                    }
                }
                if hidden > 0 {
                    BLIPS_HIDDEN_TOTAL.fetch_add(hidden, Ordering::Relaxed);
                }
            }
        }
    }
}

extern "C" fn hook_create_ped(model_idx: u32, pos_data: usize, spawn_mat: usize, pop_data: usize) -> usize {
    let pop_type = if sane_ptr(pop_data) {
        unsafe { *((pop_data + 4) as *const u32) }
    } else {
        0
    };
    let blocked = NO_STOCK_NPCS.load(Ordering::Relaxed) && (2..=5).contains(&pop_type);
    if CREATE_PED_LOGS.fetch_add(1, Ordering::Relaxed) < 12 {
        log_line(&format!(
            "[sixm-ped] create_ped model=0x{model_idx:x} pop_type={pop_type} blocked={blocked}"
        ));
    }
    if blocked {
        NPCS_BLOCKED_TOTAL.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    let orig: extern "C" fn(u32, usize, usize, usize) -> usize =
        unsafe { std::mem::transmute(ORIG_CREATE_PED.load(Ordering::Acquire)) };
    orig(model_idx, pos_data, spawn_mat, pop_data)
}

extern "C" fn hook_ingame_tick(state: usize) {
    let tick = TICK_COUNT.fetch_add(1, Ordering::Relaxed);
    if tick % 2 == 0 {
        let base = TITLE_BASE.load(Ordering::Acquire);
        if sane_ptr(base) {
            unsafe { sample_local_player_and_filter_blips(base) };
        }
    }
    let orig: extern "C" fn(usize) =
        unsafe { std::mem::transmute(ORIG_INGAME_TICK.load(Ordering::Acquire)) };
    orig(state);
}

fn apply_snapshot(peers: &[PlayerState], my_id: Option<u32>) {
    let Ok(mut map) = REMOTE_PEERS.lock() else {
        return;
    };
    let now = Instant::now();
    let mut seen = Vec::with_capacity(peers.len());
    for &p in peers {
        if my_id == Some(p.net_id) {
            continue;
        }
        seen.push(p.net_id);
        match map.get_mut(&p.net_id) {
            Some(entry) => {
                entry.prev = entry.curr;
                entry.curr = p;
                entry.last_recv = now;
            }
            None => {
                map.insert(
                    p.net_id,
                    RemotePeer {
                        prev: p,
                        curr: p,
                        last_recv: now,
                    },
                );
                log_line(&format!(
                    "[sixm-client] + remote peer #{} @ ({:.2}, {:.2}, {:.2})",
                    p.net_id, p.x, p.y, p.z
                ));
            }
        }
    }
    map.retain(|id, _| seen.contains(id));
}

fn client_worker() {
    if !std::env::var_os("EZ_SIXM")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    {
        return;
    }
    let env_no_blips = !std::env::var("EZ_SIXM_NO_STOCK_BLIPS").is_ok_and(|v| v.trim() == "0");
    let env_no_npcs = !std::env::var("EZ_SIXM_NO_STOCK_NPCS").is_ok_and(|v| v.trim() == "0");
    NO_STOCK_BLIPS.store(env_no_blips, Ordering::Relaxed);
    NO_STOCK_NPCS.store(env_no_npcs, Ordering::Relaxed);

    let player_name = std::env::var("EZ_SIXM_NAME").unwrap_or_else(|_| "ez-vi".to_string());
    let session_id = std::env::var("EZ_SIXM_SESSION")
        .ok()
        .and_then(|v| {
            let t = v.trim();
            if t.is_empty() {
                None
            } else {
                t.parse::<u32>().ok().or_else(|| Some(fnv1a32(t)))
            }
        })
        .unwrap_or(0);
    let password_hash = std::env::var("EZ_SIXM_PASSWORD")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(|v| fnv1a64(&v))
        .unwrap_or(0);
    let model_hash = std::env::var("EZ_SIXM_MODEL")
        .ok()
        .and_then(|v| {
            let t = v.trim().trim_start_matches("0x");
            u32::from_str_radix(t, 16).ok().or_else(|| v.trim().parse().ok())
        })
        .unwrap_or(0);
    let host = std::env::var("EZ_SIXM_HOST").unwrap_or_else(|_| "127.0.0.1:30120".to_string());
    let target = if host.contains(':') {
        host
    } else {
        format!("{host}:30120")
    };
    log_line(&format!(
        "[sixm-client] starting worker -> {target} (proto=v2 session=0x{session_id:08x})"
    ));

    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        log_line("[sixm-client] failed to bind local UDP socket");
        return;
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(25)));

    let start = Instant::now();
    let mut net_id: Option<u32> = None;
    let mut last_ping = Instant::now() - Duration::from_secs(10);
    let mut last_state = Instant::now();
    let mut last_stats = Instant::now();
    let mut prev_pos = [0.0f32; 3];
    let mut seq_tick: u32 = 0;
    let mut buf = [0u8; 4096];

    loop {
        if !HOOK_INSTALLED.load(Ordering::Acquire) {
            if let Some(base) = read_title_base() {
                TITLE_BASE.store(base, Ordering::Release);
                install_hooks(base);
            }
        }

        if net_id.is_none() && last_ping.elapsed() >= Duration::from_secs(1) {
            let pkt = Packet::Join {
                name: player_name.clone(),
                session_id,
                password_hash,
                model_hash,
            }
            .encode();
            let _ = sock.send_to(&pkt, &target);
            last_ping = Instant::now();
        } else if net_id.is_some() && last_ping.elapsed() >= Duration::from_secs(3) {
            let pkt = Packet::Ping {
                client_ms: start.elapsed().as_millis() as u64,
            }
            .encode();
            let _ = sock.send_to(&pkt, &target);
            last_ping = Instant::now();
        }

        if let Some(id) = net_id {
            let elapsed = last_state.elapsed();
            if elapsed >= Duration::from_millis(33) {
                let dt = elapsed.as_secs_f32().max(0.001);
                let x = f32::from_bits(LOCAL_X.load(Ordering::Relaxed));
                let y = f32::from_bits(LOCAL_Y.load(Ordering::Relaxed));
                let z = f32::from_bits(LOCAL_Z.load(Ordering::Relaxed));
                let h = f32::from_bits(LOCAL_H.load(Ordering::Relaxed));
                let vx = (x - prev_pos[0]) / dt;
                let vy = (y - prev_pos[1]) / dt;
                let vz = (z - prev_pos[2]) / dt;
                prev_pos = [x, y, z];
                seq_tick = seq_tick.wrapping_add(1);
                let pkt = Packet::State(PlayerState {
                    net_id: id,
                    tick: seq_tick,
                    x,
                    y,
                    z,
                    heading: h,
                    vx,
                    vy,
                    vz,
                    flags: (if HAVE_PLAYER_PED.load(Ordering::Relaxed) {
                        STATE_HAVE_PED
                    } else {
                        0
                    }) | (if LOCAL_IN_VEH.load(Ordering::Relaxed) {
                        STATE_IN_VEHICLE
                    } else {
                        0
                    }),
                })
                .encode();
                let _ = sock.send_to(&pkt, &target);
                last_state = Instant::now();
            }
        }

        if last_stats.elapsed() >= Duration::from_secs(10) {
            last_stats = Instant::now();
            let x = f32::from_bits(LOCAL_X.load(Ordering::Relaxed));
            let y = f32::from_bits(LOCAL_Y.load(Ordering::Relaxed));
            let z = f32::from_bits(LOCAL_Z.load(Ordering::Relaxed));
            let hidden = BLIPS_HIDDEN_TOTAL.swap(0, Ordering::Relaxed);
            let blocked_npcs = NPCS_BLOCKED_TOTAL.swap(0, Ordering::Relaxed);
            let ticks = TICK_COUNT.load(Ordering::Relaxed);
            let ped_ok = HAVE_PLAYER_PED.load(Ordering::Relaxed);
            let rtt = LAST_RTT_MS.load(Ordering::Relaxed);
            let now = Instant::now();
            let peers_info = REMOTE_PEERS
                .lock()
                .map(|m| {
                    let count = m.len();
                    let sample = m
                        .values()
                        .next()
                        .map(|p| {
                            let ip = p.interpolated(now);
                            format!("({:.1},{:.1},{:.1})", ip[0], ip[1], ip[2])
                        })
                        .unwrap_or_else(|| "none".to_string());
                    (count, sample)
                })
                .unwrap_or((0, "none".to_string()));
            log_line(&format!(
                "[sixm-client] tick={ticks} ped={ped_ok} pos=({x:.1},{y:.1},{z:.1}) rtt={rtt}ms blips_hidden={hidden} npcs_blocked={blocked_npcs} remote_peers={} sample={}",
                peers_info.0, peers_info.1
            ));
        }

        while let Some(line) = chat_poll() {
            let trimmed = line.trim();
            if let Some(arg) = trimmed
                .strip_prefix("/car ")
                .or_else(|| trimmed.strip_prefix("/v "))
                .or_else(|| trimmed.strip_prefix("/spawn "))
            {
                let arg = arg.trim();
                let hash = if let Some(hex) = arg.strip_prefix("0x").or_else(|| arg.strip_prefix("0X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else if !arg.is_empty() {
                    Some(joaat(arg))
                } else {
                    None
                };
                if let Some(h) = hash {
                    if let Ok(mut g) = PENDING_SPAWN.lock() {
                        *g = Some(PendingSpawn {
                            model: u64::from(h),
                            requested: false,
                            started: Instant::now(),
                        });
                    }
                    chat_push(&format!("[SixM] Requesting vehicle '{arg}' (0x{h:08X})..."));
                }
            } else if trimmed.eq_ignore_ascii_case("/fix") {
                PENDING_FIX_VEH.store(true, Ordering::Release);
            } else if trimmed.eq_ignore_ascii_case("/dv") {
                PENDING_DEL_VEH.store(true, Ordering::Release);
            } else if let Some(rest) = trimmed.strip_prefix("/tp ") {
                let coords: Vec<f32> = rest
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if coords.len() >= 3 && coords.iter().all(|v| v.is_finite()) {
                    if let Ok(mut tp) = PENDING_TELEPORT.lock() {
                        *tp = Some([coords[0], coords[1], coords[2]]);
                    }
                } else {
                    chat_push("[SixM] Usage: /tp <x> <y> <z>");
                }
            } else if trimmed.eq_ignore_ascii_case("/help") {
                chat_push("[SixM] /car <name>, /fix, /dv, /tp <x> <y> <z>, /time <hh> [mm], /weather <id>, /players");
            } else if trimmed.eq_ignore_ascii_case("/players") {
                if let Ok(rm) = ROSTER_MEMBERS.lock() {
                    let list: Vec<String> = rm.iter().map(|m| format!("#{} {}", m.net_id, m.name)).collect();
                    chat_push(&format!("[SixM] Online ({}): {}", rm.len(), list.join(", ")));
                }
            } else if let Some(rest) = trimmed.strip_prefix("/time ") {
                let mut parts = rest.split_whitespace();
                if let Some(h) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                    let m = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
                    if let Ok(mut tw) = PENDING_TIME_WEATHER.lock() {
                        *tw = Some((h % 24, m % 60, u32::MAX));
                    }
                    if net_id.is_some() {
                        let pkt = Packet::TimeWeather {
                            clock_hour: h % 24,
                            clock_min: m % 60,
                            clock_rate_ms: 0,
                            weather_hash: u32::MAX,
                        };
                        let _ = sock.send_to(&pkt.encode(), &target);
                    }
                    chat_push(&format!("[SixM] Time set to {:02}:{:02}", h % 24, m % 60));
                }
            } else if let Some(rest) = trimmed.strip_prefix("/weather ") {
                if let Ok(w) = rest.trim().parse::<u32>() {
                    if let Ok(mut tw) = PENDING_TIME_WEATHER.lock() {
                        *tw = Some((12, 0, w));
                    }
                    if net_id.is_some() {
                        let pkt = Packet::TimeWeather {
                            clock_hour: 12,
                            clock_min: 0,
                            clock_rate_ms: 0,
                            weather_hash: w,
                        };
                        let _ = sock.send_to(&pkt.encode(), &target);
                    }
                    chat_push(&format!("[SixM] Weather set to #{w}"));
                }
            } else if let Some(id) = net_id
                && !trimmed.is_empty()
            {
                let pkt = Packet::Chat {
                    sender_id: id,
                    name: player_name.clone(),
                    text: trimmed.to_owned(),
                };
                let _ = sock.send_to(&pkt.encode(), &target);
            }
        }

        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            if let Some(pkt) = Packet::decode(&buf[..n]) {
                match pkt {
                    Packet::Welcome {
                        net_id: id,
                        server_tick,
                        world_flags,
                    } => {
                        if net_id != Some(id) {
                            net_id = Some(id);
                            if env_no_blips {
                                NO_STOCK_BLIPS.store(
                                    (world_flags & FLAG_NO_STOCK_BLIPS) != 0,
                                    Ordering::Relaxed,
                                );
                            }
                            if env_no_npcs {
                                NO_STOCK_NPCS.store(
                                    (world_flags & FLAG_NO_STOCK_NPCS) != 0,
                                    Ordering::Relaxed,
                                );
                            }
                            log_line(&format!(
                                "[sixm-client] connected #{id} @ {from} (tick={server_tick} flags=0x{world_flags:x})"
                            ));
                        }
                    }
                    Packet::Pong { client_ms, .. } => {
                        let now_ms = start.elapsed().as_millis() as u64;
                        let rtt = now_ms.saturating_sub(client_ms).min(u32::MAX as u64) as u32;
                        LAST_RTT_MS.store(rtt, Ordering::Relaxed);
                    }
                    Packet::Snapshot { peers, .. } => {
                        apply_snapshot(&peers, net_id);
                    }
                    Packet::Chat { name, text, .. } => {
                        let line = format!("{name}: {text}");
                        log_line(&format!("[sixm-chat] <{name}> {text}"));
                        chat_push(&line);
                    }
                    Packet::JoinDenied { reason } => {
                        log_line(&format!("[sixm-client] join denied: {reason}"));
                    }
                    Packet::Roster {
                        session_id: sid,
                        epoch,
                        host_id,
                        config,
                        members,
                    } => {
                        SESSION_HOST_ID.store(host_id, Ordering::Relaxed);
                        SESSION_EPOCH.store(epoch, Ordering::Relaxed);
                        if let Ok(mut cfg) = SESSION_CFG.lock() {
                            *cfg = config;
                        }
                        let count = members.len();
                        if let Ok(mut rm) = ROSTER_MEMBERS.lock() {
                            *rm = members;
                        }
                        log_line(&format!(
                            "[sixm-client] roster s=0x{sid:08x} v{epoch}: {count} members, host=#{host_id} ff={} sync={} rad={}m",
                            config.friendly_fire, config.sync_world, config.shared_radius_m
                        ));
                    }
                    Packet::TimeWeather {
                        clock_hour,
                        clock_min,
                        clock_rate_ms,
                        weather_hash,
                    } => {
                        if let Ok(mut tw) = PENDING_TIME_WEATHER.lock() {
                            *tw = Some((clock_hour, clock_min, weather_hash));
                        }
                        log_line(&format!(
                            "[sixm-client] time_weather {:02}:{:02} rate={clock_rate_ms}ms weather=0x{weather_hash:08x}",
                            clock_hour, clock_min
                        ));
                    }
                    Packet::ResourceManifest {
                        server_name,
                        max_clients,
                        resources,
                    } => {
                        let names: Vec<String> = resources
                            .iter()
                            .map(|r| format!("{}({})", r.name, r.stream_files))
                            .collect();
                        let summary = format!(
                            "[SixM] {server_name} (max {max_clients}) | resources: {}",
                            names.join(", ")
                        );
                        log_line(&summary);
                        chat_push(&summary);
                    }
                    Packet::VehicleSync { vehicles, .. } => {
                        if let Ok(mut rv) = REMOTE_VEHICLES.lock() {
                            *rv = vehicles;
                        }
                    }
                    Packet::Waypoint {
                        net_id: pid,
                        active,
                        x,
                        y,
                    } => {
                        if let Ok(mut wp) = PEER_WAYPOINTS.lock() {
                            if active {
                                wp.insert(pid, (x, y));
                            } else {
                                wp.remove(&pid);
                            }
                        }
                        log_line(&format!(
                            "[sixm-client] waypoint #{pid} active={active} ({x:.1}, {y:.1})"
                        ));
                    }
                    Packet::Summon {
                        from_id,
                        target_id,
                        x,
                        y,
                        z,
                    } => {
                        if target_id == 0 || Some(target_id) == net_id {
                            if let Ok(mut tp) = PENDING_TELEPORT.lock() {
                                *tp = Some([x, y, z]);
                            }
                        }
                        log_line(&format!(
                            "[sixm-client] summon from=#{from_id} target=#{target_id} -> ({x:.1}, {y:.1}, {z:.1})"
                        ));
                    }
                    Packet::WorldEvent { sender_id, kind } => {
                        log_line(&format!(
                            "[sixm-client] event from=#{sender_id}: {kind:?}"
                        ));
                    }
                    _ => {}
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

extern "system" fn thread_entry(_: *mut c_void) -> u32 {
    client_worker();
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe {
            let _ = CreateThread(std::ptr::null_mut(), 0, thread_entry, std::ptr::null_mut(), 0, std::ptr::null_mut());
        }
    }
    1
}
