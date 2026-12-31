//! System sampler for the side panel: CPU, memory, disk, network, processes, battery.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use libc;
use libloading::Library;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub seq: u64,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub load1: f32,
    pub temp_c: Option<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub top: Vec<(String, f32)>,
    pub uptime_s: u64,
    pub battery: Option<(f32, bool)>,
}

pub struct Sampler {
    snap: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    rest: Arc<AtomicBool>,
    thread: thread::Thread,
}

impl Sampler {
    pub fn start(interval_ms: u64) -> Sampler {
        let interval = Duration::from_millis(interval_ms.max(500));
        let snap = Arc::new(Mutex::new(Snapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let snap2 = Arc::clone(&snap);
        let stop2 = Arc::clone(&stop);
        let rest = Arc::new(AtomicBool::new(false));
        let rest2 = Arc::clone(&rest);
        let handle = thread::spawn(move || {
            let mut state = SamplerState::new();
            let mut next = Instant::now();
            while !stop2.load(Ordering::Relaxed) {
                let now = Instant::now();
                if now >= next && !rest2.load(Ordering::Relaxed) {
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        sample_once(&mut state)
                    }));
                    if let Ok(s) = res {
                        let mut g = lock_snap(&snap2);
                        *g = s;
                    }
                    next = Instant::now() + interval;
                }
                let rest = rest2.load(Ordering::Relaxed);
                let until_next = next.saturating_duration_since(Instant::now());
                thread::park_timeout(wait_for(rest, until_next));
            }
        });
        let thread = handle.thread().clone();
        drop(handle);
        Sampler {
            snap,
            stop,
            rest,
            thread,
        }
    }

    pub fn latest(&self) -> Snapshot {
        lock_snap(&self.snap).clone()
    }

    pub fn stop(&self) {
        // No join: the thread owns what it uses and ends by itself; the window does not wait for `ps`.
        self.stop.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }

    /// Nobody sees the window: measure nothing.
    pub fn set_rest(&self, on: bool) {
        if self.rest.swap(on, Ordering::Relaxed) != on {
            self.thread.unpark();
        }
    }
}

/// How long the sampler thread sleeps: a minute while the window is hidden, else until the next sample.
fn wait_for(rest: bool, until_next: Duration) -> Duration {
    if rest {
        Duration::from_secs(60)
    } else {
        until_next.max(Duration::from_millis(1))
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock_snap(snap: &Mutex<Snapshot>) -> std::sync::MutexGuard<'_, Snapshot> {
    match snap.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

struct SamplerState {
    seq: u64,
    clk_tck: f64,
    ncpu: f64,
    prev_cpu_total: Option<(u64, u64)>,
    prev_cpu_cores: Vec<(u64, u64)>,
    prev_proc_ticks: HashMap<u32, u64>,
    prev_proc_time: Option<Instant>,
    prev_net: Option<(u64, u64, Instant)>,
    prev_ps: HashMap<u32, f64>,
    prev_ps_time: Option<Instant>,
    prev_netstat: Option<(u64, u64, Instant)>,
    mac_mem_total: Option<u64>,
    mac_boot: Option<u64>,
    mac_battery: Option<(f32, bool)>,
    mac_sample_count: u64,
    mac_rx_bps: f64,
    mac_tx_bps: f64,
    prev_mac_cores: Vec<(u64, u64)>,
    /// The busy programs of the last look: name and calm value.
    busy: HashMap<u32, (String, f32)>,
}

impl SamplerState {
    fn new() -> SamplerState {
        let clk = unsafe {
            let v = libc::sysconf(libc::_SC_CLK_TCK);
            if v > 0 { v as f64 } else { 100.0 }
        };
        let ncpu = match thread::available_parallelism() {
            Ok(n) => n.get() as f64,
            Err(_) => 1.0,
        };
        SamplerState {
            seq: 0,
            clk_tck: clk,
            ncpu,
            prev_cpu_total: None,
            prev_cpu_cores: Vec::new(),
            prev_proc_ticks: HashMap::new(),
            prev_proc_time: None,
            prev_net: None,
            prev_ps: HashMap::new(),
            prev_ps_time: None,
            prev_netstat: None,
            mac_mem_total: None,
            mac_boot: None,
            mac_battery: None,
            mac_sample_count: 0,
            mac_rx_bps: 0.0,
            mac_tx_bps: 0.0,
            prev_mac_cores: Vec::new(),
            busy: HashMap::new(),
        }
    }
}

/// The four busiest programs, calm enough to read. A value goes half of the way to the new one, a program comes in at
/// 1 % and leaves below 0.5 %: on a quiet machine the list changed in every second.
fn calm_top(busy: &mut HashMap<u32, (String, f32)>, now: Vec<(u32, &str, f32)>) -> Vec<(String, f32)> {
    let old = std::mem::take(busy);
    for (pid, name, pct) in now {
        let (value, least) = match old.get(&pid) {
            Some((_, before)) => ((before + pct) / 2.0, 0.5),
            None => (pct, 1.0),
        };
        if value >= least {
            busy.insert(pid, (name.to_string(), value));
        }
    }
    let mut top: Vec<(&u32, &(String, f32))> = busy.iter().collect();
    top.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1).then(a.0.cmp(b.0)));
    top.into_iter().take(4).map(|(_, v)| v.clone()).collect()
}

fn sample_once(st: &mut SamplerState) -> Snapshot {
    let mut s = if crate::os::is_mac() {
        sample_mac(st)
    } else {
        sample_linux(st)
    };
    st.seq = st.seq.saturating_add(1);
    s.seq = st.seq;
    s
}

// ------------------------------------------------------------------ Linux

