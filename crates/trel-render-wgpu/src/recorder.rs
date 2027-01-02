//! Deterministic RGBA frame recorder: pipes raw frames to `ffmpeg` when
//! available, otherwise falls back to a numbered PNG sequence.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use crate::paint::RgbaImage;

const MAX_FRAME_DIMENSION: u32 = 8192;
const MAX_FRAME_PIXELS: u64 = 33_554_432;

/// Options for one frame recording.
#[derive(Clone, Debug)]
pub struct RecordOptions {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Skip ffmpeg even when the output path has a video extension.
    pub prefer_png: bool,
}

/// Result metadata for a finished recording.
#[derive(Clone, Debug)]
pub struct RecordOutput {
    pub output: PathBuf,
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub png_sequence: bool,
}

/// Validates an output path against traversal, symlink escapes and writes
/// outside the working directory, temp directory or explicit
/// `TREL_RECORD_ROOTS` entries.
pub fn validate_record_path(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("recording output path is empty".to_string());
    }
    for component in path.components() {
        match component {
            Component::ParentDir => {
                return Err(format!(
                    "recording output path must not contain `..`: {}",
                    path.display()
                ))
            }
            Component::CurDir
            | Component::RootDir
            | Component::Prefix(_)
            | Component::Normal(_) => {}
        }
    }
    let cwd = std::env::current_dir()
        .map_err(|error| format!("cannot resolve current directory: {error}"))?;
    let cwd_canonical = fs::canonicalize(&cwd).unwrap_or_else(|_| cwd.clone());
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    if let Ok(metadata) = fs::symlink_metadata(&absolute) {
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "recording output must not be a symbolic link: {}",
                path.display()
            ));
        }
    }
    let mut roots = vec![cwd_canonical];
    if let Ok(temp) = fs::canonicalize(std::env::temp_dir()) {
        if !roots.iter().any(|root| root == &temp) {
            roots.push(temp);
        }
    }
    #[cfg(unix)]
    if let Ok(temp) = fs::canonicalize("/tmp") {
        if !roots.iter().any(|root| root == &temp) {
            roots.push(temp);
        }
    }
    if let Some(raw) = std::env::var_os("TREL_RECORD_ROOTS") {
        for root in std::env::split_paths(&raw) {
            let root = if root.is_absolute() {
                root
            } else {
                cwd.join(root)
            };
            if let Ok(canonical) = fs::canonicalize(&root) {
                if !roots.iter().any(|existing| existing == &canonical) {
                    roots.push(canonical);
                }
            }
        }
    }
    // Resolve the deepest existing ancestor so symlinked parents cannot
    // redirect writes outside the allowed roots, even for missing leaves.
    let mut ancestor = absolute.as_path();
    loop {
        if fs::symlink_metadata(ancestor).is_ok() {
            let canonical = fs::canonicalize(ancestor).map_err(|error| {
                format!(
                    "cannot resolve recording path ancestor {}: {error}",
                    ancestor.display()
                )
            })?;
            if !roots.iter().any(|root| canonical.starts_with(root)) {
                return Err(format!(
                    "recording output escapes allowed output directories: {}",
                    path.display()
                ));
            }
            break;
        }
        let Some(parent) = ancestor.parent() else {
            break;
        };
        if parent == ancestor {
            break;
        }
        ancestor = parent;
    }
    Ok(absolute)
}

enum RecorderSink {
    Ffmpeg {
        child: Child,
        stdin: Option<ChildStdin>,
        output: PathBuf,
    },
    PngSequence {
        dir: PathBuf,
        next_index: usize,
    },
}

/// Streaming frame recorder.
pub struct FrameRecorder {
    width: u32,
    height: u32,
    fps: u32,
    frames: usize,
    sink: RecorderSink,
    finished: bool,
}

