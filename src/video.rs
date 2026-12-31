//! Media Foundation capture: one worker thread owns the device and publishes the newest frame.
use eframe::egui::{Color32, ColorImage, Context};
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::{GUID, PWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Format { pub w: u32, pub h: u32, pub num: u32, pub den: u32, pub sub: GUID }

impl Format {
    pub fn fps(&self) -> f32 { self.num as f32 / self.den.max(1) as f32 }
    pub fn label(&self) -> String {
        let cc: String = self.sub.data1.to_le_bytes().iter()
            .map(|b| if b.is_ascii_alphanumeric() { *b as char } else { '?' }).collect();
        let cc = if cc.contains('?') { "RGB".into() } else { cc };
        format!("{}x{} @ {:.0} {}", self.w, self.h, self.fps(), cc)
    }
}

#[derive(Default)]
pub struct State {
    pub formats: Vec<Format>,
    pub current: Option<Format>,
    pub frame: Option<ColorImage>,
    pub frames: u64,
    pub error: Option<String>,
}

pub struct Capture { stop: Arc<AtomicBool>, pub state: Arc<Mutex<State>>, thread: Option<JoinHandle<()>> }

impl Capture {
    /// `previous` is stopped first, because a card can only be opened once.
    pub fn start(dev: String, want: Option<Format>, previous: Option<Capture>, ctx: Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State::default()));
        let (st, sh) = (stop.clone(), state.clone());
        if let Some(p) = &previous { p.stop.store(true, Relaxed) }
        let thread = std::thread::spawn(move || {
            if let Some(t) = previous.and_then(|mut p| p.thread.take()) { let _ = t.join(); }
            if st.load(Relaxed) { return }
            if let Err(e) = unsafe { run(&dev, want, &st, &sh, &ctx) } {
                sh.lock().unwrap().error = Some(format!("Capture failed: {}. Is another app using the card?", e));
                ctx.request_repaint();
            }
        });
        Self { stop, state, thread: Some(thread) }
    }
}

unsafe fn init() -> windows::core::Result<()> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    MFStartup(MF_VERSION, MFSTARTUP_FULL)
}

unsafe fn attrs(n: u32) -> windows::core::Result<IMFAttributes> {
    let mut a = None;
    MFCreateAttributes(&mut a, n)?;
    Ok(a.unwrap())
}

