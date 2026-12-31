//! Unpack zlib data from a program with a hard limit.

use gtk4::gio;
use gtk4::gio::prelude::*;

/// Unpack zlib data. `limit` is the largest number of bytes allowed.
/// The errors are the texts that the program gets.
pub fn unpack(data: &[u8], limit: usize) -> Result<Vec<u8>, &'static str> {
    if data.is_empty() {
        return Err("EINVAL:bad zlib data");
    }

    let decompressor = gio::ZlibDecompressor::new(gio::ZlibCompressorFormat::Zlib);
    let mut out = Vec::new();
    let mut buf = [0u8; 65536];
    let mut offset = 0usize;

    loop {
        let input = match data.get(offset..) {
            Some(s) => s,
            None => &[],
        };

        let (result, read, written) = match decompressor.convert(
            input,
            &mut buf,
            gio::ConverterFlags::INPUT_AT_END,
        ) {
            Ok(v) => v,
            Err(_) => return Err("EINVAL:bad zlib data"),
        };

        let chunk = match buf.get(..written) {
            Some(c) => c,
            None => return Err("EINVAL:bad zlib data"),
        };
        out.extend_from_slice(chunk);

        if out.len() > limit {
            return Err("EFBIG:too big");
        }

        offset = offset.saturating_add(read);
        if offset > data.len() {
            offset = data.len();
        }

        match result {
            gio::ConverterResult::Finished => return Ok(out),
            gio::ConverterResult::Error => return Err("EINVAL:bad zlib data"),
            _ => {
                if read == 0 && written == 0 {
                    return Err("EINVAL:bad zlib data");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk4::gio;

    fn pack(data: &[u8]) -> Vec<u8> {
        let compressor = gio::ZlibCompressor::new(gio::ZlibCompressorFormat::Zlib, 6);
        let mut out = Vec::new();
        let mut buf = [0u8; 65536];
        let mut offset = 0usize;

        loop {
            let input = match data.get(offset..) {
                Some(s) => s,
                None => &[],
            };

            let (result, read, written) = match compressor.convert(
                input,
                &mut buf,
                gio::ConverterFlags::INPUT_AT_END,
            ) {
                Ok(v) => v,
                Err(e) => panic!("compress failed: {e}"),
            };

            let chunk = match buf.get(..written) {
                Some(c) => c,
                None => panic!("compress wrote past buffer"),
            };
            out.extend_from_slice(chunk);

            offset = offset.saturating_add(read);
            if offset > data.len() {
                offset = data.len();
            }

            match result {
                gio::ConverterResult::Finished => return out,
                gio::ConverterResult::Error => panic!("compress error"),
                _ => {
                    if read == 0 && written == 0 {
                        panic!("compress stalled");
                    }
                }
            }
        }
    }

    #[test]
    fn round_trip_200000_bytes() {
        let data: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
        let packed = pack(&data);
        let unpacked = unpack(&packed, data.len()).expect("unpack failed");
        assert_eq!(unpacked, data);
    }

    #[test]
    fn limit_exact_and_one_less() {
        let data: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
        let packed = pack(&data);
        assert!(unpack(&packed, data.len()).is_ok());
        assert_eq!(unpack(&packed, data.len() - 1), Err("EFBIG:too big"));
    }

    #[test]
    fn bomb_returns_efbig_fast() {
        let zeros = vec![0u8; 20 * 1024 * 1024];
        let packed = pack(&zeros);
        let start = std::time::Instant::now();
        let res = unpack(&packed, 1000);
        let elapsed = start.elapsed();
        assert_eq!(res, Err("EFBIG:too big"));
        assert!(elapsed < std::time::Duration::from_millis(100));
    }

    #[test]
    fn bad_data_gives_einval() {
        assert_eq!(unpack(&[], 1000), Err("EINVAL:bad zlib data"));

        let packed = pack(b"hello world");
        let mut cut = packed.clone();
        cut.truncate(cut.len() / 2);
        assert_eq!(unpack(&cut, 1000), Err("EINVAL:bad zlib data"));

        let garbage = b"not zlib data";
        assert_eq!(unpack(garbage, 1000), Err("EINVAL:bad zlib data"));
    }
}