fn sample_linux(st: &mut SamplerState) -> Snapshot {
    let mut snap = Snapshot::default();
    let now = Instant::now();

    if let Ok(text) = fs::read_to_string("/proc/stat") {
        let (total, idle, cores) = parse_proc_stat(&text);
        if let Some((pt, pi)) = st.prev_cpu_total {
            let dt = total.saturating_sub(pt);
            let di = idle.saturating_sub(pi);
            if dt > 0 {
                let busy = dt.saturating_sub(di);
                snap.cpu = ((busy as f64 / dt as f64) * 100.0) as f32;
            }
        }
        if !cores.is_empty() && cores.len() == st.prev_cpu_cores.len() {
            let mut out = Vec::with_capacity(cores.len());
            for (i, (ct, ci)) in cores.iter().enumerate() {
                let (pt, pi) = st.prev_cpu_cores[i];
                let dt = ct.saturating_sub(pt);
                let di = ci.saturating_sub(pi);
                let pct = if dt > 0 {
                    ((dt.saturating_sub(di) as f64 / dt as f64) * 100.0) as f32
                } else {
                    0.0
                };
                out.push(pct.clamp(0.0, 100.0));
            }
            snap.cores = out;
        }
        st.prev_cpu_total = Some((total, idle));
        st.prev_cpu_cores = cores;
    }

    if let Ok(text) = fs::read_to_string("/proc/loadavg") {
        if let Some(first) = text.split_whitespace().next() {
            if let Ok(v) = first.parse::<f32>() {
                snap.load1 = v;
            }
        }
    }

    if let Ok(text) = fs::read_to_string("/proc/uptime") {
        if let Some(first) = text.split_whitespace().next() {
            if let Ok(v) = first.parse::<f64>() {
                if v >= 0.0 {
                    snap.uptime_s = v as u64;
                }
            }
        }
    }

    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        let (total, avail) = parse_meminfo(&text);
        snap.mem_total = total;
        snap.mem_used = total.saturating_sub(avail);
    }

    let (du, dt) = disk_usage();
    snap.disk_used = du;
    snap.disk_total = dt;

    if let Ok(text) = fs::read_to_string("/proc/net/dev") {
        let (rx, tx) = parse_net_dev(&text);
        if let Some((prx, ptx, pt)) = st.prev_net {
            let elapsed = now.duration_since(pt).as_secs_f64();
            if elapsed > 0.0 {
                snap.rx_bps = rx.saturating_sub(prx) as f64 / elapsed;
                snap.tx_bps = tx.saturating_sub(ptx) as f64 / elapsed;
            }
        }
        st.prev_net = Some((rx, tx, now));
    }

    snap.temp_c = read_temp_linux();

    let (top, cur_ticks) = sample_top_linux(st, now);
    snap.top = top;
    st.prev_proc_ticks = cur_ticks;
    st.prev_proc_time = Some(now);

    snap.battery = read_battery_linux();
    snap
}

fn sample_top_linux(st: &mut SamplerState, now: Instant) -> (Vec<(String, f32)>, HashMap<u32, u64>) {
    let mut cur = HashMap::new();
    let mut names = HashMap::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for ent in rd.flatten() {
            let fname = ent.file_name();
            let pid_str = match fname.to_str() {
                Some(s) => s,
                None => continue,
            };
            if !pid_str.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let pid: u32 = match pid_str.parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            let path = format!("/proc/{}/stat", pid);
            if let Ok(text) = fs::read_to_string(&path) {
                if let Some((name, ticks)) = parse_proc_pid_stat(&text) {
                    cur.insert(pid, ticks);
                    names.insert(pid, name);
                }
            }
        }
    }

    let mut top = Vec::new();
    if let Some(pt) = st.prev_proc_time {
        let elapsed = now.duration_since(pt).as_secs_f64();
        if elapsed > 0.0 && st.clk_tck > 0.0 {
            for (pid, ticks) in &cur {
                if let Some(prev) = st.prev_proc_ticks.get(pid) {
                    let delta = ticks.saturating_sub(*prev);
                    let pct = (delta as f64 / (elapsed * st.clk_tck) * 100.0) as f32;
                    if let Some(name) = names.get(pid) {
                        top.push((*pid, name.as_str(), pct));
                    }
                }
            }
        }
    }
    (calm_top(&mut st.busy, top), cur)
}

fn read_temp_linux() -> Option<f32> {
    let mut best: Option<f32> = None;
    if let Ok(rd) = fs::read_dir("/sys/class/thermal") {
        for ent in rd.flatten() {
            let name = ent.file_name();
            let name = match name.to_str() {
                Some(s) => s,
                None => continue,
            };
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let path = ent.path().join("temp");
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(v) = text.trim().parse::<i64>() {
                    if v >= 1000 && v <= 150000 {
                        let c = v as f32 / 1000.0;
                        best = Some(match best {
                            Some(b) if b >= c => b,
                            _ => c,
                        });
                    }
                }
            }
        }
    }
    best
}

fn read_battery_linux() -> Option<(f32, bool)> {
    if let Ok(rd) = fs::read_dir("/sys/class/power_supply") {
        for ent in rd.flatten() {
            let name = ent.file_name();
            let name = match name.to_str() {
                Some(s) => s,
                None => continue,
            };
            if !name.starts_with("BAT") {
                continue;
            }
            let cap_path = ent.path().join("capacity");
            let status_path = ent.path().join("status");
            let cap = fs::read_to_string(&cap_path)
                .ok()
                .and_then(|s| s.trim().parse::<f32>().ok());
            if let Some(c) = cap {
                let status = fs::read_to_string(&status_path).unwrap_or_default();
                let st = status.trim();
                let charging = st == "Charging" || st == "Full";
                return Some((c.clamp(0.0, 100.0), charging));
            }
        }
    }
    None
}

// ------------------------------------------------------------------ macOS

struct LibWrap(Library);
unsafe impl Send for LibWrap {}
unsafe impl Sync for LibWrap {}

static LIBSYSTEM: OnceLock<Option<LibWrap>> = OnceLock::new();

fn libsystem() -> Option<&'static Library> {
    LIBSYSTEM
        .get_or_init(|| {
            // SAFETY: opening a system library by absolute path; no symbols are called here.
            unsafe { Library::new("/usr/lib/libSystem.B.dylib") }
                .ok()
                .map(LibWrap)
        })
        .as_ref()
        .map(|w| &w.0)
}

type HostProcessorInfoFn =
    unsafe extern "C" fn(u32, i32, *mut u32, *mut *mut i32, *mut u32) -> i32;
type VmDeallocateFn = unsafe extern "C" fn(u32, usize, usize) -> i32;
type MachHostSelfFn = unsafe extern "C" fn() -> u32;

