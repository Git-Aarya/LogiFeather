use super::{fap_call, keyboard::FEAT_ONBOARD_PROFILES, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::*;

type Result<T> = std::result::Result<T, HidppError>;
fn invalid() -> HidppError {
    HidppError::Io("Invalid or unsupported onboard profile or sector".into())
}
fn crc(data: &[u8]) -> u16 {
    let mut c = 0xffffu16;
    for x in data {
        c ^= u16::from(*x) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x1021
            } else {
                c << 1
            };
        }
    }
    c
}
fn seal(data: &mut [u8]) {
    let n = data.len() - 2;
    let sum = crc(&data[..n]);
    data[n..].copy_from_slice(&sum.to_be_bytes());
}
fn valid(data: &[u8]) -> bool {
    data.len() >= 254 && crc(data) == 0
}

const BUTTONS: [MouseButtonKind; 5] = {
    use MouseButtonKind::*;
    [Left, Right, Middle, Back, Forward]
};
const FUNCTIONS: [OnboardFunction; 11] = {
    use OnboardFunction::*;
    [
        TiltLeft,
        TiltRight,
        DpiUp,
        DpiDown,
        DpiCycle,
        DpiDefault,
        DpiShift,
        ProfileNext,
        ProfilePrev,
        ProfileCycle,
        GShift,
    ]
};
const MODS: [KeyMod; 4] = [KeyMod::Ctrl, KeyMod::Shift, KeyMod::Alt, KeyMod::Win];
fn decode(bytes: [u8; 4]) -> OnboardButtonAction {
    use OnboardButtonAction::*;
    match bytes {
        [128, 0, 255, 255] => Disabled,
        [128, 1, 0, m] if m.is_power_of_two() && m <= 16 => Mouse {
            button: BUTTONS[m.trailing_zeros() as usize],
        },
        [128, 2, m, usage] if m < 16 => Key {
            modifiers: MODS
                .iter()
                .enumerate()
                .filter_map(|(i, k)| (m & (1 << i) != 0).then_some(*k))
                .collect(),
            usage,
        },
        [128, 3, a, b] => Consumer {
            usage: u16::from_be_bytes([a, b]),
        },
        [144, f, 255, 0] if (1..=11).contains(&f) => Function {
            function: FUNCTIONS[f as usize - 1],
        },
        _ => Raw { bytes },
    }
}
fn encode(a: &OnboardButtonAction) -> [u8; 4] {
    use OnboardButtonAction::*;
    match a {
        Disabled => [128, 0, 255, 255],
        Mouse { button } => [
            128,
            1,
            0,
            1 << BUTTONS.iter().position(|v| v == button).unwrap(),
        ],
        Key { modifiers, usage } => [
            128,
            2,
            MODS.iter()
                .enumerate()
                .fold(0, |m, (i, k)| m | ((modifiers.contains(k) as u8) << i)),
            *usage,
        ],
        Consumer { usage } => [128, 3, (usage >> 8) as u8, *usage as u8],
        Function { function } => [
            144,
            1 + FUNCTIONS.iter().position(|v| v == function).unwrap() as u8,
            255,
            0,
        ],
        Raw { bytes } => *bytes,
    }
}
fn offset(i: u8, shift: bool) -> usize {
    32 + 64 * usize::from(shift) + 4 * i as usize
}
struct Layout {
    count: u8,
    buttons: u8,
    shift: bool,
    sectors: u8,
    size: usize,
    rom_count: u8,
}
impl Layout {
    fn parse(d: &[u8]) -> Result<Self> {
        if d.len() < 10
            || d[0] != 1
            || !(1..=5).contains(&d[1])
            || !(1..=5).contains(&d[3])
            || d[5] > 16
            || d[6] <= d[3]
        {
            return Err(invalid());
        }
        let size = u16::from_be_bytes([d[7], d[8]]) as usize;
        if !(254..=4096).contains(&size) {
            return Err(invalid());
        }
        Ok(Self {
            count: d[3],
            buttons: d[5],
            shift: d[9] & 3 == 2,
            sectors: d[6],
            size,
            rom_count: d[4],
        })
    }
    fn unpack(
        &self,
        d: &[u8],
        slot_index: u8,
        enabled: bool,
        hardware_writable: bool,
    ) -> Result<OnboardSlotProfile> {
        if d.len() != self.size || !valid(d) {
            return Err(invalid());
        }
        let mut button_mappings = Vec::new();
        for gshift in [false, true].into_iter().take(1 + usize::from(self.shift)) {
            for button_index in 0..self.buttons {
                let p = offset(button_index, gshift);
                button_mappings.push(OnboardButtonSlot {
                    button_index,
                    gshift,
                    action: decode(d[p..p + 4].try_into().unwrap()),
                });
            }
        }
        let words = |a: usize, b: usize| {
            let (pairs, _) = d[a..b].as_chunks();
            pairs.iter().map(|&x| u16::from_le_bytes(x))
        };
        let name = String::from_utf16_lossy(
            &words(160, 208)
                .take_while(|&x| x != 0 && x != 65535)
                .collect::<Vec<_>>(),
        );
        let dpi_stages: Vec<_> = words(3, 13).take_while(|&x| x != 0 && x != 65535).collect();
        use RgbEffectKind::*;
        let lighting_effect = match d[208] {
            0 => Off,
            3 => Cycle,
            4 => Wave,
            10 => Breathing,
            11 => Ripple,
            _ => Static,
        };
        let lighting_brightness = match d[208] {
            3 => d[216],
            10 => d[215],
            _ => 100,
        };
        Ok(OnboardSlotProfile {
            slot_index,
            enabled,
            name,
            default_dpi_idx: d[1],
            shift_dpi_idx: ((d[2] as usize) < dpi_stages.len()).then_some(d[2]),
            dpi_stages,
            report_rate_hz: 1000u16.checked_div(d[0].into()).unwrap_or(0),
            lighting_rgb: if matches!(d[208], 1 | 10 | 11) {
                [d[209], d[210], d[211]]
            } else {
                [d[13], d[14], d[15]]
            },
            lighting_effect,
            lighting_brightness,
            button_mappings,
            hardware_writable,
        })
    }
    fn patch(&self, d: &mut [u8], p: &OnboardSlotProfile) -> Result<()> {
        let old = self.unpack(d, p.slot_index, p.enabled, true)?;
        let n = p.dpi_stages.len();
        if !p.hardware_writable
            || !(1..=5).contains(&n)
            || p.default_dpi_idx as usize >= n
            || p.shift_dpi_idx.is_some_and(|x| x as usize >= n)
            || p.dpi_stages.iter().any(|&x| x == 0 || x == 65535)
            || p.name.encode_utf16().count() > 24
            || p.name.contains('\0')
        {
            return Err(invalid());
        }
        if p.report_rate_hz != old.report_rate_hz {
            d[0] = (1..=8u8)
                .find(|&i| 1000 / i as u16 == p.report_rate_hz)
                .ok_or_else(invalid)?;
        }
        d[1] = p.default_dpi_idx;
        if p.shift_dpi_idx != old.shift_dpi_idx {
            d[2] = p.shift_dpi_idx.unwrap_or(255);
        }
        if p.dpi_stages != old.dpi_stages {
            d[3..13].fill(0);
            for (b, v) in d[3..13].as_chunks_mut().0.iter_mut().zip(&p.dpi_stages) {
                *b = v.to_le_bytes();
            }
        }
        if p.name != old.name {
            d[160..208].fill(0);
            let (pairs, _) = d[160..208].as_chunks_mut();
            for (b, v) in pairs.iter_mut().zip(p.name.encode_utf16()) {
                *b = v.to_le_bytes();
            }
        }
        for m in &p.button_mappings {
            if m.button_index >= self.buttons || m.gshift && !self.shift {
                return Err(invalid());
            }
            let i = offset(m.button_index, m.gshift);
            let b = encode(&m.action);
            if matches!(m.action, OnboardButtonAction::Raw { .. }) && b != d[i..i + 4] {
                return Err(invalid());
            }
            d[i..i + 4].copy_from_slice(&b);
        }
        if (p.lighting_effect, p.lighting_rgb, p.lighting_brightness)
            != (
                old.lighting_effect,
                old.lighting_rgb,
                old.lighting_brightness,
            )
        {
            use RgbEffectKind::*;
            let e = &mut d[208..219];
            if p.lighting_effect != old.lighting_effect {
                e.fill(0);
            }
            let bright = p.lighting_brightness.min(100);
            let rgb = p.lighting_rgb;
            e[0] = match p.lighting_effect {
                Off => 0,
                Static => {
                    e[1..4].copy_from_slice(&rgb.map(|v| (v as u16 * bright as u16 / 100) as u8));
                    1
                }
                Cycle => {
                    e[6..8].copy_from_slice(&5000u16.to_be_bytes());
                    e[8] = bright;
                    3
                }
                Wave => {
                    e[7..9].copy_from_slice(&5000u16.to_be_bytes());
                    4
                }
                Breathing => {
                    e[1..4].copy_from_slice(&rgb);
                    e[4..6].copy_from_slice(&3000u16.to_be_bytes());
                    e[7] = bright;
                    10
                }
                Ripple => {
                    e[1..4].copy_from_slice(&rgb);
                    e[5..7].copy_from_slice(&20u16.to_be_bytes());
                    11
                }
                _ => return Err(invalid()),
            };
            d[13..16].copy_from_slice(&rgb);
        }
        seal(d);
        Ok(())
    }
}

