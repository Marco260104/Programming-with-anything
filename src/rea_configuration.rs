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
            .all(|(i, &byte)| matches!(i, 0..=5 | 8..=9 | 12..=13 | 20..=21 | 26..=27) || byte == 0)
            && candidate
                .get(4)
                .is_none_or(|&c| c == 0 || c.is_ascii_lowercase())
            && candidate
                .get(5)
                .is_none_or(|&c| c == 0 || c.is_ascii_lowercase())
            && (candidate.get(4).copied().unwrap_or(0) == 0)
                == (candidate.get(5).copied().unwrap_or(0) == 0)
    })
}

pub fn rank(
    candidate_hex: &str,
    device_hex: &str,
) -> Option<(u8, u8, u8, u16, u8, u8, u8, u8, u16)> {
    let candidate = from_hex(candidate_hex)?;
    let device = from_hex(device_hex)?;
    if !supported(candidate_hex) {
        return None;
    }
    let mcc = word(&candidate, 0);
    let mnc = word(&candidate, 2);
    let language = word(&candidate, 4);
    let smallest_width = word(&candidate, 26);
    let orientation = candidate.get(8).copied().unwrap_or(0);
    let touch = candidate.get(9).copied().unwrap_or(0);
    let keyboard = candidate.get(12).copied().unwrap_or(0);
    let navigation = candidate.get(13).copied().unwrap_or(0);
    let sdk = word(&candidate, 20);
    if (mcc != 0 && mcc != word(&device, 0))
        || (mnc != 0 && mnc != word(&device, 2))
        || (language != 0 && language != word(&device, 4))
        || (smallest_width != 0 && smallest_width > word(&device, 26))
        || (orientation != 0 && orientation != device.get(8).copied().unwrap_or(0))
        || (touch != 0 && touch != device.get(9).copied().unwrap_or(0))
        || (keyboard != 0 && keyboard != device.get(12).copied().unwrap_or(0))
        || (navigation != 0 && navigation != device.get(13).copied().unwrap_or(0))
        || (sdk != 0 && sdk > word(&device, 20))
    {
        return None;
    }
    Some((
        u8::from(mcc != 0),
        u8::from(mnc != 0),
        u8::from(language != 0),
        smallest_width,
        u8::from(orientation != 0),
        u8::from(touch != 0),
        u8::from(keyboard != 0),
        u8::from(navigation != 0),
        sdk,
    ))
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
    fn matches_language_only_without_guessing_region_or_packed_locales() {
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
}