fn mac_cores_raw() -> Option<Vec<u32>> {
    let lib = libsystem()?;
    let host_self: MachHostSelfFn = {
        // SAFETY: symbol lookup in a loaded system library.
        let sym = unsafe { lib.get::<MachHostSelfFn>(b"mach_host_self\0") }.ok()?;
        *sym
    };
    let host_info: HostProcessorInfoFn = {
        // SAFETY: symbol lookup in a loaded system library.
        let sym = unsafe { lib.get::<HostProcessorInfoFn>(b"host_processor_info\0") }.ok()?;
        *sym
    };
    let vm_dealloc: VmDeallocateFn = {
        // SAFETY: symbol lookup in a loaded system library.
        let sym = unsafe { lib.get::<VmDeallocateFn>(b"vm_deallocate\0") }.ok()?;
        *sym
    };
    let task_ptr: *const u32 = {
        // SAFETY: symbol lookup in a loaded system library.
        let sym = unsafe { lib.get::<*const u32>(b"mach_task_self_\0") }.ok()?;
        *sym
    };
    // SAFETY: mach_task_self_ is a u32 data symbol in libSystem.
    let task = unsafe { *task_ptr };

    // SAFETY: mach_host_self returns a port name for the current host; no pointers involved.
    let host = unsafe { host_self() };
    let mut ncpu: u32 = 0;
    let mut info: *mut i32 = std::ptr::null_mut();
    let mut count: u32 = 0;
    // SAFETY: host_processor_info writes ncpu, info and count; info is freed below.
    let kr = unsafe { host_info(host, 2, &mut ncpu, &mut info, &mut count) };
    if kr != 0 || info.is_null() || ncpu == 0 {
        return None;
    }
    let n = (ncpu as usize).saturating_mul(4);
    let avail = (count as usize).min(n);
    let mut out = Vec::with_capacity(avail);
    // SAFETY: info points to at least `count` u32 values returned by the kernel.
    unsafe {
        let slice = std::slice::from_raw_parts(info as *const u32, avail);
        out.extend_from_slice(slice);
    }
    // SAFETY: vm_deallocate frees the kernel-allocated array; size is count * 4 bytes.
    unsafe {
        let _ = vm_dealloc(task, info as usize, count as usize * 4);
    }
    Some(out)
}

fn mac_cores(st: &mut SamplerState) -> Vec<f32> {
    let raw = match mac_cores_raw() {
        Some(v) => v,
        None => return Vec::new(),
    };
    let ncpu = raw.len() / 4;
    if ncpu == 0 {
        return Vec::new();
    }
    let mut cur = Vec::with_capacity(ncpu);
    for i in 0..ncpu {
        let base = i * 4;
        let user = raw[base] as u64;
        let sys = raw[base + 1] as u64;
        let idle = raw[base + 2] as u64;
        let nice = raw[base + 3] as u64;
        let busy = user.saturating_add(sys).saturating_add(nice);
        let total = busy.saturating_add(idle);
        cur.push((busy, total));
    }
    let mut out = Vec::new();
    if cur.len() == st.prev_mac_cores.len() {
        for (i, (busy, total)) in cur.iter().enumerate() {
            let (pb, pt) = st.prev_mac_cores[i];
            let db = busy.saturating_sub(pb);
            let dt = total.saturating_sub(pt);
            let pct = if dt > 0 {
                ((db as f64 / dt as f64) * 100.0) as f32
            } else {
                0.0
            };
            out.push(pct.clamp(0.0, 100.0));
        }
    }
    st.prev_mac_cores = cur;
    out
}

fn sample_mac(st: &mut SamplerState) -> Snapshot {
    let mut snap = Snapshot::default();
    let now = Instant::now();
    st.mac_sample_count = st.mac_sample_count.saturating_add(1);

    let cores = mac_cores(st);
    if !cores.is_empty() {
        let sum: f32 = cores.iter().sum();
        snap.cpu = (sum / cores.len() as f32).clamp(0.0, 100.0);
        snap.cores = cores;
    }

    if let Some(text) = run_cmd("/bin/ps", &["-axo", "pid=,time=,comm="]) {
        let rows = parse_ps_output(&text);
        let mut cur: HashMap<u32, (f64, String)> = HashMap::new();
        for (pid, secs, name) in rows {
            cur.insert(pid, (secs, name));
        }
        if let Some(pt) = st.prev_ps_time {
            let elapsed = now.duration_since(pt).as_secs_f64();
            if elapsed > 0.0 {
                let mut top = Vec::new();
                let mut sum_delta = 0.0f64;
                for (pid, (secs, name)) in &cur {
                    if let Some(prev) = st.prev_ps.get(pid) {
                        let delta = (*secs - *prev).max(0.0);
                        sum_delta += delta;
                        top.push((*pid, name.as_str(), (delta / elapsed * 100.0) as f32));
                    }
                }
                snap.top = calm_top(&mut st.busy, top);
                if snap.cores.is_empty() && st.ncpu > 0.0 {
                    snap.cpu = ((sum_delta / elapsed / st.ncpu * 100.0) as f32).clamp(0.0, 100.0);
                }
            }
        }
        st.prev_ps = cur.into_iter().map(|(pid, (secs, _))| (pid, secs)).collect();
        st.prev_ps_time = Some(now);
    }

    if st.mac_mem_total.is_none() {
        if let Some(text) = run_cmd("/usr/sbin/sysctl", &["-n", "hw.memsize"]) {
            if let Ok(v) = text.trim().parse::<u64>() {
                st.mac_mem_total = Some(v);
            }
        }
    }
    snap.mem_total = st.mac_mem_total.unwrap_or(0);
    if let Some(text) = run_cmd("/usr/bin/vm_stat", &[]) {
        if let Some((_page, used)) = parse_vm_stat(&text) {
            snap.mem_used = used;
        }
    }

    let mut load = [0.0f64; 3];
    // SAFETY: getloadavg writes at most 3 f64 values into load.
    let n = unsafe { libc::getloadavg(load.as_mut_ptr(), 3) };
    if n > 0 {
        snap.load1 = load[0] as f32;
    }

    if st.mac_boot.is_none() {
        if let Some(text) = run_cmd("/usr/sbin/sysctl", &["-n", "kern.boottime"]) {
            if let Some(sec) = parse_boottime(&text) {
                st.mac_boot = Some(sec);
            }
        }
    }
    if let Some(boot) = st.mac_boot {
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        snap.uptime_s = now_s.saturating_sub(boot);
    }

    let (du, dt) = disk_usage();
    snap.disk_used = du;
    snap.disk_total = dt;

    if st.mac_sample_count % 2 == 0 {
        if let Some(text) = run_cmd("/usr/sbin/netstat", &["-ibn"]) {
            let (rx, tx) = parse_netstat(&text);
            if let Some((prx, ptx, pt)) = st.prev_netstat {
                let elapsed = now.duration_since(pt).as_secs_f64();
                if elapsed > 0.0 {
                    st.mac_rx_bps = rx.saturating_sub(prx) as f64 / elapsed;
                    st.mac_tx_bps = tx.saturating_sub(ptx) as f64 / elapsed;
                }
            }
            st.prev_netstat = Some((rx, tx, now));
        }
    }
    snap.rx_bps = st.mac_rx_bps;
    snap.tx_bps = st.mac_tx_bps;

    if st.mac_sample_count == 1 || st.mac_sample_count % 30 == 0 {
        if let Some(text) = run_cmd("/usr/bin/pmset", &["-g", "batt"]) {
            if let Some(b) = parse_pmset(&text) {
                st.mac_battery = Some(b);
            }
        }
    }
    snap.battery = st.mac_battery;
    snap.temp_c = None;
    snap
}

