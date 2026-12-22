//! calc.rs: the prompt can count (pure module).
//!
//! While the user types a line that starts with `=` or a plain sum, the window shows the
//! answer in grey after the cursor. Nothing runs. Pure code: no crate, no locale, no network,
//! no clock except the `now` argument.

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub value: String,
}

/// None when the line is not for the calculator or is not complete.
pub fn answer(line: &str, now: i64, utc_offset: i64) -> Option<Answer> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('=') {
        let rest = rest.trim();
        if rest.is_empty() {
            return None;
        }
        return answer_expr(rest, now, utc_offset);
    }
    if !is_plain_sum(trimmed) {
        return None;
    }
    let val = eval(trimmed).ok()?;
    if !val.is_finite() {
        return None;
    }
    Some(format_number(val))
}

fn is_plain_sum(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if is_date_like(s) || is_phone_like(s) {
        return false;
    }
    for c in s.chars() {
        if !(c.is_ascii_digit()
            || c.is_ascii_alphabetic()
            || c == '+'
            || c == '-'
            || c == '*'
            || c == '/'
            || c == '^'
            || c == '%'
            || c == '('
            || c == ')'
            || c == '.'
            || c == ','
            || c == '_'
            || c == ' ')
        {
            return false;
        }
    }
    let mut p = Parser::new(s);
    let v = match p.expr() {
        Ok(v) => v,
        Err(_) => return false,
    };
    p.skip_ws();
    if p.pos < p.chars.len() {
        return false;
    }
    if p.used_ident || p.binary_ops == 0 {
        return false;
    }
    v.as_num().is_finite()
}

fn is_phone_like(s: &str) -> bool {
    if s.contains(' ') {
        return false;
    }
    let bytes = s.as_bytes();
    if bytes.len() != 8 {
        return false;
    }
    bytes[0..3].iter().all(|b| b.is_ascii_digit())
        && bytes[3] == b'-'
        && bytes[4..8].iter().all(|b| b.is_ascii_digit())
}

fn answer_expr(rest: &str, now: i64, utc_offset: i64) -> Option<Answer> {
    // Color: #rrggbb
    if let Some(hex) = rest.strip_prefix('#') {
        if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let s = format!("rgb({}, {}, {})", r, g, b);
            return Some(Answer { text: format!("= {}", s), value: s });
        }
    }

    // Time: now
    if rest == "now" {
        return Some(Answer {
            text: format!("= {}", now),
            value: format!("{}", now),
        });
    }

    // Time: now + N days
    if let Some(rest2) = rest.strip_prefix("now + ") {
        if let Some(days) = parse_days(rest2) {
            let target = now + days * 86400;
            let local = target + utc_offset;
            let (y, m, d) = civil_from_days(local.div_euclid(86400));
            let wd = weekday_name(local.div_euclid(86400));
            let s = format!("{:04}-{:02}-{:02} {}", y, m, d, wd);
            return Some(Answer { text: format!("= {}", s), value: s });
        }
    }

    // Time: days until YYYY-MM-DD
    if let Some(rest2) = rest.strip_prefix("days until ") {
        if let Some((y, m, d)) = parse_date(rest2.trim()) {
            let target = days_from_civil(y, m, d);
            let today = (now + utc_offset).div_euclid(86400);
            let diff = target - today;
            let s = format!("{} days", diff);
            return Some(Answer { text: format!("= {}", s), value: s });
        }
    }

    // Time: YYYY-MM-DD - now
    if let Some(idx) = rest.find(" - now") {
        let left = rest[..idx].trim();
        if let Some((y, m, d)) = parse_date(left) {
            let target = days_from_civil(y, m, d);
            let today = (now + utc_offset).div_euclid(86400);
            let diff = target - today;
            let s = format!("{} days", diff);
            return Some(Answer { text: format!("= {}", s), value: s });
        }
    }

    // Time: unix timestamp (10 or 13 digits)
    if rest.chars().all(|c| c.is_ascii_digit()) && (rest.len() == 10 || rest.len() == 13) {
        let ts: i64 = rest.parse().ok()?;
        let secs = if rest.len() == 13 { ts / 1000 } else { ts };
        let local = secs + utc_offset;
        let days = local.div_euclid(86400);
        let rem = local.rem_euclid(86400);
        let (y, m, d) = civil_from_days(days);
        let hh = rem / 3600;
        let mm = (rem % 3600) / 60;
        let ss = rem % 60;
        let ago = now - secs;
        let ago_s = if ago < 0 {
            "in the future".to_string()
        } else if ago < 60 {
            format!("{} s ago", ago)
        } else if ago < 3600 {
            format!("{} min ago", ago / 60)
        } else if ago < 86400 {
            format!("{} h ago", ago / 3600)
        } else if ago < 86400 * 365 {
            format!("{} days ago", ago / 86400)
        } else {
            format!("{} years ago", ago / (86400 * 365))
        };
        let s = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} \u{00b7} {}", y, m, d, hh, mm, ss, ago_s);
        return Some(Answer { text: format!("= {}", s), value: s });
    }

    // Conversion: X UNIT in|to UNIT
    if let Some(ans) = try_conversion(rest) {
        return Some(ans);
    }

    // Plain expression
    let val = eval(rest).ok()?;
    if !val.is_finite() {
        return None;
    }
    Some(format_number(val))
}

