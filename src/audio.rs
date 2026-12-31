//! Plays an audio input through the default output with a small, self-correcting buffer.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{atomic::{AtomicU32, Ordering::Relaxed}, Arc, Mutex};

pub struct Audio { _in: cpal::Stream, _out: Option<cpal::Stream> }

pub fn inputs() -> Vec<String> {
    cpal::default_host().input_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
}

type Buf = Arc<Mutex<VecDeque<[f32; 2]>>>;

pub fn start(name: &str, volume: Arc<AtomicU32>, play: bool) -> Result<(Audio, Buf), String> {
    let host = cpal::default_host();
    let input = host.input_devices().map_err(|e| e.to_string())?
        .find(|d| d.name().is_ok_and(|n| n == name)).ok_or("audio device not found")?;
    let ic: cpal::StreamConfig = input.default_input_config().map_err(|e| e.to_string())?.into();
    let (ich, irate) = (ic.channels as usize, ic.sample_rate.0 as f64);
    let buf: Buf = Default::default();
    let b = buf.clone();
    let max = (irate * 0.15) as usize;
    let target = irate * 0.04;
    let is = input.build_input_stream(&ic, move |d: &[f32], _: &_| {
        let mut b = b.lock().unwrap();
        b.extend(d.chunks_exact(ich).map(|c| [c[0], c[if ich > 1 { 1 } else { 0 }]]));
        if b.len() > max { let n = b.len() - target as usize; b.drain(..n); }
    }, |e| eprintln!("audio in: {e}"), None).map_err(|e| e.to_string())?;

    let os = if play {
        let output = host.default_output_device().ok_or("no audio output")?;
        let oc: cpal::StreamConfig = output.default_output_config().map_err(|e| e.to_string())?.into();
        let (och, ratio) = (oc.channels as usize, irate / oc.sample_rate.0 as f64);
        let b = buf.clone();
        let (mut pos, mut primed) = (0f64, false);
        let s = output.build_output_stream(&oc, move |d: &mut [f32], _: &_| {
            let vol = f32::from_bits(volume.load(Relaxed));
            let mut b = b.lock().unwrap();
            if !primed && b.len() as f64 >= target { primed = true }
            // Nudge speed by up to 0.5% so the two device clocks never drift apart.
            let step = ratio * (1.0 + ((b.len() as f64 - target) / target * 0.005).clamp(-0.005, 0.005));
            for out in d.chunks_exact_mut(och) {
                out.fill(0.0);
                if !primed { continue }
                if b.len() < 3 { primed = false; continue }
                let t = pos as f32;
                let s = [0, 1].map(|c| (b[0][c] * (1.0 - t) + b[1][c] * t) * vol);
                if och == 1 { out[0] = (s[0] + s[1]) * 0.5 } else { out[0] = s[0]; out[1] = s[1] }
                pos += step;
                while pos >= 1.0 { b.pop_front(); pos -= 1.0 }
            }
        }, |e| eprintln!("audio out: {e}"), None).map_err(|e| e.to_string())?;
        s.play().map_err(|e| e.to_string())?;
        Some(s)
    } else { None };
    is.play().map_err(|e| e.to_string())?;
    Ok((Audio { _in: is, _out: os }, buf))
}