fn run_cmd(program: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= Duration::from_secs(3) {
                    timed_out = true;
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                timed_out = true;
                break;
            }
        }
    }
    if timed_out {
        let _ = child.kill();
        let _ = child.wait();
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    while !reader.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let data = if reader.is_finished() {
        match reader.join() {
            Ok(v) => v,
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };
    if timed_out {
        return None;
    }
    Some(String::from_utf8_lossy(&data).into_owned())
}

// ------------------------------------------------------------------ parsers

pub(crate) fn parse_proc_stat(text: &str) -> (u64, u64, Vec<(u64, u64)>) {
    let mut agg: Option<(u64, u64)> = None;
    let mut cores = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let tag = match parts.next() {
            Some(t) => t,
            None => continue,
        };
        if !tag.starts_with("cpu") {
            continue;
        }
        let vals: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
        if vals.len() < 4 {
            continue;
        }
        let total: u64 = vals.iter().take(8).sum();
        let idle = vals.get(3).copied().unwrap_or(0) + vals.get(4).copied().unwrap_or(0);
        if tag == "cpu" {
            agg = Some((total, idle));
        } else {
            cores.push((total, idle));
        }
    }
    let (total, idle) = agg.unwrap_or((0, 0));
    (total, idle, cores)
}

pub(crate) fn parse_meminfo(text: &str) -> (u64, u64) {
    let mut total = 0u64;
    let mut avail = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = parse_kb(rest);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = parse_kb(rest);
        }
    }
    (total, avail)
}

fn parse_kb(s: &str) -> u64 {
    match s.split_whitespace().next() {
        Some(v) => match v.parse::<u64>() {
            Ok(n) => n.saturating_mul(1024),
            Err(_) => 0,
        },
        None => 0,
    }
}

pub(crate) fn parse_net_dev(text: &str) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in text.lines() {
        let (name, rest) = match line.split_once(':') {
            Some(v) => v,
            None => continue,
        };
        let name = name.trim();
        if name.is_empty() || name == "lo" {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() < 9 {
            continue;
        }
        if let Ok(v) = fields[0].parse::<u64>() {
            rx = rx.saturating_add(v);
        }
        if let Ok(v) = fields[8].parse::<u64>() {
            tx = tx.saturating_add(v);
        }
    }
    (rx, tx)
}

pub(crate) fn parse_proc_pid_stat(text: &str) -> Option<(String, u64)> {
    let lp = text.find('(')?;
    let rp = text.rfind(')')?;
    if rp <= lp {
        return None;
    }
    let name = text[lp + 1..rp].to_string();
    let rest = &text[rp + 1..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if fields.len() < 13 {
        return None;
    }
    let utime: u64 = fields[11].parse().ok()?;
    let stime: u64 = fields[12].parse().ok()?;
    Some((name, utime.saturating_add(stime)))
}

pub(crate) fn parse_ps_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((days_s, rest)) = s.split_once('-') {
        let days: f64 = days_s.parse().ok()?;
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 3 {
            return None;
        }
        let h: f64 = parts[0].parse().ok()?;
        let m: f64 = parts[1].parse().ok()?;
        let sec: f64 = parts[2].parse().ok()?;
        return Some(days * 86400.0 + h * 3600.0 + m * 60.0 + sec);
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let sec: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + sec)
        }
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let sec: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        1 => parts[0].parse().ok(),
        _ => None,
    }
}

pub(crate) fn parse_ps_output(text: &str) -> Vec<(u32, f64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let pid_s = match it.next() {
            Some(v) => v,
            None => continue,
        };
        let time_s = match it.next() {
            Some(v) => v,
            None => continue,
        };
        let comm_parts: Vec<&str> = it.collect();
        if comm_parts.is_empty() {
            continue;
        }
        let pid: u32 = match pid_s.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let secs = match parse_ps_time(time_s) {
            Some(v) => v,
            None => continue,
        };
        let comm = comm_parts.join(" ");
        let name = Path::new(&comm)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&comm)
            .to_string();
        if name.is_empty() {
            continue;
        }
        out.push((pid, secs, name));
    }
    out
}

pub(crate) fn parse_vm_stat(text: &str) -> Option<(u64, u64)> {
    let mut page_size = 0u64;
    if let Some(idx) = text.find("page size of ") {
        let rest = &text[idx + "page size of ".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(v) = digits.parse::<u64>() {
            page_size = v;
        }
    }
    if page_size == 0 {
        return None;
    }
    let mut active = 0u64;
    let mut wired = 0u64;
    let mut comp = 0u64;
    for line in text.lines() {
        let (key, val) = match line.split_once(':') {
            Some(v) => v,
            None => continue,
        };
        let n = val
            .trim()
            .trim_end_matches('.')
            .parse::<u64>()
            .unwrap_or(0);
        if key.starts_with("Pages active") {
            active = n;
        } else if key.starts_with("Pages wired down") {
            wired = n;
        } else if key.starts_with("Pages occupied by compressor") {
            comp = n;
        }
    }
    let used_pages = active.saturating_add(wired).saturating_add(comp);
    Some((page_size, used_pages.saturating_mul(page_size)))
}

pub(crate) fn parse_netstat(text: &str) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let name = fields[0];
        if name.starts_with("lo") {
            continue;
        }
        if !fields[2].starts_with("<Link#") {
            continue;
        }
        let (ib, ob) = if fields.len() >= 11 {
            (fields[6], fields[9])
        } else {
            (fields[5], fields[8])
        };
        if let Ok(v) = ib.parse::<u64>() {
            rx = rx.saturating_add(v);
        }
        if let Ok(v) = ob.parse::<u64>() {
            tx = tx.saturating_add(v);
        }
    }
    (rx, tx)
}