impl FrameRecorder {
    pub fn new(options: &RecordOptions) -> Result<Self, String> {
        if options.width == 0 || options.height == 0 {
            return Err("recording dimensions must be non-zero".to_string());
        }
        if options.width > MAX_FRAME_DIMENSION || options.height > MAX_FRAME_DIMENSION {
            return Err(format!(
                "recording dimensions {}x{} exceed the {}px limit",
                options.width, options.height, MAX_FRAME_DIMENSION
            ));
        }
        if u64::from(options.width) * u64::from(options.height) > MAX_FRAME_PIXELS {
            return Err(format!(
                "recording frame {}x{} exceeds the pixel limit",
                options.width, options.height
            ));
        }
        if options.fps == 0 || options.fps > 240 {
            return Err(format!("unsupported recording fps {}", options.fps));
        }
        let output = validate_record_path(&options.output)?;
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "cannot create recording output directory {}: {error}",
                    parent.display()
                )
            })?;
        }
        let video_ext = matches!(
            output
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("mp4" | "mov" | "webm" | "mkv")
        ) && !options.prefer_png;
        if video_ext {
            match spawn_ffmpeg(&output, options) {
                Ok((child, stdin)) => {
                    return Ok(Self {
                        width: options.width,
                        height: options.height,
                        fps: options.fps,
                        frames: 0,
                        sink: RecorderSink::Ffmpeg {
                            child,
                            stdin: Some(stdin),
                            output,
                        },
                        finished: false,
                    });
                }
                Err(error) => {
                    eprintln!(
                        "trel-render-wgpu: ffmpeg unavailable ({error}); falling back to PNG sequence"
                    );
                }
            }
        }
        let dir = png_sequence_dir(&output, options.prefer_png || video_ext);
        let dir = validate_record_path(&dir)?;
        if dir.exists() && !dir.is_dir() {
            return Err(format!(
                "PNG sequence output is not a directory: {}",
                dir.display()
            ));
        }
        fs::create_dir_all(&dir).map_err(|error| {
            format!(
                "cannot create PNG sequence directory {}: {error}",
                dir.display()
            )
        })?;
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if name.starts_with("frame_") && name.ends_with(".png") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(Self {
            width: options.width,
            height: options.height,
            fps: options.fps,
            frames: 0,
            sink: RecorderSink::PngSequence { dir, next_index: 0 },
            finished: false,
        })
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn write_frame(&mut self, image: &RgbaImage) -> Result<(), String> {
        if image.width != self.width || image.height != self.height {
            return Err(format!(
                "frame size {}x{} does not match recorder {}x{}",
                image.width, image.height, self.width, self.height
            ));
        }
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "frame dimensions overflow".to_string())?;
        if image.pixels.len() < expected {
            return Err("frame pixel buffer is too small".to_string());
        }
        match &mut self.sink {
            RecorderSink::Ffmpeg { stdin, .. } => {
                let pipe = stdin.as_mut().ok_or("ffmpeg stdin is closed")?;
                pipe.write_all(&image.pixels[..expected])
                    .map_err(|error| format!("cannot write frame to ffmpeg: {error}"))?;
            }
            RecorderSink::PngSequence { dir, next_index } => {
                let name = format!("frame_{next_index:06}.png");
                *next_index += 1;
                image
                    .save_png(dir.join(name))
                    .map_err(|error| format!("cannot write PNG frame: {error}"))?;
            }
        }
        self.frames += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<RecordOutput, String> {
        self.finished = true;
        let frames = self.frames;
        match &mut self.sink {
            RecorderSink::Ffmpeg {
                child,
                stdin,
                output,
            } => {
                drop(stdin.take());
                let status = child
                    .wait()
                    .map_err(|error| format!("cannot wait for ffmpeg: {error}"))?;
                if !status.success() {
                    return Err(format!(
                        "ffmpeg exited with status {status} while writing {}",
                        output.display()
                    ));
                }
                Ok(RecordOutput {
                    output: output.clone(),
                    frames,
                    width: self.width,
                    height: self.height,
                    fps: self.fps,
                    png_sequence: false,
                })
            }
            RecorderSink::PngSequence { dir, .. } => Ok(RecordOutput {
                output: dir.clone(),
                frames,
                width: self.width,
                height: self.height,
                fps: self.fps,
                png_sequence: true,
            }),
        }
    }
}

