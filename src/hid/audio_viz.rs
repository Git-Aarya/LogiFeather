//! Loopback lives on the COM-initialized HID worker only while the effect is active.
use crate::types::{AudioVisualizerConfig, AudioVizMode, PerKeyColors};
use windows::Win32::{Media::Audio::*, System::Com::*};

pub(super) struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    bands: Bands,
    phase: f32,
}

#[derive(Default)]
struct Bands {
    low: f32,
    mid: f32,
    peaks: [f32; 3],
}

impl Bands {
    fn feed(&mut self, sample: f32) {
        // One-pole crossovers at approximately 180 Hz and 2 kHz at 48 kHz.
        self.low += 0.023 * (sample - self.low);
        self.mid += 0.23 * (sample - self.mid);
        for (peak, x) in
            self.peaks
                .iter_mut()
                .zip([self.low, self.mid - self.low, sample - self.mid])
        {
            *peak = peak.max(x.abs());
        }
    }
}

impl Loopback {
    pub fn start() -> windows::core::Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            // Ask the shared-mode engine to convert to stereo IEEE float. This keeps
            // channel count, sample width and alignment independent of the endpoint.
            let format = WAVEFORMATEX {
                wFormatTag: 3,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nAvgBytesPerSec: 384000,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                2_000_000,
                0,
                &format,
                None,
            )?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                bands: Bands::default(),
                phase: 0.0,
            })
        }
    }
    pub fn sample(&mut self) -> windows::core::Result<()> {
        self.bands.peaks = self.bands.peaks.map(|x| x * 0.72);
        unsafe {
            // Bound the drain even if new packets arrive while we process a backlog.
            for _ in 0..64 {
                if self.capture.GetNextPacketSize()? == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let (mut count, mut flags) = (0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                    // The borrowed packet is valid only until ReleaseBuffer.
                    let bytes = std::slice::from_raw_parts(data.cast_const(), count as usize * 8);
                    for frame in bytes.chunks_exact(8) {
                        let left = f32::from_le_bytes(frame[..4].try_into().unwrap());
                        let right = f32::from_le_bytes(frame[4..].try_into().unwrap());
                        self.bands.feed((left + right) * 0.5);
                    }
                } else {
                    self.bands.low = 0.;
                    self.bands.mid = 0.;
                }
                self.capture.ReleaseBuffer(count)?;
            }
        }
        self.phase = (self.phase + 0.045).fract();
        Ok(())
    }
    pub fn frame(&self, cfg: &AudioVisualizerConfig, keys: &[u8]) -> ([u8; 3], PerKeyColors) {
        render(self.bands.peaks, self.phase, cfg, keys)
    }
}
fn render(
    peaks: [f32; 3],
    phase: f32,
    cfg: &AudioVisualizerConfig,
    keys: &[u8],
) -> ([u8; 3], PerKeyColors) {
    let levels = peaks.map(|p| (p * cfg.sensitivity.clamp(10, 200) as f32 / 50.).min(1.));
    let peak = levels.into_iter().fold(0., f32::max);
    let color = |x: f32, y: f32, solid: bool| {
        let band = levels[((x * 3.) as usize).min(2)];
        let (level, mix) = match cfg.mode {
            AudioVizMode::BassPulse => (levels[0], levels[0]),
            AudioVizMode::SpectrumWave => (
                if solid { peak } else { band },
                ((x + phase).fract() * 2. - 1.).abs(),
            ),
            AudioVizMode::ReactiveBars if solid => (peak, peak),
            AudioVizMode::ReactiveBars => (if band > y { band } else { 0. }, y),
        };
        std::array::from_fn(|i| {
            ((cfg.primary_rgb[i] as f32 * (1. - mix) + cfg.secondary_rgb[i] as f32 * mix) * level)
                .round() as u8
        })
    };
    let mut colors = PerKeyColors::default();
    for &k in keys {
        let (x, y) = position(k);
        colors.insert(k, color(x, y, false));
    }
    (color(0., 0., true), colors)
}
fn position(k: u8) -> (f32, f32) {
    for (row, letters) in [b"ZXCVBNM".as_slice(), b"ASDFGHJKL", b"QWERTYUIOP"]
        .iter()
        .enumerate()
    {
        if let Some(col) = letters.iter().position(|c| *c - b'A' + 4 == k) {
            return (col as f32 / 10., (row + 1) as f32 / 6.);
        }
    }
    match k {
        30..=39 => ((k - 30) as f32 / 10., 0.7),
        58..=69 => ((k - 58) as f32 / 12., 0.88),
        _ => (f32::from(k % 12) / 12., 0.),
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_modes_respond_to_levels() {
        let mut cfg = AudioVisualizerConfig {
            primary_rgb: [255, 0, 0],
            secondary_rgb: [0, 0, 255],
            sensitivity: 50,
            ..Default::default()
        };
        for &mode in AudioVizMode::all() {
            cfg.mode = mode;
            let keys = [4, 12, 29, 58];
            let (base, colors) = render([0.; 3], 0., &cfg, &keys);
            assert_eq!(base, [0; 3]);
            assert!(colors.values().all(|c| *c == [0; 3]));
            let (bright, colors) = render([1., 0., 0.], 0., &cfg, &keys);
            assert_ne!(bright, [0; 3]);
            assert_eq!(colors.len(), keys.len());
            if mode == AudioVizMode::BassPulse {
                assert!(colors.values().all(|c| *c == bright));
            } else {
                assert_ne!(colors[&4], colors[&12]);
            }
        }
    }
    #[test]
    fn crossovers_separate_bass_and_treble() {
        let mut bass = Bands::default();
        let mut high = Bands::default();
        for i in 0..4800 {
            let t = std::f32::consts::TAU * i as f32 / 48000.;
            bass.feed((t * 60.).sin());
            high.feed((t * 9000.).sin());
        }
        assert!(bass.peaks[0] > bass.peaks[2] * 5.);
        assert!(high.peaks[2] > high.peaks[0] * 5.);
    }
}
