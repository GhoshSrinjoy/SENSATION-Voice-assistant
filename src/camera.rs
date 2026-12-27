//! Takes a photo. The camera is only switched on for this moment.

use crate::eye::Picture;

/// Of the last pictures the sharpest one is kept: hands shake, and nobody can see that it is blurred.
#[cfg(windows)]
pub fn photo(number: u32) -> Result<Picture, String> {
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution};
    let e = |e: nokhwa::NokhwaError| format!("The camera cannot be used: {e}");
    // Full HD is enough to read a label. More only takes longer.
    let wanted = RequestedFormat::new::<RgbFormat>(RequestedFormatType::HighestResolution(Resolution::new(1920, 1080)));
    let open = |f| nokhwa::Camera::new(CameraIndex::Index(number), f);
    let mut c = open(wanted).or_else(|_| open(RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate))).map_err(e)?;
    c.open_stream().map_err(e)?;
    let mut best: Option<(f32, image::DynamicImage)> = None;
    // The first pictures are dark until the camera has adapted to the light.
    for i in 0..14 {
        let f = c.frame().map_err(e)?;
        if i < 9 {
            continue;
        }
        let size = f.resolution();
        let image = match f.source_frame_format() {
            FrameFormat::MJPEG => image::load_from_memory_with_format(f.buffer(), image::ImageFormat::Jpeg).ok(),
            _ => f.decode_image::<RgbFormat>().ok().and_then(|b| image::RgbImage::from_raw(size.width(), size.height(), b.into_raw())).map(image::DynamicImage::ImageRgb8),
        };
        if let Some(image) = image {
            let sharp = crate::eye::sharpness(&image);
            if best.as_ref().is_none_or(|b| sharp > b.0) {
                best = Some((sharp, image));
            }
        }
    }
    let _ = c.stop_stream();
    best.map(|b| Picture::new(b.1)).ok_or("The camera gives no picture.".into())
}

/// On Linux the usual tools take the photo. That also covers the camera modules of small boards.
#[cfg(not(windows))]
pub fn photo(number: u32) -> Result<Picture, String> {
    use std::process::{Command, Stdio};
    let file = std::env::temp_dir().join(format!("sensation-{}.jpg", std::process::id()));
    let (f, device) = (file.to_string_lossy().into_owned(), format!("/dev/video{number}"));
    let ways: [(&str, Vec<&str>); 4] = [
        ("rpicam-still", vec!["-n", "-t", "700", "--width", "1920", "--height", "1080", "-o", &f]),
        ("ffmpeg", vec!["-y", "-loglevel", "error", "-f", "v4l2", "-video_size", "1920x1080", "-i", &device, "-ss", "0.6", "-frames:v", "1", &f]),
        ("ffmpeg", vec!["-y", "-loglevel", "error", "-f", "v4l2", "-i", &device, "-ss", "0.6", "-frames:v", "1", &f]),
        ("fswebcam", vec!["-q", "-d", &device, "-S", "12", "--no-banner", &f]),
    ];
    for (tool, args) in ways {
        let ok = Command::new(tool).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if ok && file.exists() {
            let p = Picture::open(&file);
            let _ = std::fs::remove_file(&file);
            return p;
        }
    }
    Err("I cannot take a photo. Is a camera connected, and is ffmpeg installed?".into())
}
