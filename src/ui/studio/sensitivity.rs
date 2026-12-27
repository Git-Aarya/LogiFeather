//! Pointer speed, scrolling, power mode and Easy-Switch.

use super::assignments::adjustment_menu;
use super::*;
use crate::hid::features::mouse::power_rate;
use crate::types::{
    DpiProfile, DpiStage, DpiState, PowerPerformanceMode, ReportRateState, SensorSettings,
    ThumbwheelMode, WheelMode, MAX_DPI_STAGES,
};

/// HID++ feature that can set the two axes apart.
const EXTENDED_DPI: u16 = 0x2202;

/// Logarithmic ruler: every doubling of the speed takes the same distance.
struct Ruler {
    left: f32,
    width: f32,
    min: f32,
    max: f32,
    step: f32,
}

impl Ruler {
    fn new(dpi: &DpiState, line: RectF) -> Self {
        let min = f32::from(dpi.min_dpi.max(1));
        Self {
            left: line.left,
            width: line.width(),
            min,
            max: f32::from(dpi.max_dpi).max(min + 1.0),
            step: f32::from(dpi.step_dpi.max(1)),
        }
    }
    fn x(&self, dpi: u16) -> f32 {
        let dpi = f32::from(dpi).clamp(self.min, self.max);
        self.left + self.width * (dpi / self.min).ln() / (self.max / self.min).ln()
    }
    fn dpi(&self, x: f32) -> u16 {
        let t = ((x - self.left) / self.width).clamp(0.0, 1.0);
        self.snap(self.min * (self.max / self.min).powf(t))
    }
    fn snap(&self, dpi: f32) -> u16 {
        let steps = ((dpi - self.min) / self.step).round();
        (self.min + steps * self.step).clamp(self.min, self.max) as u16
    }
}

