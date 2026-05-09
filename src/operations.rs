#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    Thumbnail,
    TranscodeVideo,
    Trim,
    Gif,
    Poster,
    ExtractAudio,
    Waveform,
    NormalizeAudio,
    ConvertAudio,
    Probe,
    OptimizeImage,
    ConvertImage,
    StripMetadata,
}

pub struct OperationInfo {
    pub op: Operation,
    pub display: &'static str,
    pub endpoint: &'static str,
    pub category: &'static str,
    pub friendly_name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    /// File dialog filter: (name, extensions)
    pub file_filter: (&'static str, &'static [&'static str]),
}

pub const ALL_OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        op: Operation::Thumbnail,
        display: "Thumbnail",
        endpoint: "thumbnail",
        category: "Video",
        friendly_name: "Video Thumbnail",
        description: "Grab a still image from any moment in your video",
        icon: "▶",
        file_filter: ("Video", &["mp4", "mov", "avi", "webm", "mkv", "flv", "wmv"]),
    },
    OperationInfo {
        op: Operation::TranscodeVideo,
        display: "Transcode Video",
        endpoint: "transcode-video",
        category: "Video",
        friendly_name: "Change Video Format",
        description: "Convert your video to play on any device",
        icon: "↔",
        file_filter: ("Video", &["mp4", "mov", "avi", "webm", "mkv", "flv", "wmv"]),
    },
    OperationInfo {
        op: Operation::Trim,
        display: "Trim",
        endpoint: "trim",
        category: "Video",
        friendly_name: "Trim / Cut",
        description: "Cut out a section of your video or audio",
        icon: "✂",
        file_filter: (
            "Video / Audio",
            &["mp4", "mov", "avi", "webm", "mkv", "mp3", "wav", "aac"],
        ),
    },
    OperationInfo {
        op: Operation::Gif,
        display: "GIF",
        endpoint: "gif",
        category: "Video",
        friendly_name: "Animated GIF",
        description: "Turn a short video clip into an animated GIF",
        icon: "▶▶",
        file_filter: ("Video", &["mp4", "mov", "avi", "webm", "mkv"]),
    },
    OperationInfo {
        op: Operation::Poster,
        display: "Poster Frame",
        endpoint: "poster",
        category: "Video",
        friendly_name: "Poster Frame",
        description: "Extract a high-quality image from your video",
        icon: "■",
        file_filter: ("Video", &["mp4", "mov", "avi", "webm", "mkv"]),
    },
    OperationInfo {
        op: Operation::ExtractAudio,
        display: "Extract Audio",
        endpoint: "extract-audio",
        category: "Audio",
        friendly_name: "Extract Audio",
        description: "Pull the audio track out of a video",
        icon: "♪",
        file_filter: ("Video", &["mp4", "mov", "avi", "webm", "mkv", "flv", "wmv"]),
    },
    OperationInfo {
        op: Operation::Waveform,
        display: "Waveform",
        endpoint: "waveform",
        category: "Audio",
        friendly_name: "Audio Waveform",
        description: "Generate a waveform visualization from audio or video",
        icon: "∿",
        file_filter: (
            "Audio / Video",
            &["mp3", "wav", "aac", "ogg", "flac", "m4a", "mp4", "mov"],
        ),
    },
    OperationInfo {
        op: Operation::NormalizeAudio,
        display: "Normalize Audio",
        endpoint: "normalize-audio",
        category: "Audio",
        friendly_name: "Fix Audio Volume",
        description: "Balance your audio levels so it sounds consistent",
        icon: "♫",
        file_filter: ("Audio", &["mp3", "wav", "aac", "ogg", "flac", "m4a"]),
    },
    OperationInfo {
        op: Operation::ConvertAudio,
        display: "Convert Audio",
        endpoint: "convert-audio",
        category: "Audio",
        friendly_name: "Change Audio Format",
        description: "Convert your audio to a different file format",
        icon: "♪↔",
        file_filter: ("Audio", &["mp3", "wav", "aac", "ogg", "flac", "m4a", "wma"]),
    },
    OperationInfo {
        op: Operation::Probe,
        display: "Probe",
        endpoint: "probe",
        category: "Image / Any",
        friendly_name: "Inspect File",
        description: "See technical details about any media file",
        icon: "◎",
        file_filter: (
            "Any Media",
            &[
                "mp4", "mov", "avi", "webm", "mkv", "mp3", "wav", "aac", "jpg", "jpeg", "png",
                "webp", "gif",
            ],
        ),
    },
    OperationInfo {
        op: Operation::OptimizeImage,
        display: "Optimize Image",
        endpoint: "optimize-image",
        category: "Image / Any",
        friendly_name: "Shrink & Optimize",
        description: "Make your image smaller without losing quality",
        icon: "◀◀",
        file_filter: (
            "Image",
            &["jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tiff"],
        ),
    },
    OperationInfo {
        op: Operation::ConvertImage,
        display: "Convert Image",
        endpoint: "convert-image",
        category: "Image / Any",
        friendly_name: "Change Image Format",
        description: "Convert your image to a different file format",
        icon: "■↔",
        file_filter: (
            "Image",
            &["jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tiff"],
        ),
    },
    OperationInfo {
        op: Operation::StripMetadata,
        display: "Strip Metadata",
        endpoint: "strip-metadata",
        category: "Image / Any",
        friendly_name: "Remove Hidden Info",
        description: "Strip personal data hidden inside your file",
        icon: "✗",
        file_filter: (
            "Any Media",
            &[
                "mp4", "mov", "avi", "webm", "mkv", "flv", "wmv", "mp3", "wav", "aac", "jpg",
                "jpeg", "png", "webp", "gif",
            ],
        ),
    },
];

