use serde_json::Value;

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || text.len() > 504 {
        return None;
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16)?;
            let low = (pair[1] as char).to_digit(16)?;
            Some((high * 16 + low) as u8)
        })
        .collect()
}

fn word(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([
        *bytes.get(offset).unwrap_or(&0),
        *bytes.get(offset + 1).unwrap_or(&0),
    ])
}

pub fn supported(candidate_hex: &str) -> bool {
    from_hex(candidate_hex).is_some_and(|candidate| {
        candidate
            .iter()
            .enumerate()
            .all(|(i, &byte)| matches!(i, 0..=31 | 44..=45) || byte == 0)
            && candidate.get(14).copied().unwrap_or(0) & !0x0f == 0
            && candidate.get(15).copied().unwrap_or(0) & !0x03 == 0
            && candidate.get(25).copied().unwrap_or(0) & !0x3f == 0
            && candidate.get(44).copied().unwrap_or(0) & !0x03 == 0
            && candidate.get(45).copied().unwrap_or(0) & !0x0f == 0
            && candidate
                .get(4)
                .is_none_or(|&c| c == 0 || c.is_ascii_lowercase())
            && candidate
                .get(5)
                .is_none_or(|&c| c == 0 || c.is_ascii_lowercase())
            && (candidate.get(4).copied().unwrap_or(0) == 0)
                == (candidate.get(5).copied().unwrap_or(0) == 0)
            && (word(&candidate, 6) == 0 || (word(&candidate, 4) != 0
                && candidate.get(6..8).is_some_and(|region| region.iter().all(u8::is_ascii_uppercase))))
    })
}

pub fn rank(candidate_hex: &str, device_hex: &str) -> Option<[u32; 27]> {
    let candidate = from_hex(candidate_hex)?;
    let device = from_hex(device_hex)?;
    if !supported(candidate_hex) {
        return None;
    }
    let byte = |bytes: &[u8], at: usize| bytes.get(at).copied().unwrap_or(0);
    let equal = |value: u8, requested: u8| value == 0 || value == requested;
    let mcc = word(&candidate, 0);
    let mnc = word(&candidate, 2);
    let language = word(&candidate, 4);
    let region = word(&candidate, 6);
    let gender = byte(&candidate, 15);
    let screen_class = byte(&candidate, 24) & 0x0f;
    let device_class = byte(&device, 24) & 0x0f;
    let screen_long = byte(&candidate, 24) & 0x30;
    let key_hidden = byte(&candidate, 14) & 3;
    let device_key_hidden = byte(&device, 14) & 3;
    let nav_hidden = byte(&candidate, 14) & 12;
    let screen_width = word(&candidate, 16);
    let screen_height = word(&candidate, 18);
    let minor = word(&candidate, 22);
    let direction = byte(&candidate, 24) & 0xc0;
    let smallest = word(&candidate, 26);
    let width = word(&candidate, 28);
    let height = word(&candidate, 30);
    let round = byte(&candidate, 44) & 3;
    let wide = byte(&candidate, 45) & 3;
    let hdr = byte(&candidate, 45) & 12;
    let orientation = byte(&candidate, 8);
    let mode = byte(&candidate, 25) & 15;
    let night = byte(&candidate, 25) & 48;
    let touch = byte(&candidate, 9);
    let keyboard = byte(&candidate, 12);
    let navigation = byte(&candidate, 13);
    let sdk = word(&candidate, 20);
    if (mcc != 0 && mcc != word(&device, 0))
        || (mnc != 0 && mnc != word(&device, 2))
        || (language != 0 && language != word(&device, 4))
        || (region != 0 && region != word(&device, 6))
        || !equal(gender, byte(&device, 15))
        || screen_class > device_class
        || !equal(screen_long, byte(&device, 24) & 0x30)
        || !(equal(key_hidden, device_key_hidden) || (key_hidden == 1 && device_key_hidden == 3))
        || !equal(nav_hidden, byte(&device, 14) & 12)
        || screen_width > word(&device, 16)
        || screen_height > word(&device, 18)
        || (minor != 0 && minor != word(&device, 22))
        || !equal(direction, byte(&device, 24) & 0xc0)
        || smallest > word(&device, 26)
        || width > word(&device, 28)
        || height > word(&device, 30)
        || !equal(round, byte(&device, 44) & 3)
        || !equal(wide, byte(&device, 45) & 3)
        || !equal(hdr, byte(&device, 45) & 12)
        || !equal(orientation, byte(&device, 8))
        || !equal(mode, byte(&device, 25) & 15)
        || !equal(night, byte(&device, 25) & 48)
        || !equal(touch, byte(&device, 9))
        || !equal(keyboard, byte(&device, 12))
        || !equal(navigation, byte(&device, 13))
        || sdk > word(&device, 20)
    {
        return None;
    }
    let density = match word(&candidate, 10) {
        0 => 160,
        d => d,
    };
    let requested_density = match word(&device, 10) {
        0 | 0xfffe => 160,
        d => d,
    };
    let (density_class, density_order) = if density == 0xfffe {
        (3, 0)
    } else if density >= requested_density {
        (2, u16::MAX - density)
    } else {
        (1, density)
    };
    Some([
        u32::from(mcc != 0),
        u32::from(mnc != 0),
        u32::from(language != 0),
        u32::from(region != 0),
        u32::from(gender != 0),
        u32::from(direction != 0),
        u32::from(smallest),
        u32::from(width) + u32::from(height),
        u32::from(if screen_class == 0 && device_class >= 2 {
            2
        } else {
            screen_class
        }),
        u32::from(screen_class != 0),
        u32::from(screen_long != 0),
        u32::from(round != 0),
        u32::from(wide != 0),
        u32::from(hdr != 0),
        u32::from(orientation != 0),
        u32::from(mode != 0),
        u32::from(night != 0),
        density_class,
        u32::from(density_order),
        u32::from(touch != 0),
        u32::from(if key_hidden == 0 {
            0u8
        } else if key_hidden == device_key_hidden {
            2
        } else {
            1
        }),
        u32::from(nav_hidden != 0),
        u32::from(keyboard != 0),
        u32::from(navigation != 0),
        u32::from(screen_width) + u32::from(screen_height),
        u32::from(sdk),
        u32::from(minor != 0),
    ])
}