impl Studio {
    pub(super) fn sensitivity_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let mut y = self.device_notice(ui, device, (x, y, w));
        if let Some(dpi) = &device.dpi {
            y = self.dpi_card(ui, device, dpi, (x, y, w));
        }
        let mut columns = Columns::new((x, y, w));
        if device.smartshift.is_some() || device.hires_scroll.is_some() || device.is_mouse() {
            columns.place(|at| self.wheel_card(ui, device, at));
        }
        if device.report_rate.is_some() || device.sensor.is_some() {
            columns.place(|at| self.sensor_card(ui, device, at));
        }
        if let Some(rate) = power_mode_rates(device) {
            columns.place(|at| self.power_card(ui, device, rate, at));
        }
        if device.thumbwheel.is_some() {
            columns.place(|at| self.thumbwheel_card(ui, device, at));
        }
        if device.host_switch.is_some() {
            columns.place(|at| self.hosts_card(ui, device, at));
        }
        if device.keyboard_features.is_some() {
            columns.place(|at| self.keyboard_card(ui, device, at));
        }
        if device.supports_lighting() {
            columns.place(|at| self.inactivity_card(ui, device, at));
        }
        columns.place(|at| device_card(ui, device, at));
        columns.bottom()
    }

    fn dpi_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        dpi: &DpiState,
        (x, y, w): At,
    ) -> f32 {
        let mut profile = device
            .dpi_profile
            .clone()
            .or_else(|| self.saved(&device.id).effective_dpi_profile())
            .filter(|p| !p.stages.is_empty())
            .unwrap_or_else(|| match dpi.presets.as_slice() {
                [] => DpiProfile::from_presets(&[dpi.current_dpi], None),
                presets => DpiProfile::from_presets(presets, Some(dpi.current_dpi)),
            });
        profile.normalize();
        let before = profile.clone();

        let mut card = ui.card(Id("dpi", 0), x, y, w, "Pointer speed");
        let row = card.row(82.0);
        let line = RectF::xywh(row.left + 14.0, row.top + 42.0, row.width() - 28.0, 4.0);
        let ruler = Ruler::new(dpi, line);
        let mut shown = dpi.current_dpi;
        draw_ruler(ui, &ruler, dpi, line);
        for (i, stage) in profile.stages.iter_mut().enumerate() {
            let home = ruler.x(stage.dpi_x);
            let grab = RectF::xywh(home - 13.0, line.top - 14.0, 26.0, 32.0);
            let drag = ui.drag(Id("dpi-stage", i), grab);
            let mut at = home;
            if let Some(drag) = drag {
                // A press without movement only selects the stage.
                if drag.dx.abs() >= 2.0 {
                    let value = ruler.dpi(home + drag.dx);
                    at = ruler.x(value);
                    shown = value;
                    if drag.done {
                        stage.dpi_x = value;
                    }
                }
                if drag.done {
                    profile.active_stage = i;
                }
            }
            let color = Rgba::from_rgb(stage.color_rgb, 255);
            let cy = line.center().1;
            if i == before.active_stage {
                ui.cv.fill_circle(at, cy, 15.0, color.with_alpha(70));
            }
            ui.cv.fill_circle(at, cy, 10.5, COLOR_TEXT_PRIMARY);
            ui.cv.fill_circle(at, cy, 9.0, color);
            let number = RectF::xywh(at - 10.0, cy - 10.0, 20.0, 20.0);
            let text = (i + 1).to_string();
            ui.text(number, &text, F::Mono, COLOR_TEXT_PRIMARY, Center);
        }
        let headline = RectF::new(card.x, y + 8.0, card.right(), y + 44.0);
        ui.text(headline, &shown.to_string(), F::Big, COLOR_TEXT_PRIMARY, Right);

        let row = card.row(58.0);
        let cell_w = (row.width() - 4.0 * 8.0) / 5.0;
        let count = profile.stages.len();
        for i in 0..=count.min(MAX_DPI_STAGES - 1) {
            let left = row.left + i as f32 * (cell_w + 8.0);
            let cell = RectF::xywh(left, row.top, cell_w, 48.0);
            if i < count {
                if stage_cell(ui, cell, &profile, i) {
                    profile.active_stage = i;
                }
            } else if ui.button(cell, "Add stage", Style::Normal) {
                let last = profile.stages[count - 1].dpi_x;
                profile.stages.push(DpiStage {
                    dpi_x: ruler.snap(f32::from(last) * 2.0),
                    dpi_y: None,
                    color_rgb: STAGE_COLORS[count],
                });
                profile.active_stage = count;
            }
        }
        stage_editor(ui, &mut card, &mut profile, &ruler);

        let extended = |(feature, _): &(u16, u8)| *feature == EXTENDED_DPI;
        if device.supported_features.iter().any(extended) {
            let stage = &mut profile.stages[before.active_stage];
            let split = stage.dpi_y.is_some();
            let sub = "Sets the vertical speed of this stage on its own.";
            if ui.toggle(&mut card, "Separate vertical speed", sub, split) {
                stage.dpi_y = (!split).then_some(stage.dpi_x);
            }
            if let Some(dpi_y) = before.stages[before.active_stage].dpi_y {
                let show = |t: f32| ruler.dpi(ruler.left + t * ruler.width).to_string();
                let t = (ruler.x(dpi_y) - ruler.left) / ruler.width;
                let id = Id("dpi-y", 0);
                if let Some(t) = ui.slider_row(&mut card, id, "Vertical", t, (0.0, 1.0), show) {
                    stage.dpi_y = Some(ruler.dpi(ruler.left + t * ruler.width));
                }
            }
        }
        if profile != before {
            profile.normalize();
            let command = HardwareCommand::SetDpiProfile {
                device_id: device.id.clone(),
                profile,
            };
            self.save(&device.id, command);
        }
        ui.end_card(card)
    }

    fn sensor_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("sensor", 0), x, y, w, "Sensor");
        if let Some(rate) = &device.report_rate {
            ui.note(&mut card, "Report rate in hertz");
            let mut rates = rate.supported_hz.clone();
            rates.sort_unstable();
            let labels: Vec<_> = rates.iter().map(u16::to_string).collect();
            let options: Vec<_> = labels
                .iter()
                .zip(&rates)
                .map(|(label, hz)| (label.as_str(), *hz == rate.current_hz))
                .collect();
            if let Some(i) = ui.pills(&mut card, &options) {
                let command = HardwareCommand::SetReportRate {
                    device_id: device.id.clone(),
                    hz: rates[i],
                };
                self.save(&device.id, command);
            }
        }
        let sensor = device.sensor.clone().unwrap_or_default();
        let mut wanted = sensor.clone();
        if let Some(on) = sensor.angle_snapping {
            let sub = "Straightens nearly straight movements.";
            if ui.toggle(&mut card, "Angle snapping", sub, on) {
                wanted.angle_snapping = Some(!on);
            }
        }
        if let Some(level) = sensor.lift_off_mm {
            let control = ui.label(&mut card, "Lift-off distance", "", 190.0);
            let options = [("Low", level == 1), ("Medium", level == 2), ("High", level == 3)];
            if let Some(i) = ui.segmented(control, &options) {
                wanted.lift_off_mm = Some(i as u8 + 1);
            }
        }
        self.save_sensor(device, &sensor, wanted);
        ui.end_card(card)
    }

    fn save_sensor(&mut self, device: &DeviceSnapshot, now: &SensorSettings, new: SensorSettings) {
        if *now != new {
            let command = HardwareCommand::SetSensorSettings {
                device_id: device.id.clone(),
                settings: new,
            };
            self.save(&device.id, command);
        }
    }

    fn wheel_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("wheel", 0), x, y, w, "Scroll wheel");
        if let Some(wheel) = &device.smartshift {
            let (mut mode, mut auto, mut force) =
                (wheel.wheel_mode, wheel.auto_disengage, wheel.threshold);
            let control = ui.label(&mut card, "Wheel mode", "", 190.0);
            let options = [WheelMode::Ratchet, WheelMode::FreeSpin];
            let labels = options.map(|m| (m.label(), m == mode));
            if let Some(i) = ui.segmented(control, &labels) {
                mode = options[i];
            }
            let sub = "Spins freely when you scroll fast.";
            if ui.toggle(&mut card, "SmartShift", sub, auto) {
                auto = !auto;
            }
            if wheel.auto_disengage {
                let id = Id("smartshift", 0);
                let show = |v: f32| format!("{}%", (v * 2.0).round());
                let value = f32::from(force.clamp(1, 50));
                if let Some(v) =
                    ui.slider_row(&mut card, id, "Effort needed", value, (1.0, 50.0), show)
                {
                    force = v.round() as u8;
                }
            }
            if (mode, auto, force) != (wheel.wheel_mode, wheel.auto_disengage, wheel.threshold) {
                let command = HardwareCommand::SetSmartShift {
                    device_id: device.id.clone(),
                    mode,
                    auto_disengage: auto,
                    threshold: force,
                };
                self.save(&device.id, command);
            }
        }
        if let Some(scroll) = &device.hires_scroll {
            let (mut fine, mut natural) = (scroll.hires_enabled, scroll.inverted);
            if ui.toggle(&mut card, "Smooth scrolling", "Reports finer wheel steps.", fine) {
                fine = !fine;
            }
            let sub = "Content follows the finger.";
            if ui.toggle(&mut card, "Natural scrolling", sub, natural) {
                natural = !natural;
            }
            if (fine, natural) != (scroll.hires_enabled, scroll.inverted) {
                let command = HardwareCommand::SetHiResScroll {
                    device_id: device.id.clone(),
                    hires_enabled: fine,
                    inverted: natural,
                };
                self.save(&device.id, command);
            }
        }
        if device.is_mouse() {
            let speed = self.saved(&device.id).scroll_speed_multiplier.unwrap_or(1);
            let id = Id("scroll-speed", 0);
            if let Some(speed) = factor_row(ui, &mut card, id, "Scroll speed", speed) {
                self.edit_device(&device.id, move |d| d.scroll_speed_multiplier = Some(speed));
            }
            let mice = self.data.snapshots.iter().filter(|d| d.online && d.is_mouse());
            if mice.count() > 1 {
                let text = "Scroll speed only works while a single mouse is connected, because \
                            Windows does not tell them apart.";
                ui.note(&mut card, text);
            }
        }
        ui.end_card(card)
    }

    fn thumbwheel_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("thumbwheel", 0), x, y, w, "Thumbwheel");
        let saved = self.saved(&device.id);
        let mode = saved.thumbwheel_mode.unwrap_or_default();
        let modes = ThumbwheelMode::all();
        let chosen = ui.select_row(
            &mut card,
            Id("thumbwheel-mode", 0),
            ("Function", ""),
            mode.label(),
            modes.iter().position(|m| *m == mode),
            || modes.iter().map(|m| m.label().to_owned()).collect(),
        );
        if let Some(i) = chosen {
            let mode = modes[i];
            self.edit_device(&device.id, move |d| d.thumbwheel_mode = Some(mode));
        }
        if mode == ThumbwheelMode::Custom {
            ui.note(&mut card, "Set the action of each direction under Assignments.");
        }
        if mode == ThumbwheelMode::CustomAdjustment {
            let config = self.data.config.clone();
            let id = Id("thumbwheel-adjustment", 0);
            let now = saved.thumbwheel_adjustment_id.as_deref();
            if let Some(chosen) = adjustment_menu(ui, &mut card, id, &config, now) {
                self.edit_device(&device.id, |d| d.thumbwheel_adjustment_id = Some(chosen));
            }
        }
        // Plain scrolling keeps the speed that the wheel reports.
        if !matches!(mode, ThumbwheelMode::HorizontalScroll) {
            let value = saved.thumbwheel_sensitivity.unwrap_or(1);
            let id = Id("thumbwheel-sensitivity", 0);
            if let Some(value) = factor_row(ui, &mut card, id, "Sensitivity", value) {
                self.edit_device(&device.id, move |d| d.thumbwheel_sensitivity = Some(value));
            }
        }
        if let Some(wheel) = &device.thumbwheel {
            if ui.toggle(&mut card, "Reverse direction", "", wheel.inverted) {
                let command = HardwareCommand::SetThumbwheel {
                    device_id: device.id.clone(),
                    inverted: !wheel.inverted,
                    diverted: wheel.diverted,
                };
                self.save(&device.id, command);
            }
        }
        ui.end_card(card)
    }

    fn power_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        rate: &ReportRateState,
        (x, y, w): At,
    ) -> f32 {
        use PowerPerformanceMode::*;
        let mut card = ui.card(Id("power", 0), x, y, w, "Power Mode");
        let modes = [Performance, Endurance];
        let hz = modes.map(|mode| power_rate(mode, &rate.supported_hz));
        let row = card.row(34.0);
        let options = [0, 1].map(|i| (modes[i].label(), hz[i] == Some(rate.current_hz)));
        if let Some(i) = ui.segmented(row, &options) {
            let command = HardwareCommand::SetPowerMode {
                device_id: device.id.clone(),
                mode: modes[i],
            };
            self.save(&device.id, command);
        }
        card.y += 8.0;
        let text = format!(
            "HI reports {} times a second. LO reports {} times to make the battery last longer.",
            hz[0].unwrap_or_default(),
            hz[1].unwrap_or_default()
        );
        ui.note(&mut card, &text);
        ui.end_card(card)
    }

    pub(super) fn hosts_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("hosts", 0), x, y, w, "Easy-Switch");
        if let Some(hosts) = &device.host_switch {
            for i in 0..hosts.num_hosts {
                let known = hosts.host_names.get(usize::from(i));
                let name = known.filter(|n| !n.is_empty());
                let fallback = format!("Computer {}", i + 1);
                let title = format!("{}   {}", i + 1, name.unwrap_or(&fallback));
                let control = ui.label(&mut card, &title, "", 92.0);
                if i == hosts.current_host {
                    ui.text(control, "This PC", F::Small, COLOR_SUCCESS, Right);
                } else if ui.button(control, "Switch", Style::Normal) {
                    self.outbox
                        .push(DeckEvent::Hardware(HardwareCommand::SwitchHost {
                            device_id: Some(device.id.clone()),
                            host_index: i,
                        }));
                }
            }
        }
        let linked = self.saved(&device.id).linked_easy_switch;
        let sub = "Linked devices change computers together.";
        if ui.toggle(&mut card, "Link with other devices", sub, linked) {
            self.edit_device(&device.id, move |d| d.linked_easy_switch = !linked);
        }
        ui.end_card(card)
    }
}

