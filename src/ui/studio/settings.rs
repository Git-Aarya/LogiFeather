//! Receivers, Flow, general settings and backups.

use super::*;
use crate::flow::generate_pairing_key;
use crate::types::{FlowConfig, FlowEdge, PairingStatus, ReceiverProtocol, RingTriggerMode};

const PAIRING_SECS: u8 = 60;

/// Completes a typed web address. `None` for anything that a browser would not open.
pub(super) fn web_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
    let is_web = ["http", "https"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    let is_complete = !rest.is_empty() && !rest.contains(char::is_whitespace);
    (is_web && is_complete).then(|| format!("{}://{rest}", scheme.to_ascii_lowercase()))
}

/// Whether `name` can be an environment variable. Keys pasted by mistake usually cannot.
fn is_variable_name(name: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(is_word)
}

impl Studio {
    pub(super) fn settings_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        if !self.receivers_requested {
            self.receivers_requested = true;
            self.outbox
                .push(DeckEvent::Hardware(HardwareCommand::RefreshReceivers));
        }
        let receivers = self.data.receivers.clone();
        let mut columns = Columns::new((x, y, w));
        for (i, receiver) in receivers.iter().enumerate() {
            columns.place(|at| self.receiver_card(ui, i, receiver, at));
        }
        if receivers.is_empty() {
            columns.place(|at| {
                let text = "Plug in a Logi Bolt, LIGHTSPEED or Unifying receiver to add devices \
                            to it. Bluetooth devices are added in Windows Settings.";
                self.empty_page(ui, at, "No receiver", text)
            });
        }
        columns.place(|at| self.general_card(ui, at));
        columns.place(|at| self.ring_settings_card(ui, at));
        columns.place(|at| self.assistant_card(ui, at));
        columns.place(|at| self.flow_card(ui, at));
        columns.place(|at| self.backup_card(ui, at));
        columns.place(|at| self.status_card(ui, at));
        columns.bottom()
    }

    fn receiver_card(
        &mut self,
        ui: &mut Ui,
        index: usize,
        receiver: &ReceiverInfo,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("receiver", index), x, y, w, &receiver.name);
        for slot in &receiver.slots {
            let state = if slot.online { "Connected" } else { "Asleep" };
            let sub = format!("Slot {}, {}, {state}", slot.slot, slot.kind.label());
            let control = ui.label(&mut card, &slot.device_name, &sub, 118.0);
            let id = Id("unpair", index * 16 + usize::from(slot.slot));
            if receiver.can_unpair && ui.confirm_button(id, control, "Unpair") {
                self.outbox
                    .push(DeckEvent::Hardware(HardwareCommand::UnpairSlot {
                        receiver_id: receiver.receiver_id.clone(),
                        slot: slot.slot,
                    }));
            }
        }
        let used = receiver.slots.len();
        ui.note(&mut card, &format!("{used} of {} slots used", receiver.max_slots));
        let pairing = matches!(
            receiver.pairing_status,
            PairingStatus::Scanning { .. } | PairingStatus::PasskeyRequired { .. }
        );
        match &receiver.pairing_status {
            PairingStatus::Idle => {}
            PairingStatus::Scanning { .. } => {
                let text = match receiver.protocol {
                    ReceiverProtocol::Bolt => {
                        "Hold the Easy-Switch button of the device until its light blinks fast."
                    }
                    _ => "Turn the device off and on again next to the receiver.",
                };
                ui.note_colored(&mut card, text, COLOR_ACCENT_TEXT);
            }
            PairingStatus::PasskeyRequired { passkey } => {
                ui.note_colored(
                    &mut card,
                    "Type this on the new keyboard, then press Enter. On a mouse, press the \
                     buttons in this order.",
                    COLOR_ACCENT_TEXT,
                );
                let row = card.row(44.0);
                ui.text(row, passkey, F::Big, COLOR_TEXT_PRIMARY, Center);
            }
            PairingStatus::Paired { device_name } => {
                let text = format!("{device_name} was added");
                ui.note_colored(&mut card, &text, COLOR_SUCCESS);
            }
            PairingStatus::Failed(reason) => ui.note_colored(&mut card, reason, COLOR_ERROR),
        }
        let row = card.row(38.0);
        let button = RectF::xywh(row.left, row.top + 6.0, 130.0, 30.0);
        let receiver_id = receiver.receiver_id.clone();
        if pairing {
            if ui.button(button, "Cancel", Style::Normal) {
                self.outbox
                    .push(DeckEvent::Hardware(HardwareCommand::CancelPairing {
                        receiver_id,
                    }));
            }
        } else if receiver.can_pair && ui.button(button, "Add device", Style::Primary) {
            self.outbox
                .push(DeckEvent::Hardware(HardwareCommand::StartPairing {
                    receiver_id,
                    timeout_secs: PAIRING_SECS,
                }));
        }
        ui.end_card(card)
    }

    fn general_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let now = self.data.config.general.clone();
        let mut new = now.clone();
        let mut card = ui.card(Id("general", 0), x, y, w, "General");
        if ui.toggle(&mut card, "Start with Windows", "", self.data.startup_registered) {
            self.outbox.push(DeckEvent::ToggleStartWithWindows);
        }
        let mut toggle = |title: &str, sub: &str, value: &mut bool| {
            if ui.toggle(&mut card, title, sub, *value) {
                *value = !*value;
            }
        };
        let sub = "Opens only the icon next to the clock.";
        toggle("Start hidden", sub, &mut new.start_minimized);
        toggle("Button assignments", "", &mut new.enable_remapping);
        toggle("Light around the pointer", "", &mut new.cursor_glow_effects);
        let sub = "Shows a notification.";
        toggle("Warn about low batteries", sub, &mut new.low_battery_notifications);
        let value = f32::from(now.low_battery_threshold.clamp(5, 50));
        let show = |v: f32| format!("{v:.0}%");
        let id = Id("battery-threshold", 0);
        if let Some(v) = ui.slider_row(&mut card, id, "Warn below", value, (5.0, 50.0), show) {
            new.low_battery_threshold = v.round() as u8;
        }
        let value = now.poll_interval_secs.clamp(30, 600) as f32;
        let show = |v: f32| format!("{:.0} s", (v / 10.0).round() * 10.0);
        let id = Id("poll-interval", 0);
        let title = "Check batteries";
        if let Some(v) = ui.slider_row(&mut card, id, title, value, (30.0, 600.0), show) {
            new.poll_interval_secs = (v / 10.0).round() as u64 * 10;
        }
        if new != now {
            self.edit(move |config| config.general = new);
        }
        ui.end_card(card)
    }

    fn ring_settings_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let config = self.data.config.clone();
        let general = &config.general;
        let mut card = ui.card(Id("ring-settings", 0), x, y, w, "Actions Ring & Prompt Builder");
        let modes = RingTriggerMode::all();
        let now = general.ring_trigger_mode;
        let control = ui.label(&mut card, "Ring trigger", "", 176.0);
        let current = modes.iter().position(|m| *m == now);
        let names = || modes.iter().map(|m| m.label().to_owned()).collect();
        let id = Id("ring-trigger", 0);
        if let Some(i) = ui.select(id, control, now.label(), current, names) {
            let mode = modes[i];
            self.edit(move |c| c.general.ring_trigger_mode = mode);
        }
        let all_mice = general.actions_ring_all_mice;
        let sub = "Gaming mice get the Actions Ring page too.";
        if ui.toggle(&mut card, "Ring on all mice", sub, all_mice) {
            self.edit(move |c| c.general.actions_ring_all_mice = !all_mice);
        }
        let id = Id("prompt-builder", 0);
        let url = &general.prompt_builder_url;
        if let Some(typed) = ui.field_row(&mut card, id, "Prompt Builder", url, "https://") {
            match web_address(&typed) {
                Some(url) => self.edit(move |c| c.general.prompt_builder_url = url),
                None => self.notice("Enter a web address, for example https://example.com"),
            }
        }
        ui.note(&mut card, "The action Prompt Builder opens this web address.");
        ui.end_card(card)
    }

    fn assistant_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let now = self.data.config.general.ai_endpoint.clone();
        let mut new = now.clone();
        let mut card = ui.card(Id("assistant", 0), x, y, w, "AI Assistant & Custom Endpoint");
        let mut field = |id, title, value: &str, hint| {
            let typed = ui.field_row(&mut card, Id("assistant", id), title, value, hint);
            typed.map(|text| text.trim().to_owned())
        };
        // An empty address turns the feature off again.
        let address = |typed: &str| match typed {
            "" => Some(String::new()),
            typed => web_address(typed),
        };
        let mut wrong_address = false;
        if let Some(typed) = field(1, "Assistant page", &now.chat_url, "https://") {
            match address(&typed) {
                Some(url) => new.chat_url = url,
                None => wrong_address = true,
            }
        }
        let hint = "https://\u{2026}/chat/completions";
        if let Some(typed) = field(2, "API address", &now.api_url, hint) {
            match address(&typed) {
                Some(url) => new.api_url = url,
                None => wrong_address = true,
            }
        }
        if let Some(model) = field(3, "Model", &now.model, "Name of the model") {
            new.model = model;
        }
        if let Some(name) = field(4, "Key variable", &now.api_key_env, "AI_API_KEY") {
            if is_variable_name(&name) {
                new.api_key_env = name;
            } else {
                self.notice("Enter the name of an environment variable, not the key itself");
            }
        }
        if let Some(prompt) = field(5, "Instructions", &now.system_prompt, "Optional") {
            new.system_prompt = prompt;
        }
        if wrong_address {
            self.notice("Enter a web address, for example https://example.com");
        }
        let text = if now.api_url.is_empty() {
            "AI actions copy a finished prompt and open the assistant page. With an API address, \
             the answer comes back to the clipboard directly."
        } else {
            "AI actions send the text on the clipboard to the API address and copy the answer. \
             The key is read from the environment variable and never stored."
        };
        ui.note(&mut card, text);
        if new != now {
            self.edit(move |config| config.general.ai_endpoint = new);
        }
        ui.end_card(card)
    }

    fn flow_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let now = self.data.config.flow.clone();
        let mut new = now.clone();
        let mut card = ui.card(Id("flow", 0), x, y, w, "Flow");
        let sub = "Move the pointer to a second computer.";
        if ui.toggle(&mut card, "Use Flow", sub, now.enabled) {
            new.enabled = !now.enabled;
            if new.pairing_key.is_empty() {
                new.pairing_key = generate_pairing_key().unwrap_or_default();
            }
        }
        let mut field = |id, title, value: &str, hint| {
            let typed = ui.field_row(&mut card, Id("flow", id), title, value, hint);
            typed.map(|text| text.trim().to_owned())
        };
        if let Some(name) = field(1, "This computer", &now.device_name, "Name") {
            new.device_name = name;
        }
        let hint = "Name or address";
        if let Some(host) = field(2, "Other computer", &now.peer_host, hint) {
            new.peer_host = host;
        }
        if let Some(port) = field(3, "Port", &now.port.to_string(), "47820") {
            match port.parse::<u16>() {
                Ok(port) if port > 0 => new.port = port,
                _ => self.notice("The port must be a number from 1 to 65535"),
            }
        }
        if let Some(key) = field(4, "Shared key", &now.pairing_key, "12 characters or more") {
            new.pairing_key = key;
        }
        let row = card.row(36.0);
        let create = RectF::xywh(row.right - 130.0, row.top + 2.0, 130.0, 28.0);
        if ui.button(create, "Create new key", Style::Normal) {
            match generate_pairing_key() {
                Some(key) => new.pairing_key = key,
                None => self.notice("Windows could not create a key"),
            }
        }
        let control = ui.label(&mut card, "Other computer is on the", "", 150.0);
        let left = now.edge == FlowEdge::Left;
        if let Some(i) = ui.segmented(control, &[("Left", left), ("Right", !left)]) {
            new.edge = [FlowEdge::Left, FlowEdge::Right][i];
        }
        let slots = ["None", "Computer 1", "Computer 2", "Computer 3"];
        let current = now.linked_host_slot.map_or(0, |s| usize::from(s.min(2)) + 1);
        let control = ui.label(&mut card, "Easy-Switch channel", "", 150.0);
        let items = || slots.map(str::to_owned).to_vec();
        let id = Id("flow-slot", 0);
        if let Some(i) = ui.select(id, control, slots[current], Some(current), items) {
            new.linked_host_slot = i.checked_sub(1).map(|i| i as u8);
        }
        if ui.toggle(&mut card, "Share the clipboard", "", now.sync_clipboard) {
            new.sync_clipboard = !now.sync_clipboard;
        }
        let text = if now.enabled && !now.is_ready() {
            let needed = FlowConfig::MIN_PAIRING_KEY_LEN;
            &format!(
                "Flow starts once the other computer and a key of at least {needed} characters \
                 are entered."
            )
        } else {
            "Enter the same key on both computers. The Easy-Switch channel is the one under which \
             your devices know the other computer."
        };
        ui.note(&mut card, text);
        if new != now {
            self.edit(move |config| config.flow = new);
        }
        ui.end_card(card)
    }

    fn backup_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("backup", 0), x, y, w, "Settings file");
        ui.note(
            &mut card,
            "Holds every setting, including the shared key of Flow. Importing a file replaces \
             the current settings.",
        );
        let labels = ["Export", "Import", "Open", "Reload"];
        match ui.pills(&mut card, &labels.map(|label| (label, false))) {
            Some(0) => {
                let name = "LogiFeather.toml";
                self.pick_file(FileKind::SaveToml, name, FilePurpose::ExportConfig);
            }
            Some(1) => self.pick_file(FileKind::OpenToml, "", FilePurpose::ImportConfig),
            Some(2) => self.outbox.push(DeckEvent::OpenConfigFile),
            Some(_) => self.outbox.push(DeckEvent::ReloadConfig),
            None => {}
        }
        ui.end_card(card)
    }

    fn status_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("status", 0), x, y, w, "Status");
        let (private_mb, working_mb) = current_memory_stats_mb();
        let online = self.data.snapshots.iter().filter(|d| d.online).count();
        let lines = [
            ("Version", env!("CARGO_PKG_VERSION").to_owned()),
            (
                "Program in front",
                self.data.foreground_exe.clone().unwrap_or_default(),
            ),
            (
                "Active profile",
                self.data
                    .active_profile
                    .clone()
                    .unwrap_or_else(|| "None".to_owned()),
            ),
            (
                "Devices",
                format!("{online} of {} connected", self.data.snapshots.len()),
            ),
            (
                "Memory",
                format!("{private_mb:.1} MB private, {working_mb:.1} MB in use"),
            ),
        ];
        for (title, value) in &lines {
            let row = card.row(24.0);
            ui.text(row, title, F::Small, COLOR_TEXT_TERTIARY, Left);
            let value_area = RectF {
                left: row.left + 110.0,
                ..row
            };
            ui.text(value_area, value, F::Small, COLOR_TEXT_SECONDARY, Right);
        }
        let row = card.row(40.0);
        let quit = RectF::xywh(row.right - 130.0, row.top + 8.0, 130.0, 30.0);
        if ui.confirm_button(Id("quit", 0), quit, "Quit LogiFeather") {
            self.outbox.push(DeckEvent::Quit);
        }
        ui.end_card(card)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_variable_name, web_address};

    #[test]
    fn keys_are_not_taken_for_variable_names() {
        for name in ["", "AI_API_KEY", "_key2"] {
            assert!(is_variable_name(name), "{name}");
        }
        for name in ["sk-12345", "2FAST", "two words", "a=b"] {
            assert!(!is_variable_name(name), "{name}");
        }
    }

    #[test]
    fn only_web_addresses_are_accepted() {
        let address = |typed| web_address(typed);
        assert_eq!(address(" example.com/a "), Some("https://example.com/a".into()));
        assert_eq!(address("HTTP://localhost:80"), Some("http://localhost:80".into()));
        for typed in ["", "https://", "file://C:/a.exe", "two words"] {
            assert_eq!(address(typed), None, "{typed}");
        }
    }
}
