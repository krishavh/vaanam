//! Command-line tool for the Vaanam command router: route plain-English
//! requests to function calls, or score a JSONL benchmark.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use vaanam_router::{same_call, Answer, Call, Mode, Router};

const USAGE: &str = "\
usage:
  vaanam-router --model DIR \"request text\" [\"another\" ...] [--verbose]
  vaanam-router --model DIR --bench FILE.jsonl [--limit N] [--fails OUT.jsonl]

options:
  --model DIR    model directory (config.json, tokenizer.json, model.safetensors)
  --bench FILE   JSONL file with {\"text\", \"fn\", \"args\"} rows
  --limit N      only the first N bench rows
  --fails OUT    write failing bench rows to OUT as JSONL
  --threads N    set RAYON_NUM_THREADS before loading the model
  --serve        run as a JSON-lines server on stdin/stdout
  --loose        use the old loose restricted pass instead of grammar decoding
  --no-value-rules  disable the grammar value rules (for measurement)
  --mem-report   print RSS after each load stage and exit
  --verbose      print the raw model output
  -h, --help     show this text
";

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("vaanam-router: {:#}", e);
            1
        }
    };
    std::process::exit(code);
}

fn usage_err(msg: &str) -> Result<i32> {
    eprintln!("vaanam-router: {}", msg);
    eprint!("{}", USAGE);
    Ok(2)
}

fn run() -> Result<i32> {
    let mut model: Option<PathBuf> = None;
    let mut bench: Option<PathBuf> = None;
    let mut limit: Option<usize> = None;
    let mut fails: Option<PathBuf> = None;
    let mut threads: Option<usize> = None;
    let mut verbose = false;
    let mut serve = false;
    let mut loose = false;
    let mut no_value_rules = false;
    let mut mem_report = false;
    let mut requests: Vec<String> = Vec::new();

    let args: Vec<String> = env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-h" | "--help" => {
                print!("{}", USAGE);
                return Ok(0);
            }
            "--verbose" => verbose = true,
            "--serve" => serve = true,
            "--loose" => loose = true,
            "--no-value-rules" => no_value_rules = true,
            "--mem-report" => mem_report = true,
            "--model" => {
                i += 1;
                match args.get(i) {
                    Some(v) => model = Some(PathBuf::from(v)),
                    None => return usage_err("--model needs a directory"),
                }
            }
            "--bench" => {
                i += 1;
                match args.get(i) {
                    Some(v) => bench = Some(PathBuf::from(v)),
                    None => return usage_err("--bench needs a file"),
                }
            }
            "--limit" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match v.parse::<usize>() {
                        Ok(n) => limit = Some(n),
                        Err(_) => return usage_err("--limit needs a number"),
                    },
                    None => return usage_err("--limit needs a number"),
                }
            }
            "--fails" => {
                i += 1;
                match args.get(i) {
                    Some(v) => fails = Some(PathBuf::from(v)),
                    None => return usage_err("--fails needs a file"),
                }
            }
            "--threads" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match v.parse::<usize>() {
                        Ok(n) if n > 0 => threads = Some(n),
                        _ => return usage_err("--threads needs a positive number"),
                    },
                    None => return usage_err("--threads needs a positive number"),
                }
            }
            "--" => {
                i += 1;
                while i < args.len() {
                    requests.push(args[i].clone());
                    i += 1;
                }
                break;
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return usage_err(&format!("unknown option {}", other));
            }
            other => requests.push(other.to_string()),
        }
        i += 1;
    }

    let model_dir = match model {
        Some(d) => d,
        None => return usage_err("missing --model"),
    };
    if bench.is_some() && !requests.is_empty() {
        return usage_err("cannot combine --bench with request text");
    }
    if !serve && bench.is_none() && requests.is_empty() && !mem_report {
        return usage_err("no request text given");
    }

    // Must happen before any candle call.
    if let Some(n) = threads {
        env::set_var("RAYON_NUM_THREADS", n.to_string());
    }

    if serve {
        return serve_mode(&model_dir, loose, no_value_rules);
    }

    let mut router = Router::load(&model_dir)
        .with_context(|| format!("cannot load model from {}", model_dir.display()))?;
    if loose {
        router.set_mode(Mode::Loose);
    }
    if no_value_rules {
        router.set_value_rules(false);
    }
    let load_ms = router.load_ms();
    let tokenizer_ms = router.tokenizer_ms();
    let rss_after_load = rss_mb();

    if mem_report {
        let mut prev = 0.0f64;
        for (stage, rss) in router.load_report() {
            println!("{:.1} MB  (+{:.1})  {}", rss, rss - prev, stage);
            prev = *rss;
        }
        return Ok(0);
    }

    if let Some(bench_path) = bench {
        run_bench(
            &mut router,
            &bench_path,
            limit,
            fails.as_deref(),
            load_ms,
            tokenizer_ms,
            loose,
            no_value_rules,
            rss_after_load,
        )?;
        return Ok(0);
    }

    for req in &requests {
        let ans = router.route(req)?;
        print_answer(&ans, verbose);
    }
    Ok(0)
}