/// Slider from 1 to 10 for values that multiply what the wheel reports.
fn factor_row(ui: &mut Ui, card: &mut Card, id: Id, title: &str, value: u8) -> Option<u8> {
    let show = |v: f32| format!("{v:.0}\u{D7}");
    let value = f32::from(value.clamp(1, 10));
    let chosen = ui.slider_row(card, id, title, value, (1.0, 10.0), show)?;
    Some(chosen.round() as u8)
}

/// The report rates of a wireless gaming mouse that can trade some of them for battery life.
fn power_mode_rates(device: &DeviceSnapshot) -> Option<&ReportRateState> {
    let rate = device.report_rate.as_ref()?;
    let [high, low] = [
        PowerPerformanceMode::Performance,
        PowerPerformanceMode::Endurance,
    ]
    .map(|mode| power_rate(mode, &rate.supported_hz));
    let useful = low.is_some() && high > low;
    (device.battery.is_some() && !device.is_mx_series() && useful).then_some(rate)
}

fn draw_ruler(ui: &mut Ui, ruler: &Ruler, dpi: &DpiState, line: RectF) {
    ui.cv.fill_rounded_rect(line, 2.0, COLOR_SURFACE_HOVER);
    let between = [400, 800, 1600, 3200, 6400, 12_800, 25_600];
    let ticks = between
        .into_iter()
        .filter(|tick| {
            let x = ruler.x(*tick);
            *tick > dpi.min_dpi
                && *tick < dpi.max_dpi
                && x - line.left > 40.0
                && line.right - x > 44.0
        })
        .chain([dpi.min_dpi, dpi.max_dpi]);
    for tick in ticks {
        let x = ruler.x(tick);
        ui.cv
            .draw_line(x, line.bottom + 9.0, x, line.bottom + 14.0, 1.0, COLOR_BORDER);
        let label = RectF::xywh(x - 26.0, line.bottom + 15.0, 52.0, 16.0);
        ui.text(label, &tick.to_string(), F::Mono, COLOR_TEXT_TERTIARY, Center);
    }
}