struct Flash<'a> {
    ch: &'a mut dyn HidppChannel,
    cache: &'a mut FeatureCache,
    idx: u8,
    layout: Layout,
}
impl Flash<'_> {
    fn call(&mut self, f: u8, params: &[u8]) -> Result<Vec<u8>> {
        Ok(
            fap_call(self.ch, self.cache, self.idx, f, params, DEFAULT_TIMEOUT_MS)?
                .payload
                .to_vec(),
        )
    }
    fn read(&mut self, id: u16) -> Result<Vec<u8>> {
        let mut data = Vec::with_capacity(self.layout.size);
        while data.len() < self.layout.size {
            let off = data.len().min(self.layout.size - 16);
            let r = self.call(5, &[(id >> 8) as u8, id as u8, (off >> 8) as u8, off as u8])?;
            data.extend_from_slice(r.get(data.len() - off..16).ok_or_else(invalid)?);
        }
        Ok(data)
    }
    fn save(&mut self, id: u16, old: &[u8], new: &[u8]) -> Result<()> {
        if id >= self.layout.sectors as u16
            || !valid(old)
            || !valid(new)
            || new.len() != self.layout.size
            || new.len() != old.len()
            || !new.len().is_multiple_of(16)
        {
            return Err(invalid());
        }
        if new == old {
            return Ok(());
        }
        if self.read(id)? != old {
            return Err(invalid());
        }
        self.call(
            6,
            &[0, id as u8, 0, 0, (new.len() >> 8) as u8, new.len() as u8],
        )?;
        for chunk in new.as_chunks::<16>().0 {
            self.call(7, chunk)?;
        }
        self.call(8, &[])?;
        if self.read(id)? != new {
            return Err(HidppError::Io("Onboard profile verification failed".into()));
        }
        Ok(())
    }
    fn directory(&mut self, rom: bool) -> Result<Vec<u8>> {
        let d = self.read(if rom { 256 } else { 0 })?;
        if !valid(&d) {
            return Err(invalid());
        }
        let mut seen = Vec::new();
        for e in d.as_chunks::<4>().0.iter().take(self.layout.count as usize) {
            if e[..2] == [255, 255] {
                break;
            }
            if e[0] != u8::from(rom)
                || e[1] == 0
                || e[1] >= self.layout.sectors
                || e[2] > 1
                || seen.contains(&e[1])
            {
                return Err(invalid());
            }
            seen.push(e[1]);
        }
        if seen.is_empty() || d[seen.len() * 4..][..2] != [255, 255] {
            return Err(invalid());
        }
        Ok(d)
    }
    fn entry(&self, dir: &[u8], slot: u8) -> Result<(u16, bool)> {
        if !(1..=self.layout.count).contains(&slot) {
            return Err(invalid());
        }
        let e = &dir[4 * (slot - 1) as usize..];
        if e[0] > 1
            || e[1] == 0
            || e[1] >= self.layout.sectors
            || dir
                .as_chunks::<4>()
                .0
                .iter()
                .take(slot as usize)
                .any(|v| v[0] == 255)
        {
            return Err(invalid());
        }
        Ok((u16::from_be_bytes([e[0], e[1]]), e[2] != 0))
    }
}
/// Convert the UI's one-based slot into the sector referenced by the device directory.
pub fn sector_for_slot(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    slot: u8,
) -> Result<u16> {
    let idx = resolve_feature(ch, cache, FEAT_ONBOARD_PROFILES)?;
    let layout = Layout::parse(&fap_call(ch, cache, idx, 0, &[], DEFAULT_TIMEOUT_MS)?.payload)?;
    let mut f = Flash {
        ch,
        cache,
        idx,
        layout,
    };
    let dir = f.directory(false).or_else(|_| f.directory(true))?;
    let (sector, enabled) = f.entry(&dir, slot)?;
    if !enabled {
        return Err(HidppError::Io(
            "Enable the onboard slot before activating it".into(),
        ));
    }
    Ok(sector)
}

