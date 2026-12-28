//! Microphone and loudspeaker.

use crate::ear::RATE;
use crate::voice::Queue;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::Arc;

/// Calls `take` with sound in the rate of the microphone, one channel. The stream ends when the result is dropped.
pub fn microphone(take: impl FnMut(Vec<f32>) + Send + 'static, lost: impl Fn() + Send + 'static) -> Result<(Stream, u32), String> {
    let device = cpal::default_host().default_input_device().ok_or("I find no microphone.")?;
    let c = device.default_input_config().map_err(|e| format!("The microphone cannot be used: {e}"))?;
    let (format, config) = (c.sample_format(), StreamConfig::from(c));
    let rate = config.sample_rate;
    let s = match format {
        SampleFormat::F32 => listen::<f32>(&device, config, take, lost),
        SampleFormat::I16 => listen::<i16>(&device, config, take, lost),
        SampleFormat::I32 => listen::<i32>(&device, config, take, lost),
        SampleFormat::U16 => listen::<u16>(&device, config, take, lost),
        SampleFormat::U8 => listen::<u8>(&device, config, take, lost),
        f => return Err(format!("The microphone uses the unknown format {f}.")),
    }.map_err(|e| format!("The microphone cannot be used: {e}"))?;
    s.play().map_err(|e| format!("The microphone does not start: {e}"))?;
    Ok((s, rate))
}

fn listen<T: SizedSample>(device: &cpal::Device, config: StreamConfig, mut take: impl FnMut(Vec<f32>) + Send + 'static, lost: impl Fn() + Send + 'static) -> Result<Stream, cpal::Error>
where f32: FromSample<T> {
    let n = config.channels.max(1) as usize;
    device.build_input_stream(config, move |d: &[T], _: &_| take(d.chunks(n).map(|c| c.iter().map(|x| f32::from_sample(*x)).sum::<f32>() / n as f32).collect()), move |_| lost(), None)
}

/// Plays whatever is in the queue. The rate tells the voice in which form the queue wants its sound.
pub fn loudspeaker(queue: Arc<Queue>, lost: impl Fn() + Send + 'static) -> Result<(Stream, u32), String> {
    let device = cpal::default_host().default_output_device().ok_or("I find no loudspeaker.")?;
    let c = device.default_output_config().map_err(|e| format!("The loudspeaker cannot be used: {e}"))?;
    let (format, config) = (c.sample_format(), StreamConfig::from(c));
    let rate = config.sample_rate;
    let s = match format {
        SampleFormat::F32 => play::<f32>(&device, config, queue, lost),
        SampleFormat::I16 => play::<i16>(&device, config, queue, lost),
        SampleFormat::I32 => play::<i32>(&device, config, queue, lost),
        SampleFormat::U16 => play::<u16>(&device, config, queue, lost),
        SampleFormat::U8 => play::<u8>(&device, config, queue, lost),
        f => return Err(format!("The loudspeaker uses the unknown format {f}.")),
    }.map_err(|e| format!("The loudspeaker cannot be used: {e}"))?;
    s.play().map_err(|e| format!("The loudspeaker does not start: {e}"))?;
    Ok((s, rate))
}

fn play<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, queue: Arc<Queue>, lost: impl Fn() + Send + 'static) -> Result<Stream, cpal::Error> {
    let n = config.channels.max(1) as usize;
    device.build_output_stream(config, move |d: &mut [T], _: &_| {
        let mut line = queue.sound.lock().unwrap();
        for c in d.chunks_mut(n) {
            c.fill(T::from_sample(line.pop_front().unwrap_or(0.0)));
        }
    }, move |_| lost(), None)
}

/// Turns sound of any rate into the one that the models expect, without gaps between the pieces.
pub struct ToModel {
    resampler: Option<sherpa_onnx::LinearResampler>,
    rest: Vec<f32>,
}

impl ToModel {
    pub fn new(rate: u32) -> Self {
        ToModel { resampler: (rate as usize != RATE).then(|| resampler(rate, RATE as u32)).flatten(), rest: vec![] }
    }

    /// Complete pieces of the size that the ear wants.
    pub fn pieces(&mut self, sound: &[f32]) -> Vec<Vec<f32>> {
        match &self.resampler {
            Some(r) => self.rest.extend(r.resample(sound, false)),
            None => self.rest.extend(sound),
        }
        let n = self.rest.len() / crate::ear::PIECE * crate::ear::PIECE;
        self.rest.drain(..n).collect::<Vec<_>>().chunks(crate::ear::PIECE).map(|c| c.to_vec()).collect()
    }
}

fn resampler(from: u32, to: u32) -> Option<sherpa_onnx::LinearResampler> {
    sherpa_onnx::LinearResampler::create(from as i32, to as i32)
}

/// A complete sound in another rate.
pub fn convert(sound: Vec<f32>, from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return sound;
    }
    resampler(from, to).map(|r| r.resample(&sound, true)).unwrap_or(sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_length_and_pitch() {
        let tone = |rate: u32| (0..rate).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin()).collect::<Vec<f32>>();
        let crossings = |s: &[f32]| s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as i32;
        let up = convert(tone(22050), 22050, 48000);
        assert!((up.len() as i32 - 48000).abs() < 50 && (crossings(&up) - 440).abs() < 3, "{} {}", up.len(), crossings(&up));
        // In small pieces, as they come from a microphone.
        let mut m = ToModel::new(44100);
        let all: Vec<f32> = tone(44100).chunks(441).flat_map(|c| m.pieces(c)).flatten().collect();
        assert!(all.len() > 15000 && all.len() % crate::ear::PIECE == 0);
        assert!((crossings(&all) as f32 - 440.0 * all.len() as f32 / 16000.0).abs() < 3.0);
    }
}
