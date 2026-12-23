#[path = "../src/kolam.rs"]
mod kolam;

use kolam::Kolam;

fn usage() -> ! {
    eprintln!("usage: kolam_svg YYYY-MM-DD [t] | --sheet YYYY-MM | --code CODE");
    std::process::exit(2);
}

fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let line = "#fff3dc";
    let dot = "#ff9f7a";
    let back = "#120a0e";

    if args[0] == "--sheet" {
        if args.len() != 2 {
            usage();
        }
        let (y, m) = match args[1].split_once('-') {
            Some((ys, ms)) => match (ys.parse::<i32>(), ms.parse::<u32>()) {
                (Ok(y), Ok(m)) if (1..=12).contains(&m) => (y, m),
                _ => usage(),
            },
            None => usage(),
        };
        let dim = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            _ => 28,
        };
        let cols = 7usize;
        let cell = 120.0;
        let rows = (dim as usize + cols - 1) / cols;
        let width = cols as f64 * cell;
        let height = rows as f64 * cell;
        let mut out = String::new();
        out.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}\" height=\"{:.2}\" viewBox=\"0 0 {:.2} {:.2}\">",
            width, height, width, height
        ));
        out.push_str(&format!("<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>", back));
        for day in 1..=dim {
            let k = kolam::of_day(y, m, day);
            let inner = kolam::svg(&k, 1.0, cell - 20.0, line, dot, None);
            let inner = inner
                .replacen("<svg ", "<svg x=\"0\" y=\"0\" ", 1);
            let idx = (day - 1) as usize;
            let cx = (idx % cols) as f64 * cell;
            let cy = (idx / cols) as f64 * cell;
            out.push_str(&format!("<g transform=\"translate({:.2},{:.2})\">", cx + 10.0, cy + 10.0));
            out.push_str(&inner);
            out.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{:.2}\" fill=\"{}\" font-size=\"12\" text-anchor=\"middle\">{}</text>",
                (cell - 20.0) / 2.0, cell - 12.0, line, day
            ));
            out.push_str("</g>");
        }
        out.push_str("</svg>");
        println!("{}", out);
        return;
    }

    if args[0] == "--code" {
        if args.len() != 2 {
            usage();
        }
        let k = match Kolam::from_code(&args[1]) {
            Some(k) => k,
            None => usage(),
        };
        println!("{}", kolam::svg(&k, 1.0, 400.0, line, dot, Some(back)));
        return;
    }

    let (y, m, d) = match parse_date(&args[0]) {
        Some(v) => v,
        None => usage(),
    };
    let t = if args.len() >= 2 {
        match args[1].parse::<f64>() {
            Ok(v) => v,
            Err(_) => usage(),
        }
    } else {
        1.0
    };
    let k = kolam::of_day(y, m, d);
    println!("{}", kolam::svg(&k, t, 400.0, line, dot, Some(back)));
}
