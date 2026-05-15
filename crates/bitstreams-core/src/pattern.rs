use crate::CoreResult;

pub fn parse_pattern_bytes(expr: &str, target_len: usize) -> CoreResult<Vec<u8>> {
    if target_len == 0 {
        return Ok(Vec::new());
    }
    if expr.eq_ignore_ascii_case("zeros") {
        return Ok(vec![0u8; target_len]);
    }
    if expr.eq_ignore_ascii_case("ones") {
        return Ok(vec![0xFFu8; target_len]);
    }

    if let Some(v) = expr.strip_prefix("byte:") {
        let b = parse_hex_byte(v)?;
        return Ok(vec![b; target_len]);
    }

    if let Some(v) = expr.strip_prefix("repeat:") {
        let mut parts = v.split(',');
        let b_str = parts
            .next()
            .ok_or_else(|| "repeat needs byte,count".to_string())?;
        let count_str = parts
            .next()
            .ok_or_else(|| "repeat needs byte,count".to_string())?;
        if parts.next().is_some() {
            return Err("repeat accepts exactly two arguments".to_string());
        }
        let b = parse_hex_byte(b_str)?;
        let count = count_str
            .parse::<usize>()
            .map_err(|_| "invalid repeat count".to_string())?;
        let mut out = vec![b; count];
        if out.len() < target_len {
            let mut fill = vec![b; target_len - out.len()];
            out.append(&mut fill);
        }
        out.truncate(target_len);
        return Ok(out);
    }

    if let Some(v) = expr.strip_prefix("seq:") {
        let mut base = Vec::new();
        for part in v.split(',') {
            base.push(parse_hex_byte(part)?);
        }
        if base.is_empty() {
            return Err("seq requires at least one byte".to_string());
        }
        let mut out = Vec::with_capacity(target_len);
        while out.len() < target_len {
            let rem = target_len - out.len();
            if rem >= base.len() {
                out.extend_from_slice(&base);
            } else {
                out.extend_from_slice(&base[..rem]);
            }
        }
        return Ok(out);
    }

    Err(format!("unsupported pattern expression: {expr}"))
}

fn parse_hex_byte(v: &str) -> CoreResult<u8> {
    let clean = v.trim().trim_start_matches("0x").trim_start_matches("0X");
    u8::from_str_radix(clean, 16).map_err(|_| format!("invalid hex byte: {v}"))
}

#[cfg(test)]
mod tests {
    use super::parse_pattern_bytes;

    #[test]
    fn seq_pattern_repeats() {
        let out = parse_pattern_bytes("seq:00,ff,aa", 8).expect("parse");
        assert_eq!(out, vec![0x00, 0xFF, 0xAA, 0x00, 0xFF, 0xAA, 0x00, 0xFF]);
    }
}