pub fn access(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    cmd: &HardwareCommand,
    previous: Option<&OnboardMemoryState>,
) -> Result<OnboardMemoryState> {
    use HardwareCommand::*;
    let idx = resolve_feature(ch, cache, FEAT_ONBOARD_PROFILES)?;
    let layout = Layout::parse(&fap_call(ch, cache, idx, 0, &[], DEFAULT_TIMEOUT_MS)?.payload)?;
    let mut f = Flash {
        ch,
        cache,
        idx,
        layout,
    };
    let host_mode = f.call(2, &[])?.first() == Some(&2);
    let active = f.call(4, &[])?;
    let active_id = u16::from_be_bytes(active.get(..2).ok_or_else(invalid)?.try_into().unwrap());
    let read_only = matches!(cmd, ReadOnboardMemory { .. });
    let mut dir = match f.directory(false) {
        Ok(v) => v,
        Err(_) if read_only => f.directory(true)?,
        Err(e) => return Err(e),
    };
    let writable = dir[0] == 0
        && f.layout.size.is_multiple_of(16)
        && dir
            .as_chunks::<4>()
            .0
            .iter()
            .take(f.layout.count as usize)
            .take_while(|e| e[0] != 255)
            .any(|e| u16::from_be_bytes([e[0], e[1]]) == active_id);
    let mut state = OnboardMemoryState {
        host_mode,
        active_slot: 1,
        slots: Vec::new(),
    };
    for slot in 1..=f.layout.count {
        let Ok((id, enabled)) = f.entry(&dir, slot) else {
            break;
        };
        if id == active_id {
            state.active_slot = slot;
        }
        let data = f.read(id)?;
        state
            .slots
            .push(f.layout.unpack(&data, slot, enabled, writable)?);
    }
    if read_only {
        return Ok(state);
    }
    if !writable || previous != Some(&state) {
        return Err(HidppError::Io(
            "Read onboard memory again before editing".into(),
        ));
    }
    let slot = match cmd {
        WriteOnboardSlot { profile, .. } => profile.slot_index,
        SetOnboardSlotEnabled { slot, .. } | ResetOnboardSlot { slot, .. } => *slot,
        CopyOnboardSlot { to_slot, .. } => *to_slot,
        _ => return Err(invalid()),
    };
    let (id, enabled) = f.entry(&dir, slot)?;
    let mut enable = enabled;
    let old = f.read(id)?;
    if f.layout.unpack(&old, slot, enabled, true)? != state.slots[slot as usize - 1] {
        return Err(invalid());
    }
    let mut data = old.clone();
    match cmd {
        WriteOnboardSlot { profile, .. } => {
            f.layout.patch(&mut data, profile)?;
            enable = profile.enabled;
        }
        SetOnboardSlotEnabled { enabled, .. } => enable = *enabled,
        CopyOnboardSlot { from_slot, .. } => {
            let (src, _) = f.entry(&dir, *from_slot)?;
            data = f.read(src)?;
        }
        ResetOnboardSlot { .. } => {
            if f.layout.rom_count == 0 {
                return Err(invalid());
            }
            let factory = f.directory(true)?;
            let (src, _) = f.entry(&factory, slot.min(f.layout.rom_count))?;
            data = f.read(src)?;
        }
        _ => return Err(invalid()),
    }
    if !enable
        && enabled
        && (slot == state.active_slot || state.slots.iter().filter(|p| p.enabled).count() < 2)
    {
        return Err(invalid());
    }
    if f.read(0)? != dir {
        return Err(invalid());
    }
    f.save(id, &old, &data)?;
    if enable != enabled {
        let before = dir.clone();
        dir[4 * (slot - 1) as usize + 2] = enable as u8;
        seal(&mut dir);
        f.save(0, &before, &dir)?;
    }
    state.slots[slot as usize - 1] = f.layout.unpack(&data, slot, enable, true)?;
    Ok(state)
}
#[cfg(test)]
mod tests {
    use super::*;