unsafe fn text(a: &IMFActivate, key: &GUID) -> String {
    let (mut p, mut n) = (PWSTR::null(), 0);
    if a.GetAllocatedString(key, &mut p, &mut n).is_err() { return String::new() }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

/// (name, id, activation object) for each video device
unsafe fn enumerate() -> windows::core::Result<Vec<(String, String, IMFActivate)>> {
    let a = attrs(1)?;
    a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    MFEnumDeviceSources(&a, &mut p, &mut n)?;
    let mut out = vec![];
    for i in 0..n as usize {
        if let Some(d) = std::ptr::read(p.add(i)) {
            out.push((text(&d, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME),
                text(&d, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK), d));
        }
    }
    CoTaskMemFree(Some(p as _));
    Ok(out)
}

pub fn devices() -> Vec<(String, String)> {
    std::thread::spawn(|| unsafe {
        init().and_then(|_| enumerate()).unwrap_or_default().into_iter().map(|(n, id, _)| (n, id)).collect()
    }).join().unwrap_or_default()
}

unsafe fn run(dev: &str, want: Option<Format>, stop: &AtomicBool, sh: &Mutex<State>, ctx: &Context) -> windows::core::Result<()> {
    init()?;
    let act = enumerate()?.into_iter().find(|d| d.1 == dev).map(|d| d.2)
        .ok_or_else(|| windows::core::Error::new(MF_E_NOT_FOUND, "device not found"))?;
    let source: IMFMediaSource = act.ActivateObject()?;
    let r = stream(&source, want, stop, sh, ctx);
    let _ = source.Shutdown();
    let _ = act.ShutdownObject();
    r
}

unsafe fn stream(source: &IMFMediaSource, want: Option<Format>, stop: &AtomicBool, sh: &Mutex<State>, ctx: &Context) -> windows::core::Result<()> {
    let a = attrs(2)?;
    a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
    a.SetUINT32(&MF_LOW_LATENCY, 1)?;
    let reader = MFCreateSourceReaderFromMediaSource(source, &a)?;
    let vid = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    let mut types: Vec<(Format, IMFMediaType)> = vec![];
    let mut i = 0;
    while let Ok(t) = reader.GetNativeMediaType(vid, i) {
        i += 1;
        let (Ok(s), Ok(r), Ok(sub)) = (t.GetUINT64(&MF_MT_FRAME_SIZE), t.GetUINT64(&MF_MT_FRAME_RATE), t.GetGUID(&MF_MT_SUBTYPE)) else { continue };
        let f = Format { w: (s >> 32) as u32, h: s as u32, num: (r >> 32) as u32, den: r as u32, sub };
        if !types.iter().any(|x| x.0 == f) { types.push((f, t)) }
    }
    types.sort_by(|a, b| (b.0.w * b.0.h, b.0.fps()).partial_cmp(&(a.0.w * a.0.h, a.0.fps())).unwrap());
    sh.lock().unwrap().formats = types.iter().map(|t| t.0.clone()).collect();

    // Default: 1080p or below, fastest rate; uncompressed wins ties.
    let pick = want.and_then(|w| types.iter().find(|t| t.0 == w))
        .or_else(|| types.iter().filter(|t| t.0.h <= 1080).max_by_key(|t| {
            let raw = t.0.sub == MFVideoFormat_NV12 || t.0.sub == MFVideoFormat_YUY2;
            (t.0.w * t.0.h, t.0.fps().min(60.5) as u32, raw)
        }))
        .or(types.first())
        .ok_or_else(|| windows::core::Error::new(MF_E_INVALIDMEDIATYPE, "no video formats"))?;
    let f = pick.0.clone();
    reader.SetCurrentMediaType(vid, None, &pick.1)?;
    let out = MFCreateMediaType()?;
    out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    out.SetUINT64(&MF_MT_FRAME_SIZE, (f.w as u64) << 32 | f.h as u64)?;
    out.SetUINT64(&MF_MT_FRAME_RATE, (f.num as u64) << 32 | f.den as u64)?;
    reader.SetCurrentMediaType(vid, None, &out)?;
    let stride = reader.GetCurrentMediaType(vid)?.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(f.w as i32 * 4);
    let (w, h, row) = (f.w as usize, f.h as usize, stride.unsigned_abs() as usize);
    sh.lock().unwrap().current = Some(f);

    while !stop.load(Relaxed) {
        let (mut flags, mut sample) = (0u32, None::<IMFSample>);
        reader.ReadSample(vid, 0, None, Some(&mut flags), None, Some(&mut sample))?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Err(windows::core::Error::new(MF_E_END_OF_STREAM, "device disconnected"));
        }
        let Some(sample) = sample else { continue };
        let buf = sample.ConvertToContiguousBuffer()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        buf.Lock(&mut p, None, Some(&mut len))?;
        let img = (len as usize >= row * h && row >= w * 4).then(|| {
            let data = std::slice::from_raw_parts(p, len as usize);
            let mut pixels = Vec::with_capacity(w * h);
            for y in 0..h {
                let y = if stride < 0 { h - 1 - y } else { y };
                pixels.extend(data[y * row..][..w * 4].chunks_exact(4).map(|c| Color32::from_rgb(c[2], c[1], c[0])));
            }
            ColorImage { size: [w, h], pixels }
        });
        buf.Unlock()?;
        if let Some(img) = img {
            let mut s = sh.lock().unwrap();
            s.frame = Some(img);
            s.frames += 1;
            drop(s);
            ctx.request_repaint();
        }
    }
    Ok(())
}