fn serve_mode(model_dir: &Path, loose: bool, no_value_rules: bool) -> Result<i32> {
    use std::io::{self, BufRead, Write};

    let mut router = match Router::load(model_dir) {
        Ok(r) => r,
        Err(e) => {
            let msg = format!("{:#}", e);
            let line = serde_json::json!({"ready": false, "error": msg});
            println!("{}", line);
            let _ = io::stdout().flush();
            return Ok(1);
        }
    };
    if loose {
        router.set_mode(Mode::Loose);
    }
    if no_value_rules {
        router.set_value_rules(false);
    }
    let ready = serde_json::json!({"ready": true, "load_ms": router.load_ms(), "rss_mb": rss_mb()});
    println!("{}", ready);
    let _ = io::stdout().flush();

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                let msg = format!("read error: {}", e);
                let out = serde_json::json!({"error": msg});
                println!("{}", out);
                let _ = io::stdout().flush();
                break;
            }
        };
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        match router.route(text) {
            Ok(ans) => {
                let (name, args) = match &ans.call {
                    Some(c) => {
                        let mut m = serde_json::Map::new();
                        for (k, v) in &c.args {
                            m.insert(k.clone(), serde_json::Value::String(v.clone()));
                        }
                        (serde_json::Value::String(c.name.clone()), serde_json::Value::Object(m))
                    }
                    None => (serde_json::Value::Null, serde_json::Value::Object(serde_json::Map::new())),
                };
                let out = serde_json::json!({
                    "name": name,
                    "args": args,
                    "ms": ans.ms,
                    "raw": ans.raw,
                    "decisions": ans.decisions,
                    "forwards": ans.forwards,
                });
                println!("{}", out);
                let _ = io::stdout().flush();
            }
            Err(e) => {
                let msg = format!("{:#}", e);
                let out = serde_json::json!({"error": msg});
                println!("{}", out);
                let _ = io::stdout().flush();
            }
        }
    }
    Ok(0)
}

fn format_call_short(c: &Call) -> String {
    let args: Vec<String> = c
        .args
        .iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect();
    format!("{}({})", c.name, args.join(", "))
}

fn print_answer(ans: &Answer, verbose: bool) {
    let call = match &ans.call {
        Some(c) => format_call_short(c),
        None => "NONE".to_string(),
    };
    if verbose {
        println!("{:.1} ms  {}  raw={:?}", ans.ms, call, ans.raw);
    } else {
        println!("{:.1} ms  {}", ans.ms, call);
    }
}

struct Row {
    text: String,
    func: String,
    args: Vec<(String, String)>,
}