impl Drop for FrameRecorder {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        if let RecorderSink::Ffmpeg { child, stdin, .. } = &mut self.sink {
            drop(stdin.take());
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn png_sequence_dir(output: &Path, force_sibling: bool) -> PathBuf {
    if output.is_dir() {
        return output.to_path_buf();
    }
    if force_sibling || output.extension().is_some() {
        output.with_extension("frames")
    } else {
        output.to_path_buf()
    }
}

fn spawn_ffmpeg(output: &Path, options: &RecordOptions) -> Result<(Child, ChildStdin), String> {
    let ffmpeg = std::env::var_os("TREL_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
    let mut command = Command::new(ffmpeg);
    command
        .arg("-y")
        .arg("-loglevel")
        .arg("error")
        .arg("-f")
        .arg("rawvideo")
        .arg("-pix_fmt")
        .arg("rgba")
        .arg("-s")
        .arg(format!("{}x{}", options.width, options.height))
        .arg("-r")
        .arg(options.fps.to_string())
        .arg("-i")
        .arg("-")
        .arg("-an")
        .arg("-c:v")
        .arg("libx264")
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg("-movflags")
        .arg("+faststart")
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start ffmpeg: {error}"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "ffmpeg stdin is unavailable".to_string())?;
    Ok((child, stdin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "trel-recorder-{name}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn record_path_rejects_parent_traversal() {
        assert!(validate_record_path(Path::new("../escape.mp4")).is_err());
        assert!(validate_record_path(Path::new("a/../../escape")).is_err());
        assert!(validate_record_path(Path::new("")).is_err());
    }

    #[test]
    fn record_path_sandboxes_absolute_paths() {
        let outside = if cfg!(windows) {
            "C:\\Windows\\trel-escape.mp4"
        } else {
            "/etc/trel-escape.mp4"
        };
        assert!(validate_record_path(Path::new(outside)).is_err());
        let inside = unique_temp("allowed").with_extension("mp4");
        assert!(validate_record_path(&inside).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn record_path_rejects_symlinked_output() {
        use std::os::unix::fs::symlink;
        let root = unique_temp("symlink-root");
        fs::create_dir_all(&root).expect("root");
        let target = root.join("target.bin");
        fs::write(&target, b"keep").expect("target");
        let link = root.join("link.mp4");
        symlink(&target, &link).expect("symlink");
        assert!(validate_record_path(&link).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn record_path_rejects_symlinked_parent_escape() {
        use std::os::unix::fs::symlink;
        let root = unique_temp("parent-link");
        fs::create_dir_all(&root).expect("root");
        let link = root.join("link");
        symlink("/etc", &link).expect("symlink");
        let escaped = link.join("nested").join("escape.mp4");
        assert!(validate_record_path(&escaped).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn png_sequence_recorder_writes_numbered_frames_and_clears_stale() {
        let dir = unique_temp("png");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("frame_000099.png"), b"stale").expect("stale");
        let mut recorder = FrameRecorder::new(&RecordOptions {
            output: dir.clone(),
            width: 2,
            height: 2,
            fps: 10,
            prefer_png: true,
        })
        .expect("recorder");
        let image = RgbaImage::new(2, 2, vec![255; 2 * 2 * 4]);
        recorder.write_frame(&image).expect("frame 1");
        recorder.write_frame(&image).expect("frame 2");
        let output = recorder.finish().expect("finish");
        assert_eq!(output.frames, 2);
        assert!(output.png_sequence);
        assert!(output.output.join("frame_000000.png").is_file());
        assert!(output.output.join("frame_000001.png").is_file());
        assert!(!output.output.join("frame_000099.png").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recorder_rejects_mismatched_frame_size() {
        let dir = unique_temp("size");
        let mut recorder = FrameRecorder::new(&RecordOptions {
            output: dir.clone(),
            width: 4,
            height: 4,
            fps: 10,
            prefer_png: true,
        })
        .expect("recorder");
        let image = RgbaImage::new(2, 2, vec![255; 2 * 2 * 4]);
        assert!(recorder.write_frame(&image).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