fn parse_days(s: &str) -> Option<i64> {
    let s = s.trim();
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() != 2 {
        return None;
    }
    let n: i64 = parts[0].parse().ok()?;
    match parts[1] {
        "day" | "days" => Some(n),
        "week" | "weeks" => Some(n * 7),
        "h" | "hour" | "hours" => Some(n / 24),
        _ => None,
    }
}

fn parse_date(s: &str) -> Option<(i64, i64, i64)> {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

fn weekday_name(days: i64) -> &'static str {
    // 1970-01-01 was a Thursday.
    let wd = (days + 4).rem_euclid(7);
    match wd {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

// ---------- plain sum detection ----------

fn is_date_like(s: &str) -> bool {
    // Matches ^\d+([-/]\d+){2,}$ with no spaces.
    if s.contains(' ') {
        return false;
    }
    let mut groups = 0;
    let mut cur_digits = 0;
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur_digits += 1;
        } else if c == '-' || c == '/' {
            if cur_digits == 0 {
                return false;
            }
            groups += 1;
            cur_digits = 0;
        } else {
            return false;
        }
    }
    if cur_digits == 0 {
        return false;
    }
    groups += 1;
    groups >= 3
}

// ---------- number formatting ----------

fn format_number(v: f64) -> Answer {
    if v.fract() == 0.0 && v.abs() <= 1e15 {
        let n = v as i64;
        let s = group_thin(&n.to_string());
        Answer { text: format!("= {}", s), value: n.to_string() }
    } else {
        let s = format_sig(v, 10);
        Answer { text: format!("= {}", s), value: s }
    }
}

fn group_thin(s: &str) -> String {
    let (neg, digits) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else {
        (false, s)
    };
    if digits.len() < 4 {
        return s.to_string();
    }
    let mut out = String::new();
    let n = digits.len();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg {
        format!("-{}", out)
    } else {
        out
    }
}

fn format_sig(v: f64, sig: usize) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let s = format!("{:.*e}", sig - 1, v);
    // s looks like "1.234567890e5"
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let mant = mant.trim_end_matches('0').trim_end_matches('.');
    if exp >= -5 && exp < sig as i32 {
        // fixed notation
        let _ = sig;
        let neg = mant.starts_with('-');
        let m = mant.trim_start_matches('-');
        let digits: String = m.chars().filter(|c| *c != '.').collect();
        let point = exp + 1;
        let mut out = String::new();
        if neg {
            out.push('-');
        }
        if point <= 0 {
            out.push_str("0.");
            for _ in 0..(-point) {
                out.push('0');
            }
            out.push_str(&digits);
        } else if point as usize >= digits.len() {
            out.push_str(&group_thin(&digits));
            for _ in 0..(point as usize - digits.len()) {
                out.push('0');
            }
        } else {
            out.push_str(&group_thin(&digits[..point as usize]));
            out.push('.');
            out.push_str(&digits[point as usize..]);
        }
        out
    } else {
        format!("{}e{}", mant, exp)
    }
}

