//! Shared Samsung Galaxy Buds RFCOMM frame protocol & state machine (reused on Windows and Linux).

use serde::Serialize;

pub const LABEL: &str = "buds";

/// What differs between the Buds generations (GalaxyBudsClient's device specs).
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Legacy, // Galaxy Buds (2019)
    Plus,   // Galaxy Buds+
    Live,   // Galaxy Buds Live
    Modern, // Buds Pro, Buds2, Buds2 Pro, Buds FE, Buds3 (Pro / FE), Buds Core and newer
}

pub const UUID_LEGACY: u128 = 0x00001102_0000_1000_8000_00805f9b34fd;
pub const UUID_STANDARD: u128 = 0x00001101_0000_1000_8000_00805f9b34fb;
pub const UUID_NEW: u128 = 0x2e73a4ad_332d_41fc_90e2_16bef06523f2;

#[cfg(target_os = "linux")]
pub fn uuid_str(u: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (u >> 96) as u32,
        ((u >> 80) & 0xffff) as u16,
        ((u >> 64) & 0xffff) as u16,
        ((u >> 48) & 0xffff) as u16,
        (u & 0xffff_ffff_ffff) as u64,
    )
}

/// The family from the name, and the serial UUIDs to try in order.
pub fn guess(name: &str) -> (Option<Family>, Vec<u128>) {
    let n = name.to_lowercase();
    if n.contains("buds live") { return (Some(Family::Live), vec![UUID_STANDARD]); }
    if n.contains("buds+") { return (Some(Family::Plus), vec![UUID_STANDARD]); }
    if n.contains("buds pro") { return (Some(Family::Modern), vec![UUID_STANDARD]); }
    if n.contains("galaxy buds (") { return (Some(Family::Legacy), vec![UUID_LEGACY]); }
    if ["buds2", "buds3", "buds4", "buds fe", "buds core"].iter().any(|k| n.contains(k)) {
        return (Some(Family::Modern), vec![UUID_NEW]);
    }
    (None, vec![UUID_NEW, UUID_STANDARD, UUID_LEGACY])
}

pub fn family_for_uuid(uuid: u128) -> Family {
    if uuid == UUID_LEGACY {
        Family::Legacy
    } else if uuid == UUID_STANDARD {
        Family::Plus
    } else {
        Family::Modern
    }
}

#[derive(Serialize, Clone, Default)]
pub struct State {
    pub name: String,
    /// "connecting" | "connected" | "error" | "closed"
    pub status: &'static str,
    pub family: Option<Family>,
    pub battery_l: Option<u8>,
    pub battery_r: Option<u8>,
    pub battery_case: Option<u8>,
    /// 0 off, 1 noise cancelling, 2 ambient (Buds Live: 0 / 1; Buds / Buds+: 0 / 2)
    pub noise: Option<u8>,
    /// 0 Normal, 1 Graves, 2 Suave, 3 Dinâmico, 4 Claro, 5 Agudos
    pub eq: Option<u8>,
    pub can_anc: bool,
    pub can_ambient: bool,
}

impl State {
    pub const fn closed() -> Self {
        Self {
            name: String::new(),
            status: "closed",
            family: None,
            battery_l: None,
            battery_r: None,
            battery_case: None,
            noise: None,
            eq: None,
            can_anc: false,
            can_ambient: false,
        }
    }
}

pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

pub fn encode(family: Family, id: u8, payload: &[u8]) -> Vec<u8> {
    let size = 1 + payload.len() + 2;
    let mut body = vec![id];
    body.extend_from_slice(payload);
    let crc = crc16(&body);
    let mut out = Vec::with_capacity(size + 4);
    if family == Family::Legacy {
        out.extend_from_slice(&[0xFE, 0, size as u8]);
    } else {
        out.push(0xFD);
        out.extend_from_slice(&(size as u16).to_le_bytes());
    }
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc.to_le_bytes());
    out.push(if family == Family::Legacy { 0xEE } else { 0xDD });
    out
}

/// Whole messages at the start of `buf` -> (id, payload); consumed bytes are removed, junk is skipped.
pub fn decode(family: Family, buf: &mut Vec<u8>) -> Vec<(u8, Vec<u8>)> {
    let (som, eom, hdr) = if family == Family::Legacy { (0xFE, 0xEE, 2) } else { (0xFD, 0xDD, 2) };
    let mut out = Vec::new();
    loop {
        match buf.iter().position(|&b| b == som) {
            Some(0) => {}
            Some(i) => { buf.drain(..i); }
            None => { buf.clear(); return out; }
        }
        if buf.len() < 1 + hdr { return out; }
        let size = if family == Family::Legacy {
            buf[2] as usize
        } else {
            (u16::from_le_bytes([buf[1], buf[2]]) & 0x3FF) as usize
        };
        let total = 1 + hdr + size + 1;
        if size < 3 { buf.drain(..1); continue; }
        if buf.len() < total { return out; }
        let body = &buf[1 + hdr..1 + hdr + size];
        let ok = buf[total - 1] == eom && {
            let (data, crc) = body.split_at(size - 2);
            crc16(data) == u16::from_le_bytes([crc[0], crc[1]])
        };
        if ok {
            out.push((body[0], body[1..size - 2].to_vec()));
            buf.drain(..total);
        } else {
            buf.drain(..1);
        }
    }
}

