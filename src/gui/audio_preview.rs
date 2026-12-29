use super::terminal;
use crate::config;
use egui::{self, vec2, Align, Layout, Sense, Stroke, Ui};
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::{
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

// Supply a bounded, seekable media source. In particular, Ogg seeking needs
// the end of the physical bitstream to find the desired page.
fn decoder(bytes: &Arc<[u8]>) -> Result<Decoder<Cursor<Arc<[u8]>>>, String> {
    Decoder::builder()
        .with_data(Cursor::new(bytes.clone()))
        .with_byte_len(bytes.len() as u64)
        .with_seekable(true)
        .build()
        .map_err(|e| e.to_string())
}
pub struct Clip {
    bytes: Arc<[u8]>,
    peaks: Vec<u16>,
    duration: f32,
    rate: u32,
    channels: u16,
}
impl Clip {
    // Count samples on a worker for exact timing even if container metadata is missing.
    // Store only the compressed file and a bounded envelope for the seek control.
    pub fn decode(data: Vec<u8>, cancel: &AtomicBool) -> Result<Self, String> {
        let bytes: Arc<[u8]> = data.into();
        let mut decoder = decoder(&bytes)?;
        let (rate, channels) = (decoder.sample_rate(), decoder.channels());
        if rate == 0 || channels == 0 {
            return Err("Invalid audio format".into());
        }
        let mut window = 64 * channels as usize;
        let mut total = 0u64;
        let mut peaks = Vec::new();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Selection changed".into());
            }
            let mut count = 0;
            let mut level = 0;
            for sample in decoder.by_ref().take(window) {
                level = u16::max(level, (sample.abs() * 32768.) as u16);
                count += 1;
            }
            if count == 0 {
                break;
            }
            peaks.push(level);
            total += count;
            if peaks.len() == 16384 {
                for i in 0..8192 {
                    peaks[i] = peaks[2 * i].max(peaks[2 * i + 1]);
                }
                peaks.truncate(8192);
                window *= 2;
            }
        }
        if peaks.is_empty() {
            return Err("No samples".into());
        }
        Ok(Self {
            bytes,
            peaks,
            duration: total as f32 / rate as f32 / channels as f32,
            rate,
            channels,
        })
    }
    fn format(&self) -> &'static str {
        if self.bytes.starts_with(b"OggS") {
            "OGG"
        } else if self.bytes.starts_with(b"RIFF") {
            "WAV"
        } else {
            "MP3"
        }
    }
}
fn stamp(time: f32) -> String {
    let tenths = (time * 10.).floor() as u64;
    format!("{}:{:02}.{}", tenths / 600, (tenths / 10) % 60, tenths % 10)
}
pub struct Player {
    sink: Option<Sink>,
    out: Option<OutputStream>,
    base: f32,
    volume: u32,
    looping: bool,
    failed: bool,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            sink: None,
            out: None,
            base: 0.,
            volume: config::get_config_u64("preview_volume")
                .unwrap_or(30)
                .min(100) as u32,
            looping: config::get_config_bool("loop_audio").unwrap_or(false),
            failed: false,
        }
    }
}
impl Player {
    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.base = 0.;
        self.failed = false;
    }
    pub fn close(&mut self) {
        self.stop();
        self.out = None;
    }
    fn playing(&self) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty())
    }
    fn position(&self) -> f32 {
        self.base + self.sink.as_ref().map_or(0., |s| s.get_pos().as_secs_f32())
    }
    fn play(&mut self, clip: &Clip) -> Result<(), String> {
        if let Some(sink) = &self.sink {
            if !sink.empty() {
                sink.play();
                return Ok(());
            }
        }
        if self.base >= clip.duration {
            self.base = 0.;
        }
        let mut audio = decoder(&clip.bytes)?;
        if self.base > 0. {
            audio
                .try_seek(Duration::from_secs_f32(self.base))
                .map_err(|e| e.to_string())?;
        }
        if self.out.is_none() {
            self.out = Some(OutputStreamBuilder::open_default_stream().map_err(|e| e.to_string())?);
        }
        let sink = Sink::connect_new(self.out.as_ref().unwrap().mixer());
        sink.set_volume(self.volume as f32 / 100.);
        sink.append(audio);
        self.sink = Some(sink);
        Ok(())
    }
    fn toggle(&mut self, clip: &Clip) {
        if self.playing() {
            if let Some(s) = &self.sink {
                s.pause();
            }
        } else if let Err(e) = self.play(clip) {
            self.close();
            self.failed = true;
            log_warn!("Audio preview: {e}");
        } else {
            self.failed = false;
        }
    }
    fn seek(&mut self, clip: &Clip, pos: f32) {
        let resume = self.playing();
        self.stop();
        self.base = pos.clamp(0., clip.duration);
        if resume && self.base < clip.duration {
            self.toggle(clip);
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, clip: &Clip, trigger: bool, tr: &impl Fn(&str) -> String) {
        if self.sink.as_ref().is_some_and(|s| s.empty()) {
            self.sink = None;
            self.base = clip.duration;
            if self.looping && !trigger {
                self.toggle(clip);
            }
        }
        let soft = terminal::muted(ui);
        let mint = terminal::accent(ui);
        let edge = terminal::edge(ui.ctx());
        let compact = ui.available_height() < 224.;
        if !compact {
            ui.colored_label(
                soft,
                format!(
                    "{}  //  {} Hz  //  {} CH",
                    clip.format(),
                    clip.rate,
                    clip.channels
                ),
            );
        }
        let now = self.position().min(clip.duration);
        let h = (ui.available_height() - 142.).clamp(28., 124.);
        let (box_rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
        let area = box_rect.shrink(7.);
        let paint = ui.painter();
        paint.rect_filled(box_rect, 0., ui.visuals().extreme_bg_color);
        paint.rect_stroke(
            box_rect,
            0.,
            Stroke::new(1.0_f32, edge),
            egui::StrokeKind::Inside,
        );
        let cursor = area.left() + area.width() * now / clip.duration;
        let bars = (area.width() / 4.).max(1.) as usize;
        let scale = clip.peaks.iter().copied().max().unwrap_or(0).max(128) as f32;
        for i in 0..bars {
            let a = i * clip.peaks.len() / bars;
            let b = ((i + 1) * clip.peaks.len() / bars).max(a + 1);
            let peak = clip.peaks[a..b].iter().copied().max().unwrap_or(0) as f32 / scale;
            let amp = (peak.sqrt() * area.height() * 0.46).max(1.);
            let x = area.left() + area.width() * (i as f32 + 0.5) / bars as f32;
            let color = if x <= cursor { mint } else { soft };
            paint.vline(
                x,
                area.center().y - amp..=area.center().y + amp,
                Stroke::new(2.0_f32, color),
            );
        }
        paint.vline(cursor, area.y_range(), Stroke::new(1.5_f32, mint));
        if let Some(pos) = response.interact_pointer_pos() {
            let x = pos.x.clamp(area.left(), area.right());
            paint.vline(x, area.y_range(), Stroke::new(1.0_f32, soft));
            if response.clicked() || response.drag_stopped() {
                self.seek(clip, (x - area.left()) / area.width() * clip.duration);
            }
        }
        response.on_hover_text(tr("preview-seek"));
        ui.horizontal(|ui| {
            ui.colored_label(mint, stamp(now));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.colored_label(soft, stamp(clip.duration));
            });
        });
        ui.horizontal(|ui| {
            let state = if self.playing() {
                "preview-pause"
            } else {
                "preview-play"
            };
            if terminal::button(ui, &tr(state), true)
                .on_hover_text(super::shortcuts::label("play"))
                .clicked()
                || trigger
            {
                self.toggle(clip);
            }
            if ui.checkbox(&mut self.looping, "Loop").changed() {
                config::set_config_value("loop_audio", self.looping.into());
            }
            if ui.button(tr("preview-stop")).clicked() {
                self.stop();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("preview-volume"));
            ui.spacing_mut().slider_width = (ui.available_width() - 65.).max(65.);
            if ui
                .add(egui::Slider::new(&mut self.volume, 0..=100).show_value(false))
                .changed()
            {
                if let Some(s) = &self.sink {
                    s.set_volume(self.volume as f32 / 100.);
                }
                config::set_config_value("preview_volume", self.volume.into());
            }
            ui.colored_label(mint, format!("{:3}%", self.volume));
        });
        if self.failed {
            ui.colored_label(egui::Color32::LIGHT_RED, tr("preview-device-error"));
        }
        if self.playing() {
            ui.ctx().request_repaint_after(Duration::from_millis(32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wave_duration_and_levels() {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&16036u32.to_le_bytes());
        bytes.extend_from_slice(
            b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data",
        );
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.resize(16044, 0);
        bytes[45] = 64;
        let audio = Clip::decode(bytes, &AtomicBool::new(false)).unwrap();
        let mut seekable = decoder(&audio.bytes).unwrap();
        seekable.try_seek(Duration::from_millis(555)).unwrap();
        assert!(seekable.next().is_some());
        assert_eq!(audio.duration, 1.);
        assert_eq!(audio.format(), "WAV");
        assert!(audio.peaks[0] > 10000);
        assert_eq!(audio.peaks[1], 0);
    }
    #[test]
    fn rejects_invalid_data() {
        assert!(Clip::decode(b"OggSbad".to_vec(), &AtomicBool::new(false)).is_err());
    }
}