// ---------- conversions ----------

fn try_conversion(rest: &str) -> Option<Answer> {
    // Split on " in " or " to "
    let lower = rest.to_ascii_lowercase();
    let (lhs, rhs) = if let Some(idx) = lower.find(" in ") {
        (&rest[..idx], &rest[idx + 4..])
    } else if let Some(idx) = lower.find(" to ") {
        (&rest[..idx], &rest[idx + 4..])
    } else {
        return None;
    };
    let rhs = rhs.trim().to_ascii_lowercase();
    let lhs = lhs.trim();
    // Parse lhs: number + unit
    let (num_str, unit) = split_num_unit(lhs)?;
    let val: f64 = eval(num_str).ok()?;
    if !val.is_finite() {
        return None;
    }
    let unit = unit.to_ascii_lowercase();
    let out = convert(val, &unit, &rhs)?;
    Some(out)
}

fn split_num_unit(s: &str) -> Option<(&str, &str)> {
    // A radix literal (0x.., 0b.., 0o..) is all number: its trailing hex/binary
    // digits are not a unit. The target word carries the conversion.
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && bytes[0] == b'0'
        && matches!(bytes[1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
    {
        return Some((s, ""));
    }
    // Find the last digit or '.' or ')' or 'e' followed by unit letters.
    let mut i = bytes.len();
    while i > 0 {
        let c = bytes[i - 1] as char;
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            i -= 1;
        } else {
            break;
        }
    }
    if i == 0 {
        return None;
    }
    let num = s[..i].trim();
    let unit = s[i..].trim();
    if num.is_empty() {
        return None;
    }
    Some((num, unit))
}

fn convert(val: f64, from: &str, to: &str) -> Option<Answer> {
    // Number base conversions
    if to == "dec" || to == "decimal" {
        let n = val as i64;
        let s = format!("{}", n);
        return Some(Answer { text: format!("= {}", s), value: s });
    }
    if to == "hex" || to == "hexadecimal" {
        let n = val as i64;
        let s = format!("0x{:x}", n);
        return Some(Answer { text: format!("= {}", s), value: s });
    }
    if to == "bin" || to == "binary" {
        let n = val as i64;
        let s = format!("0b{:b}", n);
        return Some(Answer { text: format!("= {}", s), value: s });
    }
    if to == "oct" || to == "octal" {
        let n = val as i64;
        let s = format!("0o{:o}", n);
        return Some(Answer { text: format!("= {}", s), value: s });
    }

    // Temperature
    let temp_from = temp_unit(from);
    let temp_to = temp_unit(to);
    if let (Some(f), Some(t)) = (temp_from, temp_to) {
        let c = match f {
            'c' => val,
            'f' => (val - 32.0) * 5.0 / 9.0,
            'k' => val - 273.15,
            _ => return None,
        };
        let out = match t {
            'c' => c,
            'f' => c * 9.0 / 5.0 + 32.0,
            'k' => c + 273.15,
            _ => return None,
        };
        return Some(format_number(out));
    }

    // Bytes
    if let (Some(f), Some(t)) = (byte_unit(from), byte_unit(to)) {
        let out = val * f / t;
        return Some(format_number(out));
    }

    // Time
    if let (Some(f), Some(t)) = (time_unit(from), time_unit(to)) {
        let out = val * f / t;
        return Some(format_number(out));
    }

    // Length
    if let (Some(f), Some(t)) = (length_unit(from), length_unit(to)) {
        let out = val * f / t;
        return Some(format_number(out));
    }

    // Mass
    if let (Some(f), Some(t)) = (mass_unit(from), mass_unit(to)) {
        let out = val * f / t;
        return Some(format_number(out));
    }

    // Speed
    if let (Some(f), Some(t)) = (speed_unit(from), speed_unit(to)) {
        let out = val * f / t;
        return Some(format_number(out));
    }

    None
}

fn temp_unit(u: &str) -> Option<char> {
    match u {
        "c" | "celsius" | "centigrade" => Some('c'),
        "f" | "fahrenheit" => Some('f'),
        "k" | "kelvin" => Some('k'),
        _ => None,
    }
}

fn byte_unit(u: &str) -> Option<f64> {
    match u {
        "b" | "byte" | "bytes" => Some(1.0),
        "kb" | "kilobyte" | "kilobytes" => Some(1e3),
        "mb" | "megabyte" | "megabytes" => Some(1e6),
        "gb" | "gigabyte" | "gigabytes" => Some(1e9),
        "tb" | "terabyte" | "terabytes" => Some(1e12),
        "kib" | "kibibyte" | "kibibytes" => Some(1024.0),
        "mib" | "mebibyte" | "mebibytes" => Some(1024.0 * 1024.0),
        "gib" | "gibibyte" | "gibibytes" => Some(1024.0 * 1024.0 * 1024.0),
        "tib" | "tebibyte" | "tebibytes" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
        _ => None,
    }
}

fn time_unit(u: &str) -> Option<f64> {
    match u {
        "ms" | "millisecond" | "milliseconds" => Some(0.001),
        "s" | "sec" | "second" | "seconds" => Some(1.0),
        "min" | "minute" | "minutes" => Some(60.0),
        "h" | "hr" | "hour" | "hours" => Some(3600.0),
        "day" | "days" => Some(86400.0),
        "week" | "weeks" => Some(604800.0),
        _ => None,
    }
}

fn length_unit(u: &str) -> Option<f64> {
    match u {
        "mm" | "millimeter" | "millimeters" => Some(0.001),
        "cm" | "centimeter" | "centimeters" => Some(0.01),
        "m" | "meter" | "meters" => Some(1.0),
        "km" | "kilometer" | "kilometers" => Some(1000.0),
        "in" | "inch" | "inches" => Some(0.0254),
        "ft" | "foot" | "feet" => Some(0.3048),
        "yd" | "yard" | "yards" => Some(0.9144),
        "mi" | "mile" | "miles" => Some(1609.344),
        _ => None,
    }
}

fn mass_unit(u: &str) -> Option<f64> {
    match u {
        "g" | "gram" | "grams" => Some(1.0),
        "kg" | "kilogram" | "kilograms" => Some(1000.0),
        "lb" | "lbs" | "pound" | "pounds" => Some(453.59237),
        "oz" | "ounce" | "ounces" => Some(28.349523125),
        _ => None,
    }
}

fn speed_unit(u: &str) -> Option<f64> {
    match u {
        "km/h" | "kph" | "kmh" => Some(1.0 / 3.6),
        "mph" => Some(0.44704),
        "m/s" | "mps" => Some(1.0),
        _ => None,
    }
}

// ---------- expression parser ----------

#[derive(Debug, Clone, Copy)]
enum Val {
    Num(f64),
    Percent(f64),
}

impl Val {
    fn as_num(self) -> f64 {
        match self {
            Val::Num(x) => x,
            Val::Percent(x) => x / 100.0,
        }
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
    binary_ops: usize,
    used_ident: bool,
}

impl Parser {
    fn new(s: &str) -> Self {
        Parser { chars: s.chars().collect(), pos: 0, depth: 0, binary_ops: 0, used_ident: false }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, off: usize) -> Option<char> {
        self.chars.get(self.pos + off).copied()
    }

    fn advance(&mut self) {
        self.pos += 1;
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.advance();
            } else {
                break;
            }
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected '{}'", c))
        }
    }

    fn expr(&mut self) -> Result<Val, String> {
        self.depth += 1;
        if self.depth > 64 {
            return Err("too deep".into());
        }
        let mut left = self.term()?;
        loop {
            if self.eat('+') {
                self.binary_ops += 1;
                let right = self.term()?;
                let l = left.as_num();
                let r = match right {
                    Val::Percent(p) => l * p / 100.0,
                    Val::Num(n) => n,
                };
                left = Val::Num(l + r);
            } else if self.eat('-') {
                self.binary_ops += 1;
                let right = self.term()?;
                let l = left.as_num();
                let r = match right {
                    Val::Percent(p) => l * p / 100.0,
                    Val::Num(n) => n,
                };
                left = Val::Num(l - r);
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(left)
    }

    fn term(&mut self) -> Result<Val, String> {
        let mut left = self.unary()?;
        loop {
            if self.eat('*') || self.eat('x') || self.eat('X') || self.eat_ident("of") {
                self.binary_ops += 1;
                let right = self.unary()?;
                left = Val::Num(left.as_num() * right.as_num());
            } else if self.eat('/') {
                self.binary_ops += 1;
                let right = self.unary()?;
                let r = right.as_num();
                if r == 0.0 {
                    return Err("division by zero".into());
                }
                left = Val::Num(left.as_num() / r);
            } else if self.peek_is_modulo() {
                self.binary_ops += 1;
                self.eat('%');
                let right = self.unary()?;
                let r = right.as_num();
                if r == 0.0 {
                    return Err("modulo by zero".into());
                }
                left = Val::Num(left.as_num() % r);
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn peek_is_modulo(&mut self) -> bool {
        self.skip_ws();
        if self.peek() != Some('%') {
            return false;
        }
        // Look at the token after '%'.
        let mut i = self.pos + 1;
        while i < self.chars.len() && self.chars[i].is_whitespace() {
            i += 1;
        }
        if i >= self.chars.len() {
            return false;
        }
        let c = self.chars[i];
        if c.is_ascii_digit() || c == '(' || c == '.' {
            return true;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            // identifier: if it's "of", it's not modulo (percent postfix)
            let mut j = i;
            let mut id = String::new();
            while j < self.chars.len() && (self.chars[j].is_ascii_alphanumeric() || self.chars[j] == '_') {
                id.push(self.chars[j].to_ascii_lowercase());
                j += 1;
            }
            return id != "of";
        }
        false
    }

    fn eat_ident(&mut self, name: &str) -> bool {
        self.skip_ws();
        let save = self.pos;
        let mut id = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                id.push(c.to_ascii_lowercase());
                self.advance();
            } else {
                break;
            }
        }
        if id == name {
            true
        } else {
            self.pos = save;
            false
        }
    }

    fn unary(&mut self) -> Result<Val, String> {
        if self.eat('-') {
            let v = self.unary()?;
            Ok(Val::Num(-v.as_num()))
        } else if self.eat('+') {
            self.unary()
        } else {
            self.power()
        }
    }

    fn power(&mut self) -> Result<Val, String> {
        let base = self.postfix()?;
        if self.eat('^') {
            self.binary_ops += 1;
            let exp = self.unary()?;
            let b = base.as_num();
            let e = exp.as_num();
            Ok(Val::Num(b.powf(e)))
        } else {
            Ok(base)
        }
    }

    fn postfix(&mut self) -> Result<Val, String> {
        let mut v = self.primary()?;
        loop {
            self.skip_ws();
            if self.peek() == Some('%') && !self.peek_is_modulo() {
                self.advance();
                v = Val::Percent(v.as_num());
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn primary(&mut self) -> Result<Val, String> {
        self.skip_ws();
        if self.eat('(') {
            let v = self.expr()?;
            self.expect(')')?;
            return Ok(v);
        }
        if let Some(n) = self.number() {
            return Ok(Val::Num(n));
        }
        if let Some(id) = self.ident() {
            self.used_ident = true;
            match id.as_str() {
                "pi" => return Ok(Val::Num(std::f64::consts::PI)),
                "e" => return Ok(Val::Num(std::f64::consts::E)),
                "sqrt" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.sqrt()));
                }
                "sin" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.sin()));
                }
                "cos" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.cos()));
                }
                "tan" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.tan()));
                }
                "ln" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.ln()));
                }
                "log" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.log10()));
                }
                "log2" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.log2()));
                }
                "abs" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.abs()));
                }
                "round" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.round()));
                }
                "floor" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.floor()));
                }
                "ceil" => {
                    self.expect('(')?;
                    let v = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(v.ceil()));
                }
                "min" => {
                    self.expect('(')?;
                    let a = self.expr()?.as_num();
                    self.expect(',')?;
                    let b = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(a.min(b)));
                }
                "max" => {
                    self.expect('(')?;
                    let a = self.expr()?.as_num();
                    self.expect(',')?;
                    let b = self.expr()?.as_num();
                    self.expect(')')?;
                    return Ok(Val::Num(a.max(b)));
                }
                _ => return Err(format!("unknown: {}", id)),
            }
        }
        Err("expected number".into())
    }

    fn ident(&mut self) -> Option<String> {
        self.skip_ws();
        let save = self.pos;
        let mut id = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() || c == '_' {
                id.push(c.to_ascii_lowercase());
                self.advance();
            } else if !id.is_empty() && c.is_ascii_digit() {
                id.push(c);
                self.advance();
            } else {
                break;
            }
        }
        if id.is_empty() {
            self.pos = save;
            None
        } else {
            Some(id)
        }
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.pos;
        if self.peek() == Some('.') && self.peek_at(1).map_or(false, |c| c.is_ascii_digit()) {
            let mut s = String::from("0.");
            self.advance();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    s.push(c);
                    self.advance();
                } else if c == ',' || c == '_' {
                    self.advance();
                } else {
                    break;
                }
            }
            return s.parse::<f64>().ok();
        }
        if self.peek() == Some('0') {
            if let Some(next) = self.peek_at(1) {
                match next {
                    'x' | 'X' => {
                        self.pos += 2;
                        let s = self.take_digits(|c| c.is_ascii_hexdigit() || c == '_');
                        if s.is_empty() {
                            self.pos = start;
                            return None;
                        }
                        let clean: String = s.chars().filter(|c| *c != '_').collect();
                        return u64::from_str_radix(&clean, 16).ok().map(|v| v as f64);
                    }
                    'b' | 'B' => {
                        self.pos += 2;
                        let s = self.take_digits(|c| c == '0' || c == '1' || c == '_');
                        if s.is_empty() {
                            self.pos = start;
                            return None;
                        }
                        let clean: String = s.chars().filter(|c| *c != '_').collect();
                        return u64::from_str_radix(&clean, 2).ok().map(|v| v as f64);
                    }
                    'o' | 'O' => {
                        self.pos += 2;
                        let s = self.take_digits(|c| ('0'..='7').contains(&c) || c == '_');
                        if s.is_empty() {
                            self.pos = start;
                            return None;
                        }
                        let clean: String = s.chars().filter(|c| *c != '_').collect();
                        return u64::from_str_radix(&clean, 8).ok().map(|v| v as f64);
                    }
                    _ => {}
                }
            }
        }
        let mut s = String::new();
        let mut has_digit = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                s.push(c);
                has_digit = true;
                self.advance();
            } else if c == ',' || c == '_' {
                if has_digit && self.peek_at(1).map_or(false, |n| n.is_ascii_digit()) {
                    self.advance();
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if self.peek() == Some('.') {
            if self.peek_at(1).map_or(true, |c| c.is_ascii_digit()) {
                s.push('.');
                self.advance();
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        s.push(c);
                        self.advance();
                    } else if c == ',' || c == '_' {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
        }
        if !has_digit {
            self.pos = start;
            return None;
        }
        if let Some(c) = self.peek() {
            if c == 'e' || c == 'E' {
                let save = self.pos;
                self.advance();
                let mut exp = String::new();
                if self.peek() == Some('+') || self.peek() == Some('-') {
                    exp.push(self.peek().unwrap());
                    self.advance();
                }
                let mut exp_digits = false;
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        exp.push(c);
                        self.advance();
                        exp_digits = true;
                    } else {
                        break;
                    }
                }
                if exp_digits {
                    s.push('e');
                    s.push_str(&exp);
                } else {
                    self.pos = save;
                }
            }
        }
        s.parse::<f64>().ok()
    }

    fn take_digits<F: Fn(char) -> bool>(&mut self, f: F) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if f(c) {
                s.push(c);
                self.advance();
            } else {
                break;
            }
        }
        s
    }
}