    use crate::hid::protocol::HidppPacket;
    struct Memory {
        sectors: Vec<Vec<u8>>,
        target: usize,
        buffer: Vec<u8>,
        commits: usize,
    }
    impl HidppChannel for Memory {
        fn channel_id(&self) -> &str {
            "memory"
        }
        fn supports_short_reports(&self) -> bool {
            false
        }
        fn drain_notifications(&mut self) -> Vec<HidppPacket> {
            vec![]
        }
        fn transact(&mut self, r: &HidppPacket, _: u32) -> Result<HidppPacket> {
            let b = &r.payload;
            let data: &[u8] = match r.function_id() {
                0 => &[1, 1, 0, 2, 0, 5, 4, 1, 0, 0],
                2 => &[1],
                4 => &[0, 1],
                5 => &self.sectors[b[1] as usize][b[3] as usize..],
                6 => {
                    assert_eq!(&b[2..6], &[0, 0, 1, 0]);
                    self.target = b[1] as usize;
                    self.buffer.clear();
                    &[]
                }
                7 => {
                    self.buffer.extend_from_slice(b);
                    &[]
                }
                8 => {
                    assert_eq!(self.buffer.len(), 256);
                    assert!(valid(&self.buffer));
                    self.sectors[self.target] = self.buffer.clone();
                    self.commits += 1;
                    &[]
                }
                _ => panic!(),
            };
            Ok(HidppPacket::new_long(1, r.sub_id, r.address, data))
        }
    }
    #[test]
    fn flash_rejects_stale_or_corrupt_slots() {
        let mut dir = vec![255; 256];
        dir[..8].copy_from_slice(&[0, 1, 1, 0, 0, 2, 1, 0]);
        seal(&mut dir);
        let mut d = vec![255; 256];
        d[..5].copy_from_slice(&[1, 0, 0, 144, 1]);
        seal(&mut d);
        let mut mem = Memory {
            sectors: vec![dir, d.clone(), d],
            target: 0,
            buffer: vec![],
            commits: 0,
        };
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(FEAT_ONBOARD_PROFILES, 1);
        use HardwareCommand::*;
        let state = access(
            &mut mem,
            &mut cache,
            &ReadOnboardMemory {
                device_id: String::new(),
            },
            None,
        )
        .unwrap();
        let mut profile = state.slots[1].clone();
        profile.dpi_stages = vec![800];
        let write = WriteOnboardSlot {
            device_id: String::new(),
            profile,
        };
        let next = access(&mut mem, &mut cache, &write, Some(&state)).unwrap();
        assert_eq!(mem.commits, 1);
        assert_eq!(next.slots[1].dpi_stages, [800]);
        assert!(access(&mut mem, &mut cache, &write, Some(&state)).is_err());
        let copy = CopyOnboardSlot {
            device_id: String::new(),
            from_slot: 2,
            to_slot: 1,
        };
        let new = access(&mut mem, &mut cache, &copy, Some(&next)).unwrap();
        assert_eq!(mem.sectors[1], mem.sectors[2]);
        mem.sectors[2][13] ^= 1;
        assert!(access(&mut mem, &mut cache, &write, Some(&new)).is_err());
        assert_eq!(mem.commits, 2);
    }
    #[test]
    fn ccitt_and_corruption() {
        assert_eq!(crc(b"123456789"), 0x29b1);
        let mut d = [0xff; 256];
        seal(&mut d);
        assert!(valid(&d));
        d[50] ^= 1;
        assert!(!valid(&d));
    }
    #[test]
    fn profile_roundtrip() {
        let l = Layout::parse(&[1, 1, 0, 5, 1, 6, 8, 1, 0, 2]).unwrap();
        let mut d = [255; 256];
        d[..7].copy_from_slice(&[1, 0, 1, 144, 1, 32, 3]);
        d[19] = 17;
        seal(&mut d);
        let mut p = l.unpack(&d, 1, true, true).unwrap();
        let orig = d;
        l.patch(&mut d, &p).unwrap();
        assert_eq!(d, orig);
        p.name = "Test".into();
        p.dpi_stages = vec![800, 1600, 3200];
        p.report_rate_hz = 500;
        p.button_mappings[6].action = OnboardButtonAction::Key {
            modifiers: vec![KeyMod::Ctrl],
            usage: 4,
        };
        p.lighting_effect = RgbEffectKind::Breathing;
        p.lighting_brightness = 53;
        l.patch(&mut d, &p).unwrap();
        assert_eq!(d[19], 17);
        assert_eq!(l.unpack(&d, 1, true, true).unwrap(), p);
        p.hardware_writable = false;
        assert!(l.patch(&mut d, &p).is_err());
        p.hardware_writable = true;
        p.default_dpi_idx = 5;
        assert!(l.patch(&mut d, &p).is_err());
    }
}
