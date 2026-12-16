//! Offline video & image sequence exporter backed by FFmpeg (Milestone M6).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    Mp4H264,
    WebmVp9,
    PngSequence,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportJob {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub start_frame: u32,
    pub end_frame: u32,
    pub format: ExportFormat,
}