pub fn eval(expr: &str) -> Result<f64, String> {
    if expr.len() > 200 {
        return Err("too long".into());
    }
    let mut p = Parser::new(expr);
    let v = p.expr()?;
    p.skip_ws();
    if p.pos < p.chars.len() {
        return Err("trailing input".into());
    }
    let n = v.as_num();
    if !n.is_finite() {
        return Err("not finite".into());
    }
    Ok(n)
}

// ---------- tests ----------

#[cfg(test)]
mod tests {
    use super::*;

    fn a(line: &str) -> Option<String> {
        answer(line, 1_766_000_000, 0).map(|x| x.text)
    }

    #[test]
    fn table() {
        let rows: [(&str, Option<&str>); 0] = [];
        let _ = rows;
        let cases: Vec<(&str, Option<&str>)> = vec![
            // Plain sums (no leading '=')
            ("3*47", Some("= 141")),
            ("(2+3)*4", Some("= 20")),
            ("1+2", Some("= 3")),
            ("2^10", Some("= 1,024")),
            ("7 % 3", Some("= 1")),
            ("1,000 + 2,000", Some("= 3,000")),
            ("1_000 + 2_000", Some("= 3,000")),
            ("0x1f + 1", Some("= 32")),
            ("0b101 + 1", Some("= 6")),
            ("0o17 + 1", Some("= 16")),
            ("1e6 + 1", Some("= 1,000,001")),
            ("1 - 2 - 3", Some("= -4")),
            ("1--2", Some("= 3")),
            ("1+-2", Some("= -1")),
            ("1*-2", Some("= -2")),
            ("1/-2", Some("= -0.5")),
            ("1^-2", Some("= 1")),
            ("2^3^2", Some("= 512")),
            ("-2^2", Some("= -4")),
            ("2^-3", Some("= 0.125")),
            ("1 + 2%", Some("= 1.02")),
            ("240 + 15%", Some("= 276")),
            ("15% of 240", Some("= 36")),
            ("15% * 240", Some("= 36")),
            ("555 - 1234", Some("= -679")),
            // Functions and constants need '='
            ("= sqrt(16)", Some("= 4")),
            ("= sin(0)", Some("= 0")),
            ("= cos(0)", Some("= 1")),
            ("= tan(0)", Some("= 0")),
            ("= ln(1)", Some("= 0")),
            ("= log(100)", Some("= 2")),
            ("= log2(8)", Some("= 3")),
            ("= abs(-5)", Some("= 5")),
            ("= round(2.6)", Some("= 3")),
            ("= floor(2.6)", Some("= 2")),
            ("= ceil(2.1)", Some("= 3")),
            ("= min(3, 5)", Some("= 3")),
            ("= max(3, 5)", Some("= 5")),
            ("= pi", Some("= 3.141592654")),
            ("= e", Some("= 2.718281828")),
            // After '='
            ("= 1+2", Some("= 3")),
            ("= 15% of 240", Some("= 36")),
            ("= 240 + 15%", Some("= 276")),
            ("= 1.863 gib", None),
            ("= 2 gib in mb", Some("= 2,147.483648")),
            ("= 1 km in mi", Some("= 0.6213711922")),
            ("= 100 c in f", Some("= 212")),
            ("= 32 f in c", Some("= 0")),
            ("= 0 c in k", Some("= 273.15")),
            ("= 1 h in min", Some("= 60")),
            ("= 1 day in h", Some("= 24")),
            ("= 1 kg in lb", Some("= 2.204622622")),
            ("= 1 mi in km", Some("= 1.609344")),
            ("= 1 m in cm", Some("= 100")),
            ("= 1 gb in mb", Some("= 1,000")),
            ("= 1 gib in mib", Some("= 1,024")),
            ("= 0x1f in dec", Some("= 31")),
            ("= 255 in hex", Some("= 0xff")),
            ("= 10 in bin", Some("= 0b1010")),
            ("= #7aa2f7", Some("= rgb(122, 162, 247)")),
            ("= now", Some("= 1766000000")),
            ("= 1766000000", Some("= 2025-12-17 19:33:20 \u{00b7} 0 s ago")),
            ("= 1766000000000", Some("= 2025-12-17 19:33:20 \u{00b7} 0 s ago")),
            ("= now + 3 days", Some("= 2025-12-20 Sat")),
            ("= days until 2025-12-25", Some("= 8 days")),
            ("= 2025-12-25 - now", Some("= 8 days")),
            // None cases
            ("2024-01-05", None),
            ("1.2.3", None),
            ("10/12/2024", None),
            ("-5", None),
            ("+", None),
            ("../x", None),
            ("5-", None),
            ("555-123-4567", None),
            ("555-1234", None),
            ("hello", None),
            ("", None),
            ("e", None),
            ("pi", None),
            ("echo 1", None),
            ("min(3, 5)", None),
            ("=", None),
            ("= ", None),
            ("= 1/0", None),
            ("= 0/0", None),
            ("= sqrt(-1)", None),
            ("= ln(0)", None),
            ("= 1 +", None),
            ("= (1+2", None),
            ("= 1 2", None),
            ("= foo", None),
            ("= 1 km in xyz", None),
            ("= #xyz", None),
            ("= 12345", Some("= 12,345")),
            ("= 1234567890", Some("= 2009-02-13 23:31:30 \u{00b7} 16 years ago")),
            ("= 1234567890123", Some("= 2009-02-13 23:31:30 \u{00b7} 16 years ago")),
            ("= 1000000000", Some("= 2001-09-09 01:46:40 \u{00b7} 24 years ago")),
            ("= 1 + 2", Some("= 3")),
            ("= 2 * 3", Some("= 6")),
            ("= 10 / 4", Some("= 2.5")),
            ("= 10 % 3", Some("= 1")),
            ("= 2 ^ 8", Some("= 256")),
            ("= 1,234,567", Some("= 1,234,567")),
            ("= 1234", Some("= 1,234")),
            ("= 12345 + 0", Some("= 12,345")),
            ("= 0.1 + 0.2", Some("= 0.3")),
            ("= 1/3", Some("= 0.3333333333")),
            ("= 2/3", Some("= 0.6666666667")),
            ("= 1e-5", Some("= 0.00001")),
            ("= 1e-6", Some("= 1e-6")),
            ("= 1e20", Some("= 1e20")),
            ("= 1e6", Some("= 1,000,000")),
            ("= 1000000", Some("= 1,000,000")),
            ("= 99999", Some("= 99,999")),
            ("= 9999", Some("= 9,999")),
            ("= 10000", Some("= 10,000")),
            ("= 1000", Some("= 1,000")),
            ("= 999", Some("= 999")),
            ("= 100", Some("= 100")),
            ("= 0", Some("= 0")),
            ("= -0", Some("= 0")),
            ("= 1.5", Some("= 1.5")),
            ("= 1.50", Some("= 1.5")),
            ("= 1.0", Some("= 1")),
            ("= 1.", Some("= 1")),
            ("= .5", Some("= 0.5")),
            ("= 1,000.5", Some("= 1,000.5")),
            ("= 1_000.5", Some("= 1,000.5")),
            ("= 0x10", Some("= 16")),
            ("= 0b101", Some("= 5")),
            ("= 0o17", Some("= 15")),
            ("= 1e3", Some("= 1,000")),
            ("= 1E3", Some("= 1,000")),
            ("= 1e+3", Some("= 1,000")),
            ("= 1e-3", Some("= 0.001")),
            ("= 1e0", Some("= 1")),
            ("= 1e1", Some("= 10")),
            ("= 1e2", Some("= 100")),
            ("= 1e4", Some("= 10,000")),
            ("= 1e5", Some("= 100,000")),
            ("= 1e15", Some("= 1,000,000,000,000,000")),
            ("= 1e16", Some("= 1e16")),
            ("= 1e-4", Some("= 0.0001")),
            ("= 1e-7", Some("= 1e-7")),
            ("= 1e-10", Some("= 1e-10")),
            ("= 1e-20", Some("= 1e-20")),
            ("= 1e-50", Some("= 1e-50")),
        ];
        let mut wrong: Vec<String> = Vec::new();
        for (line, want) in cases {
            let got = a(line);
            let want_s = want.map(|s| s.to_string());
            if got != want_s {
                wrong.push(format!(
                    "{}: got {:?} want {:?}",
                    line, got, want_s
                ));
            }
        }
        assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
    }
}