fn stage_cell(ui: &mut Ui, cell: RectF, profile: &DpiProfile, i: usize) -> bool {
    let clicked = ui.clicked(cell);
    let active = i == profile.active_stage;
    let fill = if ui.hovered(cell) {
        COLOR_SURFACE_HOVER
    } else {
        COLOR_SURFACE_RAISED
    };
    ui.cv.fill_rounded_rect(cell, 10.0, fill);
    let border = if active { COLOR_ACCENT } else { COLOR_BORDER };
    ui.cv.stroke_rounded_rect(cell, 10.0, 1.2, border);
    let stage = &profile.stages[i];
    let color = Rgba::from_rgb(stage.color_rgb, 255);
    ui.cv
        .fill_circle(cell.left + 15.0, cell.center().1, 5.0, color);
    let text = RectF::new(cell.left + 28.0, cell.top + 5.0, cell.right - 6.0, cell.top + 27.0);
    ui.text(text, &stage.dpi_x.to_string(), F::Heading, COLOR_TEXT_PRIMARY, Left);
    let roles = match (i == profile.default_stage, Some(i) == profile.shift_stage) {
        (true, true) => "Default, shift",
        (true, false) => "Default",
        (false, true) => "Shift",
        (false, false) => "",
    };
    let sub = RectF::new(text.left, cell.top + 25.0, text.right, cell.bottom - 5.0);
    let label = if roles.is_empty() {
        format!("Stage {}", i + 1)
    } else {
        roles.to_owned()
    };
    ui.text(sub, &label, F::Small, COLOR_TEXT_TERTIARY, Left);
    clicked
}