pub(crate) fn parse_pmset(text: &str) -> Option<(f32, bool)> {
    let pct_idx = text.find('%')?;
    let before = &text[..pct_idx];
    let token: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let pct: f32 = token.parse().ok()?;
    let lower = text.to_ascii_lowercase();
    let charging = if lower.contains("discharging") || lower.contains("not charging") {
        false
    } else {
        lower.contains("charging") || lower.contains("charged")
    };
    Some((pct.clamp(0.0, 100.0), charging))
}

pub(crate) fn parse_boottime(text: &str) -> Option<u64> {
    let idx = text.find("sec = ")?;
    let rest = &text[idx + "sec = ".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

fn disk_usage() -> (u64, u64) {
    let mut vfs: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: statvfs writes into vfs; the path is a valid NUL-terminated string.
    let rc = unsafe { libc::statvfs(b"/\0".as_ptr() as *const libc::c_char, &mut vfs) };
    if rc != 0 {
        return (0, 0);
    }
    let frsize = vfs.f_frsize as u64;
    let total = (vfs.f_blocks as u64).saturating_mul(frsize);
    let used = (vfs.f_blocks as u64)
        .saturating_sub(vfs.f_bfree as u64)
        .saturating_mul(frsize);
    (used, total)
}

// ------------------------------------------------------------------ formatting

fn human_bytes_f64(mut n: f64) -> String {
    if !n.is_finite() || n < 0.0 {
        n = 0.0;
    }
    let units = ["B", "kB", "MB", "GB", "TB"];
    let mut i = 0usize;
    while n >= 1024.0 && i < units.len() - 1 {
        n /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} B", n as u64)
    } else {
        format!("{:.1} {}", n, units[i])
    }
}

pub fn human_bytes(n: u64) -> String {
    human_bytes_f64(n as f64)
}

pub fn human_rate(bps: f64) -> String {
    let v = if bps.is_finite() && bps > 0.0 { bps } else { 0.0 };
    format!("{}/s", human_bytes_f64(v))
}

pub fn human_uptime(s: u64) -> String {
    let days = s / 86400;
    let hours = (s % 86400) / 3600;
    let mins = (s % 3600) / 60;
    if days > 0 {
        format!("{}d {}h", days, hours)
    } else if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins)
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_parser() {
        let text = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\ncpu1 50 0 25 400 25 0 0 0 0 0\n";
        let (total, idle, cores) = parse_proc_stat(text);
        assert_eq!(total, 1000);
        assert_eq!(idle, 850);
        assert_eq!(cores.len(), 2);
        assert_eq!(cores[0], (500, 425));
    }

    #[test]
    fn meminfo_parser() {
        let text = "MemTotal:       16384000 kB\nMemFree:         1000000 kB\nMemAvailable:    8192000 kB\n";
        let (total, avail) = parse_meminfo(text);
        assert_eq!(total, 16384000 * 1024);
        assert_eq!(avail, 8192000 * 1024);
    }

    #[test]
    fn net_dev_parser() {
        let text = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 1000 1 0 0 0 0 0 0 1000 1 0 0 0 0 0 0\n  eth0: 2000 2 0 0 0 0 0 0 3000 3 0 0 0 0 0 0\n";
        let (rx, tx) = parse_net_dev(text);
        assert_eq!(rx, 2000);
        assert_eq!(tx, 3000);
    }

    #[test]
    fn proc_pid_stat_parser() {
        let text = "1234 (my (odd) name) S 1 1234 1234 0 -1 4194304 100 0 0 0 10 20 0 0 20 0 1 0";
        let (name, ticks) = parse_proc_pid_stat(text).unwrap();
        assert_eq!(name, "my (odd) name");
        assert_eq!(ticks, 30);
        assert!(parse_proc_pid_stat("1234 no paren").is_none());
    }

    #[test]
    fn ps_time_parser() {
        assert_eq!(parse_ps_time("0:01.50"), Some(1.5));
        assert_eq!(parse_ps_time("1:02:03.00"), Some(3723.0));
        assert_eq!(parse_ps_time("2-03:04:05"), Some(183845.0));
        assert_eq!(parse_ps_time("x"), None);
    }

    #[test]
    fn ps_output_parser() {
        let text = "1234 0:01.50 /usr/bin/foo\n5678 1:02:03.00 /opt/my app/bar\n90 2-03:04:05 baz\n";
        let rows = parse_ps_output(text);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], (1234, 1.5, "foo".to_string()));
        assert_eq!(rows[1], (5678, 3723.0, "bar".to_string()));
        assert_eq!(rows[2], (90, 183845.0, "baz".to_string()));
    }

    #[test]
    fn vm_stat_parser() {
        let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
Pages free: 1000.\n\
Pages active: 2000.\n\
Pages wired down: 300.\n\
Pages occupied by compressor: 400.\n\
Pages inactive: 500.\n";
        let (page, used) = parse_vm_stat(text).unwrap();
        assert_eq!(page, 16384);
        assert_eq!(used, 2700 * 16384);
    }

    #[test]
    fn netstat_parser() {
        let text = "Name  Mtu   Network       Address            Ipkts Ierrs    Ibytes    Opkts Oerrs     Obytes  Coll\n\
lo0   16384 <Link#1>                        1000     0    50000     1000     0     50000     0\n\
en0   1500  <Link#4>    aa:bb:cc:dd:ee:ff  2000     0   200000     3000     0    300000     0\n\
en1   1500  <Link#5>                        4000     0   400000     5000     0    500000     0\n";
        let (rx, tx) = parse_netstat(text);
        assert_eq!(rx, 600000);
        assert_eq!(tx, 800000);
    }

    #[test]
    fn pmset_parser() {
        let a = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t82%; discharging; 4:10 remaining present: true";
        assert_eq!(parse_pmset(a), Some((82.0, false)));
        let b = " -InternalBattery-0 (id=1)\t95%; charging; 1:00 remaining present: true";
        assert_eq!(parse_pmset(b), Some((95.0, true)));
        assert_eq!(parse_pmset("no percent here"), None);
    }

    #[test]
    fn boottime_parser() {
        let text = "{ sec = 1766200000, usec = 0 } Sat Dec 20 00:00:00 2026";
        assert_eq!(parse_boottime(text), Some(1766200000));
    }

    #[test]
    fn human_formatting() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1024), "1.0 kB");
        assert_eq!(human_bytes(1536), "1.5 kB");
        assert_eq!(human_rate(2048.0), "2.0 kB/s");
        assert_eq!(human_rate(0.0), "0 B/s");
        assert_eq!(human_rate(-5.0), "0 B/s");
        assert_eq!(human_uptime(0), "0m");
        assert_eq!(human_uptime(3661), "1h 1m");
        assert_eq!(human_uptime(90000), "1d 1h");
    }

    #[test]
    fn wait_for_rest_and_next() {
        assert_eq!(wait_for(true, Duration::from_millis(500)), Duration::from_secs(60));
        assert_eq!(wait_for(true, Duration::ZERO), Duration::from_secs(60));
        assert_eq!(wait_for(false, Duration::from_millis(500)), Duration::from_millis(500));
        assert_eq!(wait_for(false, Duration::ZERO), Duration::from_millis(1));
    }

    #[test]
    fn sampler_thread_ends_after_stop() {
        let s = Sampler::start(500);
        s.set_rest(true);
        s.stop();
        let mut waited = 0u64;
        while Arc::strong_count(&s.snap) > 1 && waited < 1000 {
            thread::sleep(Duration::from_millis(20));
            waited += 20;
        }
        assert_eq!(Arc::strong_count(&s.snap), 1, "sampler thread still alive after {} ms", waited);
    }

    #[test]
    fn sampler_runs() {
        let s = Sampler::start(500);
        thread::sleep(Duration::from_millis(1300));
        let snap = s.latest();
        assert!(snap.seq >= 2);
        assert!(snap.mem_total > 0);
        assert!(snap.disk_total > 0);
        assert!(snap.cpu >= 0.0 && snap.cpu <= 100.0);
        assert!(snap.cores.len() >= 1);
        assert!(snap.uptime_s > 0);
        s.stop();
        s.stop();
    }

    #[test]
    fn the_list_of_busy_programs_is_calm() {
        let mut busy = HashMap::new();
        assert_eq!(calm_top(&mut busy, vec![(1, "a", 40.0), (2, "b", 0.9), (3, "c", 0.0)]), [("a".to_string(), 40.0)]);
        // One quiet second does not take a program out, and its value comes down in steps.
        assert_eq!(calm_top(&mut busy, vec![(1, "a", 0.0), (2, "b", 6.0)]), [("a".to_string(), 20.0), ("b".to_string(), 6.0)]);
        for _ in 0..6 {
            calm_top(&mut busy, vec![(1, "a", 0.0), (2, "b", 6.0)]);
        }
        assert_eq!(calm_top(&mut busy, vec![(1, "a", 0.0), (2, "b", 6.0)]).len(), 1);
        // A program that ended is gone at once. Never more than four, equal ones in the same order each time.
        let many: Vec<(u32, &str, f32)> = (10..20).map(|p| (p, "x", 5.0)).collect();
        assert_eq!(calm_top(&mut busy, many).len(), 4);
        assert!(!busy.contains_key(&2));
    }

    #[test]
    fn mac_sample_does_not_panic() {
        let mut st = SamplerState::new();
        let snap = sample_mac(&mut st);
        assert!(snap.cpu >= 0.0 && snap.cpu <= 100.0);
    }

    #[test]
    fn proc_stat_empty_and_malformed() {
        assert_eq!(parse_proc_stat(""), (0, 0, Vec::new()));
        assert_eq!(parse_proc_stat("cpu\n"), (0, 0, Vec::new()));
        assert_eq!(parse_proc_stat("cpu 1 2 3\n"), (0, 0, Vec::new()));
        assert_eq!(parse_proc_stat("not a cpu line\n"), (0, 0, Vec::new()));
        let (t, i, c) = parse_proc_stat("cpu  1 2 3 4 5 6 7 8 9 10\n");
        assert_eq!(t, 36);
        assert_eq!(i, 9);
        assert!(c.is_empty());
    }

    #[test]
    fn proc_stat_unicode_whitespace_and_long() {
        let text = "cpu\u{2003}100 0 50 800 50 0 0 0 0 0\n";
        let (t, i, c) = parse_proc_stat(text);
        assert_eq!(t, 1000);
        assert_eq!(i, 850);
        assert!(c.is_empty());
        let long = format!("cpu {}\n", "1 ".repeat(1000));
        let (t2, i2, _) = parse_proc_stat(&long);
        assert_eq!(t2, 8);
        assert_eq!(i2, 2);
    }

    #[test]
    fn meminfo_missing_and_unicode() {
        assert_eq!(parse_meminfo(""), (0, 0));
        assert_eq!(parse_meminfo("MemTotal: 100 kB\n"), (102400, 0));
        assert_eq!(
            parse_meminfo("MemTotal:\u{00a0}100 kB\nMemAvailable:\u{00a0}50 kB\n"),
            (102400, 51200)
        );
        assert_eq!(parse_meminfo("MemTotal: abc kB\n"), (0, 0));
        let long = format!("MemTotal: {} kB\n", "9".repeat(1000));
        assert_eq!(parse_meminfo(&long), (0, 0));
    }

    #[test]
    fn kb_edge_cases() {
        assert_eq!(parse_kb(""), 0);
        assert_eq!(parse_kb("0 kB"), 0);
        assert_eq!(parse_kb("-5 kB"), 0);
        assert_eq!(parse_kb("12.5 kB"), 0);
        assert_eq!(parse_kb("  42  kB"), 42 * 1024);
        assert_eq!(parse_kb("18446744073709551615 kB"), u64::MAX);
    }

    #[test]
    fn net_dev_empty_and_unicode() {
        assert_eq!(parse_net_dev(""), (0, 0));
        assert_eq!(parse_net_dev("no colon here\n"), (0, 0));
        assert_eq!(
            parse_net_dev("lo: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n"),
            (0, 0)
        );
        let (rx, tx) = parse_net_dev("eth0: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n");
        assert_eq!((rx, tx), (1, 9));
        let (rx2, tx2) = parse_net_dev("தமிழ்: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n");
        assert_eq!((rx2, tx2), (1, 9));
        let long = format!("eth0: {}\n", "1 ".repeat(1000));
        assert_eq!(parse_net_dev(&long), (1, 1));
    }

    #[test]
    fn proc_pid_stat_edge_cases() {
        assert!(parse_proc_pid_stat("").is_none());
        assert!(parse_proc_pid_stat("1234 (name").is_none());
        assert!(parse_proc_pid_stat("1234 )name(").is_none());
        assert!(parse_proc_pid_stat("1234 (name) S 1 2 3").is_none());
        let (name, ticks) =
            parse_proc_pid_stat("1234 () S 1 2 3 4 5 6 7 8 9 10 11 12 13").unwrap();
        assert_eq!(name, "");
        assert_eq!(ticks, 23);
    }

    #[test]
    fn proc_pid_stat_unicode_and_long() {
        let (name, ticks) =
            parse_proc_pid_stat("1234 (தமிழ்) S 1 2 3 4 5 6 7 8 9 10 11 12 13").unwrap();
        assert_eq!(name, "தமிழ்");
        assert_eq!(ticks, 23);
        let (name2, _) =
            parse_proc_pid_stat("1234 (🚀) S 1 2 3 4 5 6 7 8 9 10 11 12 13").unwrap();
        assert_eq!(name2, "🚀");
        let (name3, _) =
            parse_proc_pid_stat("1234 (e\u{0301}) S 1 2 3 4 5 6 7 8 9 10 11 12 13").unwrap();
        assert_eq!(name3, "e\u{0301}");
        let long_name = "a".repeat(10000);
        let text = format!("1234 ({}) S 1 2 3 4 5 6 7 8 9 10 11 12 13", long_name);
        let (name4, ticks4) = parse_proc_pid_stat(&text).unwrap();
        assert_eq!(name4.len(), 10000);
        assert_eq!(ticks4, 23);
    }

    #[test]
    fn ps_time_edge_cases() {
        assert_eq!(parse_ps_time(""), None);
        assert_eq!(parse_ps_time("   "), None);
        assert_eq!(parse_ps_time("0"), Some(0.0));
        assert_eq!(parse_ps_time("59"), Some(59.0));
        assert_eq!(parse_ps_time("1:00"), Some(60.0));
        assert_eq!(parse_ps_time("1:00:00"), Some(3600.0));
        assert_eq!(parse_ps_time("1-00:00:00"), Some(86400.0));
        assert_eq!(parse_ps_time("1-2:3"), None);
        assert_eq!(parse_ps_time("1:2:3:4"), None);
        assert_eq!(parse_ps_time("abc:def"), None);
        assert_eq!(parse_ps_time("1:2.5"), Some(62.5));
        assert_eq!(parse_ps_time("1-2:3:4.5"), Some(93784.5));
        assert_eq!(parse_ps_time("-1:00"), None);
        assert_eq!(parse_ps_time("1-2:3:4:5"), None);
    }

    #[test]
    fn ps_time_unicode_and_long() {
        assert_eq!(parse_ps_time("١:٠٠"), None);
        let huge = format!("{}:00", "9".repeat(24));
        let v = parse_ps_time(&huge).unwrap();
        assert!(v.is_finite() && v > 0.0);
    }

    #[test]
    fn ps_output_edge_cases() {
        assert!(parse_ps_output("").is_empty());
        assert!(parse_ps_output("1234\n").is_empty());
        assert!(parse_ps_output("1234 0:01.50\n").is_empty());
        assert!(parse_ps_output("bad 0:01.50 /bin/x\n").is_empty());
        assert!(parse_ps_output("1234 bad /bin/x\n").is_empty());
        let rows = parse_ps_output("1234 0:01.50 /\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].2, "/");
        let rows2 = parse_ps_output("1234 0:01.50 ..\n");
        assert_eq!(rows2.len(), 1);
        assert_eq!(rows2[0].2, "..");
    }

    #[test]
    fn ps_output_unicode_and_long() {
        let rows = parse_ps_output("1234 0:01.50 /usr/bin/தமிழ்\n");
        assert_eq!(rows[0].2, "தமிழ்");
        let rows2 = parse_ps_output("1234 0:01.50 /usr/bin/🚀\n");
        assert_eq!(rows2[0].2, "🚀");
        let rows3 = parse_ps_output("1234 0:01.50 /usr/bin/e\u{0301}\n");
        assert_eq!(rows3[0].2, "e\u{0301}");
        let long = format!("1234 0:01.50 {}\n", "a".repeat(10000));
        let rows4 = parse_ps_output(&long);
        assert_eq!(rows4[0].2.len(), 10000);
        let rows5 = parse_ps_output("1234 0:01.50 /usr/bin/foo   \n");
        assert_eq!(rows5[0].2, "foo");
    }

    #[test]
    fn vm_stat_edge_cases() {
        assert!(parse_vm_stat("").is_none());
        assert!(parse_vm_stat("page size of 0 bytes").is_none());
        assert_eq!(
            parse_vm_stat("page size of 16384 bytes"),
            Some((16384, 0))
        );
        assert_eq!(
            parse_vm_stat("page size of 16384 bytes\nPages active: 0.\n"),
            Some((16384, 0))
        );
        let text = "page size of 16384 bytes\nPages active: 1.\nPages wired down: 2.\nPages occupied by compressor: 3.\n";
        assert_eq!(parse_vm_stat(text), Some((16384, 6 * 16384)));
        assert_eq!(
            parse_vm_stat("page size of 16384 bytes\nPages active: abc.\n"),
            Some((16384, 0))
        );
        let huge = format!("page size of {} bytes", "9".repeat(100));
        assert!(parse_vm_stat(&huge).is_none());
        let huge2 = format!(
            "page size of 16384 bytes\nPages active: {}.\n",
            "9".repeat(100)
        );
        assert_eq!(parse_vm_stat(&huge2), Some((16384, 0)));
    }

    #[test]
    fn netstat_edge_cases() {
        assert_eq!(parse_netstat(""), (0, 0));
        assert_eq!(parse_netstat("a b c\n"), (0, 0));
        let lo = "lo0   16384 <Link#1>                        1000     0    50000     1000     0     50000     0\n";
        assert_eq!(parse_netstat(lo), (0, 0));
        let en10 = "en0   1500  <Link#4>                        2000     0   200000     3000     0    300000     0\n";
        assert_eq!(parse_netstat(en10), (200000, 300000));
        let en11 = "en0   1500  <Link#4>    aa:bb:cc:dd:ee:ff  2000     0   200000     3000     0    300000     0\n";
        assert_eq!(parse_netstat(en11), (200000, 300000));
        let bad = "en0   1500  <Link#4>    aa:bb:cc:dd:ee:ff  x     0   y     3000     0    300000     0\n";
        assert_eq!(parse_netstat(bad), (0, 300000));
    }

    #[test]
    fn netstat_unicode_and_long() {
        let tamil = "தமிழ் 1500 <Link#4> aa:bb 2000 0 200000 3000 0 300000 0\n";
        assert_eq!(parse_netstat(tamil), (200000, 300000));
        let long = format!(
            "en0 1500 <Link#4> aa 2000 0 200000 3000 0 300000 0 {}\n",
            "1 ".repeat(100)
        );
        assert_eq!(parse_netstat(&long), (200000, 300000));
    }

    #[test]
    fn pmset_edge_cases() {
        assert_eq!(parse_pmset(""), None);
        assert_eq!(parse_pmset("no percent"), None);
        assert_eq!(parse_pmset("0%"), Some((0.0, false)));
        assert_eq!(parse_pmset("100%"), Some((100.0, false)));
        assert_eq!(parse_pmset("82%; discharging"), Some((82.0, false)));
        assert_eq!(parse_pmset("82%; charging"), Some((82.0, true)));
        assert_eq!(parse_pmset("82%; charged"), Some((82.0, true)));
        assert_eq!(parse_pmset("abc%"), None);
        let huge = format!("{}%", "9".repeat(100));
        assert_eq!(parse_pmset(&huge), Some((100.0, false)));
        assert_eq!(parse_pmset("٨٢%"), None);
    }

    #[test]
    fn pmset_not_charging() {
        assert_eq!(parse_pmset("82%; not charging"), Some((82.0, false)));
    }

    #[test]
    fn pmset_fractional_percent() {
        assert_eq!(parse_pmset("82.5%"), Some((82.5, false)));
    }

    #[test]
    fn boottime_edge_cases() {
        assert_eq!(parse_boottime(""), None);
        assert_eq!(parse_boottime("sec = "), None);
        assert_eq!(parse_boottime("sec = 0"), Some(0));
        assert_eq!(parse_boottime("sec = 18446744073709551615"), Some(u64::MAX));
        assert_eq!(parse_boottime("sec = 18446744073709551616"), None);
        assert_eq!(parse_boottime("sec = -1"), None);
        assert_eq!(parse_boottime("sec = 123abc"), Some(123));
        assert_eq!(parse_boottime("sec = 123.45"), Some(123));
        assert_eq!(parse_boottime("{\u{00a0}sec = 42 }"), Some(42));
        let long = format!("sec = {}", "9".repeat(100));
        assert_eq!(parse_boottime(&long), None);
    }

    #[test]
    fn human_bytes_edge_cases() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1023), "1023 B");
        assert_eq!(human_bytes(1024), "1.0 kB");
        assert_eq!(human_bytes(1024 * 1024 - 1), "1024.0 kB");
        assert_eq!(human_bytes(u64::MAX), "16777216.0 TB");
        assert_eq!(human_bytes_f64(-1.0), "0 B");
        assert_eq!(human_bytes_f64(f64::NAN), "0 B");
        assert_eq!(human_bytes_f64(f64::INFINITY), "0 B");
        assert_eq!(human_bytes_f64(f64::MIN_POSITIVE), "0 B");
        assert_eq!(human_bytes_f64(1024.0), "1.0 kB");
        assert_eq!(
            human_bytes_f64(1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0),
            "1024.0 TB"
        );
    }

    #[test]
    fn human_rate_edge_cases() {
        assert_eq!(human_rate(0.0), "0 B/s");
        assert_eq!(human_rate(-1.0), "0 B/s");
        assert_eq!(human_rate(f64::NAN), "0 B/s");
        assert_eq!(human_rate(f64::INFINITY), "0 B/s");
        assert_eq!(human_rate(1024.0), "1.0 kB/s");
        assert_eq!(human_rate(1.5), "1 B/s");
        assert!(human_rate(f64::MAX).ends_with(" TB/s"));
    }

    #[test]
    fn human_uptime_edge_cases() {
        assert_eq!(human_uptime(0), "0m");
        assert_eq!(human_uptime(59), "0m");
        assert_eq!(human_uptime(60), "1m");
        assert_eq!(human_uptime(3599), "59m");
        assert_eq!(human_uptime(3600), "1h 0m");
        assert_eq!(human_uptime(86399), "23h 59m");
        assert_eq!(human_uptime(86400), "1d 0h");
        assert_eq!(human_uptime(86400 * 2 + 3600 * 3), "2d 3h");
        assert_eq!(human_uptime(u64::MAX), "213503982334601d 7h");
    }

    // run_cmd hangs when a grandchild keeps stdout open
    #[test]
    fn run_cmd_does_not_hang_on_grandchild_stdout() {
        let start = Instant::now();
        let res = run_cmd("/bin/sh", &["-c", "sleep 8 & sleep 8"]);
        let elapsed = start.elapsed();
        assert!(res.is_none(), "timed out command should return None");
        assert!(
            elapsed < Duration::from_secs(6),
            "run_cmd blocked on grandchild stdout for {:?}",
            elapsed
        );
    }
}