impl Operation {
    pub fn info(&self) -> &'static OperationInfo {
        ALL_OPERATIONS.iter().find(|o| &o.op == self).unwrap()
    }

    pub fn display(&self) -> &'static str {
        self.info().display
    }

    pub fn endpoint(&self) -> &'static str {
        self.info().endpoint
    }

    /// Reverse-lookup from display string (used for retry).
    pub fn from_display(s: &str) -> Option<Self> {
        ALL_OPERATIONS
            .iter()
            .find(|o| o.display == s)
            .map(|o| o.op.clone())
    }

    /// Suggest a save file extensiongiven the output format param (if any) and the input extension.
    /// Passthrough operations (those that preserve the container/format) prefer `input_ext`.
    pub fn suggested_extension(
        &self,
        format_param: Option<&str>,
        input_ext: Option<&str>,
    ) -> String {
        match self {
            // Fixed output regardless of input
            Operation::Gif => "gif".to_string(),
            Operation::Poster => "jpg".to_string(),
            Operation::Waveform => "json".to_string(),
            Operation::Probe => "json".to_string(),
            // Always matches input container
            Operation::Trim | Operation::OptimizeImage | Operation::StripMetadata => input_ext
                .unwrap_or(format_param.unwrap_or("bin"))
                .to_string(),
            // Extract audio: always mp3
            Operation::ExtractAudio => format_param.unwrap_or("mp3").to_string(),
            // Format-selector ops: explicit format wins, then input, then hardcoded default
            Operation::Thumbnail => format_param.or(input_ext).unwrap_or("jpg").to_string(),
            Operation::TranscodeVideo => format_param.or(input_ext).unwrap_or("mp4").to_string(),
            Operation::NormalizeAudio => format_param.or(input_ext).unwrap_or("mp3").to_string(),
            Operation::ConvertAudio => format_param.or(input_ext).unwrap_or("mp3").to_string(),
            Operation::ConvertImage => format_param.or(input_ext).unwrap_or("webp").to_string(),
        }
    }
}

pub fn categories() -> Vec<&'static str> {
    let mut seen = Vec::new();
    for op in ALL_OPERATIONS {
        if !seen.contains(&op.category) {
            seen.push(op.category);
        }
    }
    seen
}

pub fn ops_in_category(category: &str) -> Vec<&'static OperationInfo> {
    ALL_OPERATIONS
        .iter()
        .filter(|o| o.category == category)
        .collect()
}