/// Controls for the active stage.
fn stage_editor(
    ui: &mut Ui,
    card: &mut Card,
    profile: &mut DpiProfile,
    ruler: &Ruler,
) {
    let active = profile.active_stage;
    let row = card.row(38.0);
    let mut x = row.left;
    let mut place = |w: f32, gap: f32| {
        let rect = RectF::xywh(x, row.top + 2.0, w, 30.0);
        x += w + gap;
        rect
    };
    let stage = &mut profile.stages[active];
    let now = f32::from(stage.dpi_x);
    if ui.button(place(44.0, 4.0), "\u{2212}50", Style::Normal) {
        stage.dpi_x = ruler.snap(now - 50.0);
    }
    let text = stage.dpi_x.to_string();
    if let Some(typed) = ui.field(Id("dpi-value", active), place(66.0, 4.0), &text, "DPI") {
        if let Ok(dpi) = typed.trim().parse::<f32>() {
            stage.dpi_x = ruler.snap(dpi);
        }
    }
    if ui.button(place(44.0, 14.0), "+50", Style::Normal) {
        stage.dpi_x = ruler.snap(now + 50.0);
    }
    for (_, rgb) in RGB_SWATCH_PRESETS {
        let area = place(24.0, 0.0);
        if ui.clicked(area) {
            stage.color_rgb = *rgb;
        }
        let (cx, cy) = area.center();
        if stage.color_rgb == *rgb {
            ui.cv.stroke_circle(cx, cy, 10.5, 1.5, COLOR_TEXT_PRIMARY);
        }
        ui.cv.fill_circle(cx, cy, 7.5, Rgba::from_rgb(*rgb, 255));
    }
    place(0.0, 14.0);
    let default = profile.default_stage == active;
    if ui.pill(place(74.0, 6.0), "Default", default) {
        profile.default_stage = active;
    }
    let shift = profile.shift_stage == Some(active);
    if ui.pill(place(82.0, 6.0), "DPI shift", shift) {
        profile.shift_stage = (!shift).then_some(active);
    }
    let remove = RectF::xywh(row.right - 32.0, row.top + 2.0, 32.0, 30.0);
    if profile.stages.len() > 1 && ui.icon_button(remove, icon::DELETE, Style::Quiet) {
        profile.stages.remove(active);
        let moved = |stage: usize| stage - usize::from(stage > active);
        profile.active_stage = active.min(profile.stages.len() - 1);
        profile.default_stage = moved(profile.default_stage);
        profile.shift_stage = profile.shift_stage.filter(|s| *s != active).map(moved);
    }
}

pub(super) fn device_card(ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
    let mut card = ui.card(Id("device", 0), x, y, w, "Device");
    let mut line = |title: &str, value: &str| {
        let row = card.row(24.0);
        ui.text(row, title, F::Small, COLOR_TEXT_TERTIARY, Left);
        let value_area = RectF {
            left: row.left + 90.0,
            ..row
        };
        ui.text(value_area, value, F::Small, COLOR_TEXT_SECONDARY, Right);
    };
    if let Some(battery) = &device.battery {
        let volts = battery.millivolts.map_or(String::new(), |mv| {
            format!(", {:.2} V", f32::from(mv) / 1000.0)
        });
        let state = battery.charging.status_label();
        line("Battery", &format!("{}%, {state}{volts}", battery.percentage));
    }
    line("Connection", device.transport.badge_label());
    if let Some(version) = &device.firmware_version {
        line("Firmware", version);
    }
    line("Type", device.kind.label());
    ui.end_card(card)
}
