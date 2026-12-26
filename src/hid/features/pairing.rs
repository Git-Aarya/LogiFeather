use crate::hid::protocol::{HidppChannel, HidppError, HidppPacket};
use crate::types::*;
use std::time::{Duration, Instant};

pub struct ReceiverState {
    pub info: ReceiverInfo,
    pub deadline: Option<Instant>,
    connecting: bool,
}
impl ReceiverState {
    pub fn new(pid: u16, key: &str) -> Option<Self> {
        let (protocol, max_slots) = match pid {
            0xc548 => (ReceiverProtocol::Bolt, 6),
            0xc52b | 0xc532 => (ReceiverProtocol::Unifying, 6),
            0xc547 | 0xc545 => (ReceiverProtocol::Lightspeed, 2),
            0xc53f => (ReceiverProtocol::Lightspeed, 1),
            _ => return None,
        };
        Some(Self {
            info: ReceiverInfo {
                receiver_id: format!("{pid:04x}:{key}"),
                name: format!("{protocol:?} receiver ({pid:04X})"),
                protocol,
                max_slots,
                slots: vec![],
                can_pair: true,
                can_unpair: true,
                pairing_status: PairingStatus::Idle,
            },
            deadline: None,
            connecting: false,
        })
    }
    pub fn refresh(&mut self, ch: &mut dyn HidppChannel) {
        self.info.slots = super::root::query_receiver_paired_slots(
            ch,
            self.info.protocol == ReceiverProtocol::Bolt,
        )
        .into_iter()
        .filter(|s| s.slot <= self.info.max_slots)
        .map(|s| ReceiverSlotInfo {
            slot: s.slot,
            device_name: s.name.unwrap_or_else(|| format!("Slot {}", s.slot)),
            kind: s.kind,
            wpid: s.wpid,
            serial: None,
            online: s.link_online.unwrap_or(false),
            device_id: None,
        })
        .collect();
    }
    fn send(&self, ch: &mut dyn HidppChannel, reg: u8, args: &[u8]) -> Result<(), HidppError> {
        let packet = if reg == 0xc1 {
            HidppPacket::new_long(255, 0x82, reg, args)
        } else {
            HidppPacket::new_short(255, 0x80, reg, args)
        };
        ch.transact(&packet, 1200).map(|_| ())
    }
    pub fn command(
        &mut self,
        ch: &mut dyn HidppChannel,
        cmd: &HardwareCommand,
    ) -> Result<(), HidppError> {
        let bolt = self.info.protocol == ReceiverProtocol::Bolt;
        match cmd {
            HardwareCommand::StartPairing { timeout_secs, .. } => {
                let timeout_secs = (*timeout_secs).clamp(1, 120);
                if self.deadline.is_some() || self.info.slots.len() >= self.info.max_slots as usize
                {
                    return Err(HidppError::Io("Receiver busy or full".into()));
                }
                if bolt {
                    self.send(ch, 0xc0, &[timeout_secs, 1])?
                } else {
                    self.send(ch, 0xb2, &[1, 0, timeout_secs])?
                }
                self.deadline = Some(Instant::now() + Duration::from_secs(timeout_secs as u64));
                self.connecting = false;
                self.info.pairing_status = PairingStatus::Scanning { timeout_secs };
                return Ok(());
            }
            HardwareCommand::CancelPairing { .. } => {
                if bolt && self.connecting {
                    self.send(ch, 0xc1, &[2, 0])?
                } else if bolt {
                    self.send(ch, 0xc0, &[0, 2])?
                } else {
                    self.send(ch, 0xb2, &[2])?
                }
            }
            HardwareCommand::UnpairSlot { slot, .. } => {
                let before = self
                    .info
                    .slots
                    .iter()
                    .find(|s| s.slot == *slot)
                    .and_then(|s| s.wpid);
                self.refresh(ch);
                if self.deadline.is_some()
                    || before.is_none()
                    || !self
                        .info
                        .slots
                        .iter()
                        .any(|s| s.slot == *slot && s.wpid == before)
                {
                    return Err(HidppError::Io(
                        "Refresh and confirm the occupied receiver slot".into(),
                    ));
                }
                self.send(ch, if bolt { 0xc1 } else { 0xb2 }, &[3, *slot])?;
                self.info.slots.retain(|s| s.slot != *slot);
            }
            _ => return Err(HidppError::Io("Invalid receiver command".into())),
        }
        self.deadline = None;
        self.info.pairing_status = PairingStatus::Idle;
        Ok(())
    }
    pub fn notify(&mut self, ch: &mut dyn HidppChannel, p: &HidppPacket) -> bool {
        if self.deadline.is_none() {
            return false;
        }
        let d = &p.payload;
        let bolt = self.info.protocol == ReceiverProtocol::Bolt;
        if p.device_index != 255 && p.sub_id != 0x41 {
            return false;
        }
        self.info.pairing_status = match p.sub_id {
            0x4f if bolt && !self.connecting && d.len() >= 15 && d[1] == 0 => {
                let mut args = vec![1, 0];
                args.extend_from_slice(&d[6..12]);
                args.extend([d[14], if d[3] == 1 { 20 } else { 10 }]);
                match self.send(ch, 0xc1, &args) {
                    Ok(()) => {
                        self.connecting = true;
                        return false;
                    }
                    Err(e) => PairingStatus::Failed(e.to_string()),
                }
            }
            0x4d if bolt && d.len() >= 6 && d[..6].iter().all(u8::is_ascii_digit) => {
                PairingStatus::PasskeyRequired {
                    passkey: String::from_utf8_lossy(&d[..6]).into_owned(),
                }
            }
            0x54 if bolt && d.len() >= 8 && p.address == 2 && d[0] == 0 => self.paired(ch, d[7]),
            0x41 if !bolt
                && p.device_index <= self.info.max_slots
                && p.device_index > 0
                && !self.info.slots.iter().any(|s| s.slot == p.device_index)
                && d.first().is_some_and(|v| v & 64 == 0) =>
            {
                self.paired(ch, p.device_index)
            }
            0x53 | 0x54 | 0x4a if d.first().is_some_and(|v| *v != 0) => {
                PairingStatus::Failed(format!("Receiver error {}", d[0]))
            }
            _ => return false,
        };
        if !matches!(
            self.info.pairing_status,
            PairingStatus::PasskeyRequired { .. }
        ) {
            self.deadline = None
        }
        true
    }
    fn paired(&mut self, ch: &mut dyn HidppChannel, slot: u8) -> PairingStatus {
        self.refresh(ch);
        PairingStatus::Paired {
            device_name: self
                .info
                .slots
                .iter()
                .find(|s| s.slot == slot)
                .map(|s| s.device_name.clone())
                .unwrap_or_else(|| format!("Slot {slot}")),
        }
    }
    pub fn event(&self) -> DeviceEvent {
        DeviceEvent::PairingStatusChanged {
            receiver_id: self.info.receiver_id.clone(),
            status: self.info.pairing_status.clone(),
        }
    }
}
