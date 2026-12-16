use super::{u16_at, u32_at};

pub(super) struct Table {
    pub width: usize,
    pub case_count: usize,
    pub cases: Vec<(i32, i32)>,
}

pub(super) fn table(bytes: &[u8], start: usize, pc: usize, count: usize, case_limit: usize) -> Result<Table, String> {
    if pc % 2 != 0 || pc + 2 > count {
        return Err("Unaligned or truncated DEX switch payload".into());
    }
    let at = start + pc * 2;
    let kind = u16_at(bytes, at)?;
    let size = usize::from(u16_at(bytes, at + 2)?);
    let width = match kind {
        0x0100 => 4 + size * 2,
        0x0200 => 2 + size * 4,
        _ => return Err("Invalid DEX switch payload kind".into()),
    };
    if pc + width > count {return Err("Truncated DEX switch payload".into());}
    let first = if kind == 0x0100 {u32_at(bytes, at + 4)? as i32} else {0};
    let inspected = size.min(case_limit);
    let mut cases = Vec::with_capacity(inspected);
    for i in 0..inspected {
        let key = if kind == 0x0100 {
            first.checked_add(i as i32).ok_or("DEX switch key overflow")?
        } else {u32_at(bytes, at + 4 + i * 4)? as i32};
        if cases.last().is_some_and(|(previous, _)| *previous >= key) {
            return Err("DEX sparse switch keys are not strictly increasing".into());
        }
        let target_at = if kind == 0x0100 {at + 8 + i * 4}
            else {at + 4 + size * 4 + i * 4};
        cases.push((key,u32_at(bytes,target_at)? as i32));
    }
    Ok(Table {width,case_count:size,cases})
}