pub fn category_icon(category: &str) -> &'static str {
    match category {
        "Video" => "[V]",
        "Audio" => "[A]",
        "Image / Any" => "[I]",
        _ => "[?]",
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── ALL_OPERATIONS completeness ──────────────────────────────────────────

    #[test]
    fn all_operations_count() {
        assert_eq!(ALL_OPERATIONS.len(), 13);
    }

    #[test]
    fn all_operations_have_unique_endpoints() {
        let mut endpoints = std::collections::HashSet::new();
        for op in ALL_OPERATIONS {
            assert!(
                endpoints.insert(op.endpoint),
                "Duplicate endpoint: {}",
                op.endpoint
            );
        }
    }

    #[test]
    fn all_operations_have_unique_display_names() {
        let mut names = std::collections::HashSet::new();
        for op in ALL_OPERATIONS {
            assert!(
                names.insert(op.display),
                "Duplicate display: {}",
                op.display
            );
        }
    }

    // ── Operation::info lookup ───────────────────────────────────────────────

    #[test]
    fn operation_info_optimize_image() {
        let info = Operation::OptimizeImage.info();
        assert_eq!(info.endpoint, "optimize-image");
        assert_eq!(info.category, "Image / Any");
        assert_eq!(info.display, "Optimize Image");
        assert_eq!(info.friendly_name, "Shrink & Optimize");
        assert_eq!(info.icon, "◀◀");
    }

    #[test]
    fn operation_info_thumbnail() {
        let info = Operation::Thumbnail.info();
        assert_eq!(info.endpoint, "thumbnail");
        assert_eq!(info.category, "Video");
        assert_eq!(info.friendly_name, "Video Thumbnail");
        assert_eq!(
            info.description,
            "Grab a still image from any moment in your video"
        );
    }

    // ── Operation::from_display ──────────────────────────────────────────────

    #[test]
    fn from_display_all_operations() {
        for op in ALL_OPERATIONS {
            let found = Operation::from_display(op.display);
            assert!(
                found.is_some(),
                "from_display('{}') returned None",
                op.display
            );
        }
    }

    #[test]
    fn from_display_unknown_returns_none() {
        assert_eq!(Operation::from_display("Not An Operation"), None);
        assert_eq!(Operation::from_display(""), None);
    }

    #[test]
    fn from_display_case_sensitive() {
        // "GIF" is correct; "gif" should not match
        assert!(Operation::from_display("GIF").is_some());
        assert!(Operation::from_display("gif").is_none());
    }

    // ── categories / ops_in_category ─────────────────────────────────────────

    #[test]
    fn categories_are_unique() {
        let cats = categories();
        let mut seen = std::collections::HashSet::new();
        for c in &cats {
            assert!(seen.insert(*c), "Duplicate category: {c}");
        }
    }

    #[test]
    fn categories_contains_known() {
        let cats = categories();
        assert!(cats.contains(&"Video"));
        assert!(cats.contains(&"Audio"));
        assert!(cats.contains(&"Image / Any"));
    }

    #[test]
    fn ops_in_category_video_contains_expected() {
        let ops = ops_in_category("Video");
        let endpoints: Vec<_> = ops.iter().map(|o| o.endpoint).collect();
        assert!(endpoints.contains(&"thumbnail"));
        assert!(endpoints.contains(&"transcode-video"));
        assert!(endpoints.contains(&"trim"));
        assert!(endpoints.contains(&"gif"));
        assert!(endpoints.contains(&"poster"));
        for op in &ops {
            assert_eq!(op.category, "Video");
        }
    }

    #[test]
    fn ops_in_category_audio_contains_expected() {
        let ops = ops_in_category("Audio");
        let endpoints: Vec<_> = ops.iter().map(|o| o.endpoint).collect();
        assert!(endpoints.contains(&"extract-audio"));
        assert!(endpoints.contains(&"normalize-audio"));
        assert!(endpoints.contains(&"waveform"));
        assert!(endpoints.contains(&"convert-audio"));
    }

    #[test]
    fn ops_in_category_unknown_is_empty() {
        assert!(ops_in_category("Nonexistent").is_empty());
    }

    #[test]
    fn category_icon_matches_known_categories() {
        assert_eq!(category_icon("Video"), "[V]");
        assert_eq!(category_icon("Audio"), "[A]");
        assert_eq!(category_icon("Image / Any"), "[I]");
    }

    // ── suggested_extension: fixed-output operations ─────────────────────────

    #[test]
    fn gif_always_returns_gif() {
        assert_eq!(Operation::Gif.suggested_extension(None, None), "gif");
        assert_eq!(
            Operation::Gif.suggested_extension(Some("mp4"), Some("webm")),
            "gif"
        );
    }

    #[test]
    fn poster_always_returns_jpg() {
        assert_eq!(Operation::Poster.suggested_extension(None, None), "jpg");
        assert_eq!(
            Operation::Poster.suggested_extension(Some("png"), None),
            "jpg"
        );
    }

    #[test]
    fn waveform_always_returns_json() {
        assert_eq!(Operation::Waveform.suggested_extension(None, None), "json");
    }

    #[test]
    fn probe_always_returns_json() {
        assert_eq!(Operation::Probe.suggested_extension(None, None), "json");
    }

    // ── suggested_extension: input-passthrough operations ────────────────────

    #[test]
    fn trim_uses_input_ext() {
        assert_eq!(
            Operation::Trim.suggested_extension(None, Some("mp4")),
            "mp4"
        );
        assert_eq!(
            Operation::Trim.suggested_extension(None, Some("mov")),
            "mov"
        );
    }

    #[test]
    fn trim_falls_back_to_format_param_when_no_input() {
        assert_eq!(
            Operation::Trim.suggested_extension(Some("avi"), None),
            "avi"
        );
    }

    #[test]
    fn trim_falls_back_to_bin_when_nothing() {
        assert_eq!(Operation::Trim.suggested_extension(None, None), "bin");
    }

    #[test]
    fn optimize_image_uses_input_ext() {
        assert_eq!(
            Operation::OptimizeImage.suggested_extension(None, Some("jpg")),
            "jpg"
        );
        assert_eq!(
            Operation::OptimizeImage.suggested_extension(None, Some("png")),
            "png"
        );
        assert_eq!(
            Operation::OptimizeImage.suggested_extension(None, Some("webp")),
            "webp"
        );
    }

    #[test]
    fn strip_metadata_uses_input_ext() {
        assert_eq!(
            Operation::StripMetadata.suggested_extension(None, Some("mp4")),
            "mp4"
        );
        assert_eq!(
            Operation::StripMetadata.suggested_extension(None, Some("jpg")),
            "jpg"
        );
    }

    // ── suggested_extension: format-selector operations ──────────────────────

    #[test]
    fn extract_audio_defaults_to_mp3() {
        assert_eq!(
            Operation::ExtractAudio.suggested_extension(None, None),
            "mp3"
        );
    }

    #[test]
    fn extract_audio_uses_format_param() {
        assert_eq!(
            Operation::ExtractAudio.suggested_extension(Some("aac"), None),
            "aac"
        );
    }

    #[test]
    fn thumbnail_format_param_wins_over_input() {
        assert_eq!(
            Operation::Thumbnail.suggested_extension(Some("png"), Some("jpg")),
            "png"
        );
    }

    #[test]
    fn thumbnail_falls_back_to_input_then_default() {
        assert_eq!(
            Operation::Thumbnail.suggested_extension(None, Some("webm")),
            "webm"
        );
        assert_eq!(Operation::Thumbnail.suggested_extension(None, None), "jpg");
    }

    #[test]
    fn transcode_video_format_param_wins() {
        assert_eq!(
            Operation::TranscodeVideo.suggested_extension(Some("webm"), Some("mp4")),
            "webm"
        );
        assert_eq!(
            Operation::TranscodeVideo.suggested_extension(None, Some("mov")),
            "mov"
        );
        assert_eq!(
            Operation::TranscodeVideo.suggested_extension(None, None),
            "mp4"
        );
    }

    #[test]
    fn normalize_audio_format_param_wins() {
        assert_eq!(
            Operation::NormalizeAudio.suggested_extension(Some("wav"), None),
            "wav"
        );
        assert_eq!(
            Operation::NormalizeAudio.suggested_extension(None, Some("flac")),
            "flac"
        );
        assert_eq!(
            Operation::NormalizeAudio.suggested_extension(None, None),
            "mp3"
        );
    }

    #[test]
    fn convert_audio_format_param_wins() {
        assert_eq!(
            Operation::ConvertAudio.suggested_extension(Some("ogg"), None),
            "ogg"
        );
        assert_eq!(
            Operation::ConvertAudio.suggested_extension(None, None),
            "mp3"
        );
    }

    #[test]
    fn convert_image_format_param_wins() {
        assert_eq!(
            Operation::ConvertImage.suggested_extension(Some("avif"), None),
            "avif"
        );
        assert_eq!(
            Operation::ConvertImage.suggested_extension(None, Some("png")),
            "png"
        );
        assert_eq!(
            Operation::ConvertImage.suggested_extension(None, None),
            "webp"
        );
    }
}