fn parse_row(line: &str) -> Result<Row> {
    let v: serde_json::Value =
        serde_json::from_str(line).map_err(|e| anyhow!("bad JSON: {}", e))?;
    let text = v
        .get("text")
        .and_then(|x| x.as_str())
        .ok_or_else(|| anyhow!("missing text"))?
        .to_string();
    let func = v
        .get("fn")
        .and_then(|x| x.as_str())
        .ok_or_else(|| anyhow!("missing fn"))?
        .to_string();
    let mut args: Vec<(String, String)> = Vec::new();
    if let Some(obj) = v.get("args").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            let s = match val {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            args.push((k.clone(), s));
        }
    }
    Ok(Row { text, func, args })
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_heap() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim_heap() {}

#[cfg(target_os = "linux")]
fn rss_mb() -> f64 {
    let text = match fs::read_to_string("/proc/self/status") {
        Ok(t) => t,
        Err(_) => return 0.0,
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

#[cfg(target_os = "macos")]
fn rss_mb() -> f64 {
    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: i64,
        ru_ixrss: i64,
        ru_idrss: i64,
        ru_isrss: i64,
        ru_minflt: i64,
        ru_majflt: i64,
        ru_nswap: i64,
        ru_inblock: i64,
        ru_oublock: i64,
        ru_msgsnd: i64,
        ru_msgrcv: i64,
        ru_nsignals: i64,
        ru_nvcsw: i64,
        ru_nivcsw: i64,
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    const RUSAGE_SELF: i32 = 0;
    let mut ru = Rusage {
        ru_utime: Timeval { tv_sec: 0, tv_usec: 0 },
        ru_stime: Timeval { tv_sec: 0, tv_usec: 0 },
        ru_maxrss: 0,
        ru_ixrss: 0,
        ru_idrss: 0,
        ru_isrss: 0,
        ru_minflt: 0,
        ru_majflt: 0,
        ru_nswap: 0,
        ru_inblock: 0,
        ru_oublock: 0,
        ru_msgsnd: 0,
        ru_msgrcv: 0,
        ru_nsignals: 0,
        ru_nvcsw: 0,
        ru_nivcsw: 0,
    };
    let rc = unsafe { getrusage(RUSAGE_SELF, &mut ru) };
    if rc != 0 {
        return 0.0;
    }
    ru.ru_maxrss as f64 / (1024.0 * 1024.0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn rss_mb() -> f64 {
    0.0
}

#[cfg(target_os = "linux")]
fn pss_mb() -> f64 {
    let text = match fs::read_to_string("/proc/self/smaps_rollup") {
        Ok(t) => t,
        Err(_) => return 0.0,
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Pss:") {
            let kb: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

#[cfg(not(target_os = "linux"))]
fn pss_mb() -> f64 {
    0.0
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let n = sorted.len();
    let idx = ((n as f64) * p).ceil() as usize;
    let idx = idx.saturating_sub(1).min(n - 1);
    sorted[idx]
}

fn median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

fn run_bench(
    router: &mut Router,
    path: &Path,
    limit: Option<usize>,
    fails: Option<&Path>,
    load_ms: f64,
    tokenizer_ms: f64,
    loose: bool,
    no_value_rules: bool,
    rss_after_load: f64,
) -> Result<()> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let reader = BufReader::new(file);
    let mut rows: Vec<Row> = Vec::new();
    for (i, line) in reader.lines().enumerate() {
        let line = line.with_context(|| format!("read error in {}", path.display()))?;
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        match parse_row(t) {
            Ok(r) => rows.push(r),
            Err(e) => eprintln!("vaanam-router: {}:{}: {}", path.display(), i + 1, e),
        }
        if let Some(n) = limit {
            if rows.len() >= n {
                break;
            }
        }
    }

    let mut fails_writer: Option<BufWriter<File>> = match fails {
        Some(p) => {
            let f = File::create(p)
                .with_context(|| format!("cannot create {}", p.display()))?;
            Some(BufWriter::new(f))
        }
        None => None,
    };

    let mut ms_list: Vec<f64> = Vec::with_capacity(rows.len());
    let mut exact = 0usize;
    let mut fn_match = 0usize;
    let mut forwards_total = 0usize;
    let mut value_rule_used = 0usize;
    let mut per_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut rss_at_100 = 0.0f64;

    for (idx, row) in rows.iter().enumerate() {
        let ans = router.route(&row.text)?;
        ms_list.push(ans.ms);
        forwards_total += ans.forwards;
        if ans.value_rule {
            value_rule_used += 1;
        }
        if idx == 99 {
            rss_at_100 = rss_mb();
        }
        if idx > 0 && idx % 32 == 0 {
            trim_heap();
        }

        let entry = per_fn.entry(row.func.clone()).or_insert((0, 0));
        entry.0 += 1;

        let is_fn = ans
            .call
            .as_ref()
            .map(|c| c.name == row.func)
            .unwrap_or(false);
        let is_exact = ans
            .call
            .as_ref()
            .map(|c| same_call(c, &row.func, &row.args))
            .unwrap_or(false);
        if is_fn {
            fn_match += 1;
        }
        if is_exact {
            exact += 1;
            entry.1 += 1;
        }

        if !is_exact {
            if let Some(w) = fails_writer.as_mut() {
                let got = match &ans.call {
                    Some(c) => {
                        let mut m = serde_json::Map::new();
                        for (k, v) in &c.args {
                            m.insert(k.clone(), serde_json::Value::String(v.clone()));
                        }
                        serde_json::json!({"name": c.name, "args": m})
                    }
                    None => serde_json::Value::Null,
                };
                let mut args_map = serde_json::Map::new();
                for (k, v) in &row.args {
                    args_map.insert(k.clone(), serde_json::Value::String(v.clone()));
                }
                let rec = serde_json::json!({
                    "text": row.text,
                    "fn": row.func,
                    "args": args_map,
                    "got": got,
                    "raw": ans.raw,
                });
                writeln!(w, "{}", rec).with_context(|| "cannot write fails file")?;
            }
        }
    }

    if let Some(w) = fails_writer.as_mut() {
        w.flush().with_context(|| "cannot flush fails file")?;
    }

    let n = rows.len();
    let exact_rate = if n > 0 { exact as f64 / n as f64 } else { 0.0 };
    let fn_rate = if n > 0 { fn_match as f64 / n as f64 } else { 0.0 };
    let forwards_mean = if n > 0 {
        forwards_total as f64 / n as f64
    } else {
        0.0
    };

    ms_list.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med = median(&ms_list);
    let p90 = percentile(&ms_list, 0.9);
    let max = ms_list.last().copied().unwrap_or(0.0);
    let mean = if n > 0 {
        ms_list.iter().sum::<f64>() / n as f64
    } else {
        0.0
    };
    let rss = rss_mb();
    let pss = pss_mb();
    let mode_str = if loose { "loose" } else { "grammar" };
    let vr_rate = if n > 0 {
        value_rule_used as f64 / n as f64
    } else {
        0.0
    };
    let _ = no_value_rules;

    println!(
        "ROWS {}  EXACT {:.3}  FN {:.3}  MODE {}  LOAD_MS {:.0}  TOKENIZER_MS {:.0}  MS_MEAN {:.1}  MS_MEDIAN {:.1}  MS_P90 {:.1}  MS_MAX {:.1}  RSS_AFTER_LOAD_MB {:.1}  RSS_MB_AT_100 {:.1}  RSS_MB {:.1}  PSS_MB {:.1}  FORWARDS_MEAN {:.1}  VALUE_RULE_USED {:.3}",
        n, exact_rate, fn_rate, mode_str, load_ms, tokenizer_ms, mean, med, p90, max, rss_after_load, rss_at_100, rss, pss, forwards_mean, vr_rate
    );

    let mut worst: Vec<(String, usize, f64)> = per_fn
        .iter()
        .map(|(name, (rows, ex))| {
            let rate = if *rows > 0 {
                *ex as f64 / *rows as f64
            } else {
                0.0
            };
            (name.clone(), *rows, rate)
        })
        .collect();
    worst.sort_by(|a, b| {
        a.2.partial_cmp(&b.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    for (name, rows, rate) in worst.iter().take(10) {
        println!("  {}  rows={}  exact={:.3}", name, rows, rate);
    }

    Ok(())
}