pub fn requires_region_fallback(variants: &[Value], device_hex: &str, best: Option<usize>) -> bool {
    let Some(device) = from_hex(device_hex) else { return true };
    let language = word(&device, 4);
    if language == 0 { return false; }
    let locale = |v: &Value| v["configuration_hex"].as_str().and_then(from_hex);
    if best.and_then(|i| variants.get(i)).and_then(locale).is_some_and(|c| word(&c, 6) != 0) {
        return false;
    }
    variants.iter().filter_map(locale).any(|c| {
        word(&c, 4) == language && word(&c, 6) != 0 && word(&c, 6) != word(&device, 6)
    })
}

pub fn best_index(variants: &[Value], device_hex: &str) -> Option<usize> {
    variants
        .iter()
        .enumerate()
        .filter_map(|(index, variant)| {
            let config = variant["configuration_hex"].as_str()?;
            let score = rank(config, device_hex)?;
            let source = variant["source_table"].as_u64().unwrap_or(0);
            Some((index, score, source))
        })
        .max_by_key(|&(_, score, source)| (score, source))
        .map(|(index, _, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn config(mcc: u16, mnc: u16, orientation: u8, sdk: u16) -> String {
        let mut bytes = [0u8; 24];
        bytes[..2].copy_from_slice(&mcc.to_le_bytes());
        bytes[2..4].copy_from_slice(&mnc.to_le_bytes());
        bytes[8] = orientation;
        bytes[20..22].copy_from_slice(&sdk.to_le_bytes());
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    #[test]
    fn selects_matching_qualifiers_and_highest_compatible_sdk() {
        let device = config(310, 260, 1, 33);
        let variants = vec![
            json!({"configuration_hex":"","source_table":0}),
            json!({"configuration_hex":config(310, 0, 0, 0),"source_table":0}),
            json!({"configuration_hex":config(310, 0, 1, 30),"source_table":0}),
            json!({"configuration_hex":config(310, 0, 1, 34),"source_table":1}),
        ];
        assert_eq!(best_index(&variants, &device), Some(2));
        assert_eq!(rank(&config(311, 0, 0, 0), &device), None);
    }
    #[test]
    fn excludes_unsupported_qualifiers_and_breaks_ties_by_table_order() {
        let device = config(310, 0, 1, 33);
        let mut unsupported = vec![0u8; 24];
        unsupported[6] = b'U';
        let text: String = unsupported.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(rank(&text, &device), None);
        let variants = vec![
            json!({"configuration_hex":"","source_table":0}),
            json!({"configuration_hex":"","source_table":2}),
        ];
        assert_eq!(best_index(&variants, &device), Some(1));
    }
    #[test]
    fn prefers_matching_input_qualifiers() {
        let mut device = vec![0u8; 24];
        device[9] = 3;
        device[12] = 2;
        device[20] = 33;
        let mut touch = vec![0u8; 24];
        touch[9] = 3;
        let encode = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let variants = vec![
            json!({"configuration_hex":"","source_table":0}),
            json!({"configuration_hex":encode(&touch),"source_table":0}),
        ];
        assert_eq!(best_index(&variants, &encode(&device)), Some(1));
        touch[9] = 2;
        assert!(rank(&encode(&touch), &encode(&device)).is_none());
    }
    #[test]
    fn matches_exact_region_without_guessing_packed_locales() {
        let mut device = vec![0u8; 24];
        device[4..6].copy_from_slice(b"en");
        let mut english = vec![0u8; 24];
        english[4..6].copy_from_slice(b"en");
        let encode = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let variants = vec![
            json!({"configuration_hex":"","source_table":0}),
            json!({"configuration_hex":encode(&english),"source_table":0}),
        ];
        assert_eq!(best_index(&variants, &encode(&device)), Some(1));
        english[6..8].copy_from_slice(b"US");
        assert!(supported(&encode(&english)));
        english[7] = b's';
        assert!(!supported(&encode(&english)));
        english[6..8].fill(0);
        english[4] = 0x81;
        assert!(!supported(&encode(&english)));
    }
    #[test]
    fn selects_largest_compatible_smallest_width() {
        let encode = |width: u16| {
            let mut bytes = [0u8; 28];
            bytes[26..28].copy_from_slice(&width.to_le_bytes());
            bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let variants = vec![
            json!({"configuration_hex":encode(0)}),
            json!({"configuration_hex":encode(600)}),
            json!({"configuration_hex":encode(720)}),
        ];
        assert_eq!(best_index(&variants, &encode(650)), Some(1));
        assert_eq!(rank(&encode(720), &encode(650)), None);
    }
    #[test]
    fn selects_screen_ui_color_and_density_variants() {
        let encode = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let mut device = [0u8; 48];
        device[10..12].copy_from_slice(&240u16.to_le_bytes());
        device[25] = 0x22;
        device[28..30].copy_from_slice(&800u16.to_le_bytes());
        device[30..32].copy_from_slice(&600u16.to_le_bytes());
        device[44] = 2;
        device[45] = 10;
        let mut candidate = [0u8; 48];
        candidate[25] = 0x20;
        candidate[44] = 2;
        candidate[45] = 2;
        candidate[28..30].copy_from_slice(&600u16.to_le_bytes());
        candidate[10..12].copy_from_slice(&320u16.to_le_bytes());
        assert!(rank(&encode(&candidate), &encode(&device)).is_some());
        let mut smaller = candidate;
        smaller[10..12].copy_from_slice(&160u16.to_le_bytes());
        assert!(
            rank(&encode(&candidate), &encode(&device)) > rank(&encode(&smaller), &encode(&device))
        );
        candidate[25] = 0x10;
        assert!(rank(&encode(&candidate), &encode(&device)).is_none());
        candidate[25] = 0;
        candidate[32] = b'L';
        assert!(!supported(&encode(&candidate)));
    }
    #[test]
    fn matches_legacy_screen_input_and_gender() {
        let encode = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let mut device = [0u8; 28];
        device[24] = 0x23;
        device[14] = 3 | 4;
        device[15] = 2;
        device[16..18].copy_from_slice(&1080u16.to_le_bytes());
        device[18..20].copy_from_slice(&1920u16.to_le_bytes());
        let mut candidate = [0u8; 28];
        candidate[24] = 0x22;
        candidate[14] = 1 | 4;
        candidate[15] = 2;
        candidate[16..18].copy_from_slice(&720u16.to_le_bytes());
        assert!(rank(&encode(&candidate), &encode(&device)).is_some());
        let mut exact = candidate;
        exact[14] = 3 | 4;
        assert!(
            rank(&encode(&exact), &encode(&device)) > rank(&encode(&candidate), &encode(&device))
        );
        candidate[24] = 0x24;
        assert!(rank(&encode(&candidate), &encode(&device)).is_none());
        candidate[24] = 0;
        candidate[15] = 1;
        assert!(rank(&encode(&candidate), &encode(&device)).is_none());
    }
}