fn pct(v: u8) -> Option<u8> {
    if v == 0 || v > 100 { None } else { Some(v) }
}

fn eq_from(family: Family, enabled: u8, raw: u8) -> u8 {
    if family == Family::Legacy {
        if enabled == 0 { 0 } else { (if raw >= 5 { raw - 5 } else { raw }) + 1 }
    } else {
        raw.min(5)
    }
}

/// Applies an incoming Buds packet to `st`; returns `true` when state changed and should be emitted.
pub fn apply_message(st: &mut State, id: u8, p: &[u8]) -> bool {
    let Some(f) = st.family else { return false };
    let g = |i: usize| p.get(i).copied();
    match id {
        96 => {
            if f == Family::Legacy {
                st.battery_l = g(1).and_then(pct);
                st.battery_r = g(2).and_then(pct);
            } else {
                st.battery_l = g(1).and_then(pct);
                st.battery_r = g(2).and_then(pct);
                st.battery_case = g(6).and_then(pct);
            }
        }
        97 => {
            st.battery_l = g(2).and_then(pct);
            st.battery_r = g(3).and_then(pct);
            match f {
                Family::Legacy => {
                    st.noise = g(7).map(|a| if a == 1 { 2 } else { 0 });
                    if let (Some(e), Some(m)) = (g(10), g(11)) {
                        st.eq = Some(eq_from(f, e, m));
                    }
                }
                Family::Plus => {
                    st.battery_case = g(7).and_then(pct);
                    st.noise = g(8).map(|a| if a == 1 { 2 } else { 0 });
                    st.eq = g(11).map(|m| eq_from(f, 1, m));
                }
                Family::Live => {
                    st.battery_case = g(7).and_then(pct);
                    st.eq = g(9).map(|m| eq_from(f, 1, m));
                    st.noise = g(12).map(|a| if a == 1 { 1 } else { 0 });
                }
                Family::Modern => {
                    st.battery_case = g(7).and_then(pct);
                    st.eq = g(9).map(|m| eq_from(f, 1, m));
                    st.noise = g(12).filter(|m| *m <= 3);
                }
            }
        }
        119 if f == Family::Modern => { st.noise = g(0).filter(|m| *m <= 3); }
        129 if matches!(f, Family::Legacy | Family::Plus) => { st.noise = g(0).map(|a| if a == 1 { 2 } else { 0 }); }
        _ => return false,
    }
    true
}

pub fn noise_frame(f: Family, mode: u8) -> Option<Vec<u8>> {
    match f {
        Family::Modern if mode <= 2 => Some(encode(f, 120, &[mode])),
        Family::Live if mode <= 1 => Some(encode(f, 152, &[mode])),
        Family::Legacy | Family::Plus if mode == 0 || mode == 2 => Some(encode(f, 128, &[(mode == 2) as u8])),
        _ => None,
    }
}

pub fn eq_frame(f: Family, preset: u8) -> Vec<u8> {
    let preset = preset.min(5);
    let payload = if f == Family::Legacy {
        vec![(preset > 0) as u8, preset.saturating_sub(1) + 5]
    } else {
        vec![preset]
    };
    encode(f, 134, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_round_trip() {
        let f = encode(Family::Modern, 0x78, &[2]);
        let mut buf = vec![0x00, 0x11]; // junk before a frame is skipped
        buf.extend_from_slice(&f);
        buf.extend_from_slice(&f[..3]); // and a frame cut in half waits for the rest
        assert_eq!(decode(Family::Modern, &mut buf), vec![(0x78, vec![2])]);
        assert_eq!(buf, f[..3].to_vec());
        assert_eq!((f[0], *f.last().unwrap()), (0xFD, 0xDD));
        let l = encode(Family::Legacy, 0x86, &[1, 6]);
        let mut lb = l.clone();
        assert_eq!(decode(Family::Legacy, &mut lb), vec![(0x86, vec![1, 6])]);
    }

    #[test]
    fn crc_matches_reference() {
        // CRC-16/XMODEM check value, and GalaxyBudsClient's example message (id 0x61 + payload; CRC sent 0x0F 0xF3)
        assert_eq!(crc16(b"123456789"), 0x31C3);
        let msg = [0x61, 0x02, 0x00, 0x4B, 0x5F, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x00, 0x02, 0x00, 0x13];
        assert_eq!(crc16(&msg).to_le_bytes(), [0x0F, 0xF3]);
    }
}
