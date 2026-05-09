use crate::{
    api::{self, BillingInfo, KeyInfo, UsageDetailsInfo, UsageInfo},
    jobs::{load_jobs, save_jobs, Job, JobState},
    operations::{categories, ops_in_category, Operation},
    settings::{KeyProfile, Settings, ThemeMode},
    theme,
};
use egui::{RichText, Ui};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::Instant,
};

// ---------------------------------------------------------------------------
// Message channel types
// ---------------------------------------------------------------------------

enum Msg {
    JobSubmitted {
        job_id: String,
        operation: String,
        file_name: String,
        output_ext: String,
        source_path: Option<PathBuf>,
        batch_tag: Option<u64>,
    },
    JobStatus {
        job_id: String,
        status: String,
        error: Option<String>,
    },
    DownloadDone {
        job_id: String,
        path: PathBuf,
        notify_text: Option<String>,
    },
    DownloadError {
        #[allow(dead_code)]
        job_id: String,
        error: String,
    },
    Usage(UsageInfo),
    UsageDetails(UsageDetailsInfo),
    BillingInfo(BillingInfo),
    ApiKeys(Vec<KeyInfo>),
    KeyRotated(String),
    RotationError(String),
    BatchSubmitFailed {
        batch_tag: u64,
        error: String,
    },
    JobPollError {
        job_id: String,
    },
    Error(String),
    FilePicked(Option<PathBuf>),
    FolderPicked(Option<PathBuf>),
    OutputDirPicked(Option<PathBuf>),
    ImageLoaded {
        job_id: String,
        width: usize,
        height: usize,
        pixels: Vec<egui::Color32>,
    },
    ImageLoadFailed {
        job_id: String,
    },
    PreviewImageLoaded {
        request_id: u64,
        width: usize,
        height: usize,
        pixels: Vec<egui::Color32>,
    },
    PreviewImageFailed {
        request_id: u64,
        reason: String,
    },
    #[allow(dead_code)]
    UsageRefreshed(UsageInfo),
    TestConnectionResult(Result<String, String>),
}

// ---------------------------------------------------------------------------
// Per-operation form state
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct OpParams {
    thumbnail_format: String,
    thumbnail_width: String,
    thumbnail_height: String,
    thumbnail_time: String,

    transcode_format: String,

    trim_start: String,
    trim_duration: String,

    gif_start: String,
    gif_duration: String,
    gif_fps: String,
    gif_width: String,

    poster_timestamp: String,

    waveform_samples: String,

    normalize_loudness: String,
    normalize_format: String,

    convert_audio_format: String,
    convert_audio_bitrate: String,

    optimize_width: String,
    optimize_height: String,
    optimize_quality: String,

    convert_image_format: String,
}

impl Default for OpParams {
    fn default() -> Self {
        Self {
            thumbnail_format: "jpg".into(),
            thumbnail_width: "320".into(),
            thumbnail_height: "180".into(),
            thumbnail_time: String::new(),

            transcode_format: "mp4".into(),

            trim_start: "0".into(),
            trim_duration: "10".into(),

            gif_start: "0".into(),
            gif_duration: "3".into(),
            gif_fps: String::new(),
            gif_width: String::new(),

            poster_timestamp: "5.0".into(),

            waveform_samples: String::new(),

            normalize_loudness: "-16".into(),
            normalize_format: "auto".into(),

            convert_audio_format: "mp3".into(),
            convert_audio_bitrate: "192k".into(),

            optimize_width: String::new(),
            optimize_height: String::new(),
            optimize_quality: "85".into(),

            convert_image_format: "webp".into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Job filter
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Default)]
enum JobStatusFilter {
    #[default]
    All,
    Active,
    Done,
    Failed,
}

impl JobStatusFilter {
    fn label(&self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Active",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }

    fn matches(&self, job: &Job) -> bool {
        match self {
            Self::All => true,
            Self::Active => !job.state.is_terminal(),
            Self::Done => matches!(job.state, JobState::Completed),
            Self::Failed => matches!(job.state, JobState::Failed(_)),
        }
    }
}

// ---------------------------------------------------------------------------
// Status bar message
// ---------------------------------------------------------------------------

struct StatusMsg {
    text: String,
    is_error: bool,
    shown_at: Instant,
}

impl StatusMsg {
    fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
            shown_at: Instant::now(),
        }
    }
    fn err(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
            shown_at: Instant::now(),
        }
    }
    fn expired(&self) -> bool {
        self.shown_at.elapsed().as_secs() > 8
    }
}

// ---------------------------------------------------------------------------
// Pending batch queue — items waiting for a server-side slot to open
// ---------------------------------------------------------------------------

struct PendingBatchItem {
    file: PathBuf,
    op_name: String,
    endpoint: String,
    params: HashMap<String, String>,
    output_ext: String,
    batch_tag: u64,
}

// ---------------------------------------------------------------------------
// File metadata
// ---------------------------------------------------------------------------

struct FileInfo {
    size_bytes: u64,
    image_dims: Option<(u32, u32)>,
}

impl FileInfo {
    fn from_path(path: &std::path::Path) -> Self {
        let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let image_dims = image::image_dimensions(path).ok();
        Self {
            size_bytes,
            image_dims,
        }
    }

    fn size_mb(&self) -> f64 {
        self.size_bytes as f64 / 1_048_576.0
    }

    fn size_display(&self) -> String {
        let b = self.size_bytes;
        if b < 1024 {
            format!("{} B", b)
        } else if b < 1_048_576 {
            format!("{:.1} KB", b as f64 / 1024.0)
        } else {
            format!("{:.1} MB", self.size_mb())
        }
    }
}

fn file_type_icon(path: &std::path::Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "avi" | "mkv" | "webm" | "flv" | "wmv" | "m4v" => "▶",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "opus" => "♪",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tiff" | "heic" | "avif" => "◻",
        "pdf" => "📄",
        _ => "·",
    }
}

// ---------------------------------------------------------------------------
// File browser entry
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct FsEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: Option<u64>,
}

// ---------------------------------------------------------------------------
// Main App
// ---------------------------------------------------------------------------

pub struct RendriftApp {
    settings: Settings,
    settings_temp: Settings,
    show_settings: bool,

    selected_op: Operation,
    prev_op: Operation,
    params: OpParams,
    selected_file: Option<PathBuf>,
    file_info: Option<FileInfo>,
    file_pick_pending: bool,
    output_dir_pick_pending: bool,

    folder_path: Option<PathBuf>,
    folder_files: Vec<PathBuf>,
    folder_pick_pending: bool,
    folder_too_large: bool,

    jobs: Vec<Job>,
    usage: Option<UsageInfo>,
    usage_details: Option<UsageDetailsInfo>,
    billing_info: Option<BillingInfo>,
    api_key_list: Vec<KeyInfo>,
    status: Option<StatusMsg>,
    onboarding_key_input: String,
    onboarding_connecting: bool,
    onboarding_error: Option<String>,

    // Windows
    show_usage_window: bool,
    show_profiles_window: bool,
    /// Path of an output file to preview in-app (shown in a modal window)
    preview_file: Option<PathBuf>,
    /// Texture handle for the currently previewed output file
    preview_file_texture: Option<egui::TextureHandle>,
    preview_loading: bool,
    preview_load_failed: bool,
    preview_load_error: Option<String>,
    preview_request_id: u64,

    // Key rotation
    rotating_key: bool,
    show_rotate_confirm: bool,
    rotation_pending_key_id: Option<String>,

    // Test connection
    testing_connection: bool,
    test_connection_result: Option<Result<String, String>>,

    // Batch tracking: (batch_id, done, total)
    batch_counter: u64,
    batch_active: Option<(u64, usize, usize)>,

    // Pending queue for server-rate-aware batch submission
    pending_batch: std::collections::VecDeque<PendingBatchItem>,
    pending_batch_submits: usize,

    // Job panel state
    job_filter: String,
    job_status_filter: JobStatusFilter,

    // Image previews: job_id → TextureHandle
    preview_textures: HashMap<String, egui::TextureHandle>,
    // Jobs for which we've already spawned a preview load
    preview_requested: std::collections::HashSet<String>,
    preview_failed: std::collections::HashSet<String>,

    // Rate-limiting
    last_usage_fetch: Option<Instant>,

    // Drag-drop highlight
    drag_over: bool,

    // Profile editor temp state
    profile_edit_name: String,
    profile_edit_key: String,
    profile_edit_url: String,

    // File browser side panel
    fb_dir: PathBuf,
    fb_entries: Vec<FsEntry>,
    fb_filter_op: bool,
    fb_at_drives: bool,

    // Cancelled job IDs (local cancel — stops polling)
    cancelled_jobs: std::collections::HashSet<String>,

    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
}

impl RendriftApp {
    fn system_dark(ctx: &egui::Context) -> bool {
        ctx.system_theme()
            .map(|theme| theme == egui::Theme::Dark)
            .unwrap_or(true)
    }

    fn theme_is_dark(theme_mode: &ThemeMode, ctx: &egui::Context) -> bool {
        match theme_mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => Self::system_dark(ctx),
        }
    }

    fn apply_theme(ctx: &egui::Context, theme_mode: &ThemeMode) {
        theme::set_dark(Self::theme_is_dark(theme_mode, ctx));
        ctx.set_visuals(theme::rendrift_visuals());
    }

    pub fn new(cc: &eframe::CreationContext) -> Self {
        setup_fonts(&cc.egui_ctx);

        let (tx, rx) = mpsc::channel();
        let settings = Settings::load();
        let settings_temp = settings.clone();
        Self::apply_theme(&cc.egui_ctx, &settings.theme_mode);
        let jobs = load_jobs();

        let mut app = Self {
            settings_temp,
            show_settings: false,
            selected_op: Operation::Thumbnail,
            prev_op: Operation::Thumbnail,
            params: OpParams::default(),
            selected_file: None,
            file_info: None,
            file_pick_pending: false,
            output_dir_pick_pending: false,
            folder_path: None,
            folder_files: Vec::new(),
            folder_pick_pending: false,
            folder_too_large: false,
            usage: None,
            usage_details: None,
            billing_info: None,
            api_key_list: Vec::new(),
            status: None,
            onboarding_key_input: String::new(),
            onboarding_connecting: false,
            onboarding_error: None,
            show_usage_window: false,
            show_profiles_window: false,
            preview_file: None,
            preview_file_texture: None,
            preview_loading: false,
            preview_load_failed: false,
            preview_load_error: None,
            preview_request_id: 0,
            rotating_key: false,
            show_rotate_confirm: false,
            rotation_pending_key_id: None,
            testing_connection: false,
            test_connection_result: None,
            batch_counter: 0,
            batch_active: None,
            pending_batch: std::collections::VecDeque::new(),
            pending_batch_submits: 0,
            job_filter: String::new(),
            job_status_filter: JobStatusFilter::All,
            preview_textures: HashMap::new(),
            preview_requested: std::collections::HashSet::new(),
            preview_failed: std::collections::HashSet::new(),
            last_usage_fetch: None,
            drag_over: false,
            profile_edit_name: String::new(),
            profile_edit_key: String::new(),
            profile_edit_url: "https://rendrift.io".to_string(),
            fb_dir: dirs::document_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| PathBuf::from(".")),
            fb_entries: Vec::new(),
            fb_filter_op: true,
            fb_at_drives: false,
            cancelled_jobs: std::collections::HashSet::new(),
            tx: tx.clone(),
            rx,
            ctx: cc.egui_ctx.clone(),
            jobs,
            settings,
        };

        if !app.settings.api_key.is_empty() {
            app.spawn_fetch_usage();
            app.spawn_fetch_billing();
        }
        app.refresh_fb_entries();

        app
    }

    // -----------------------------------------------------------------------
    // Async spawners
    // -----------------------------------------------------------------------

    /// Max concurrent jobs / polls allowed by the current plan.
    fn concurrency_limit(&self) -> usize {
        self.billing_info
            .as_ref()
            .map(|b| b.quota.max_concurrent_jobs as usize)
            .unwrap_or(2) // conservative default (free plan)
    }

    /// Fetch usage at most once per 60 seconds.
    fn spawn_fetch_usage(&mut self) {
        const MIN_INTERVAL_SECS: u64 = 60;
        if let Some(last) = self.last_usage_fetch {
            if last.elapsed().as_secs() < MIN_INTERVAL_SECS {
                return;
            }
        }
        self.last_usage_fetch = Some(Instant::now());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            match api::get_usage(&base_url, &api_key).await {
                Ok(info) => {
                    let _ = tx.send(Msg::Usage(info));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Error(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn refresh_rotation_pending_key(&mut self) {
        self.rotation_pending_key_id = None;
        let key = self.settings.api_key.as_str();
        if key.len() < 8 {
            return;
        }

        let preview_start = first_chars(key, 4);
        let preview_end = last_chars(key, 4);
        self.rotation_pending_key_id = self
            .api_key_list
            .iter()
            .find(|ki| {
                ki.key_preview.starts_with(&preview_start) && ki.key_preview.ends_with(&preview_end)
            })
            .map(|ki| ki.id.clone());
    }

    fn spawn_fetch_usage_details(&self) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            match api::get_usage_details(&base_url, &api_key).await {
                Ok(info) => {
                    let _ = tx.send(Msg::UsageDetails(info));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Error(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_fetch_billing(&self) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            if let Ok(info) = api::get_billing_info(&base_url, &api_key).await {
                let _ = tx.send(Msg::BillingInfo(info));
                ctx.request_repaint();
            }
        });
    }

    fn spawn_list_api_keys(&self) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            if let Ok(keys) = api::list_api_keys(&base_url, &api_key).await {
                let _ = tx.send(Msg::ApiKeys(keys));
                ctx.request_repaint();
            }
        });
    }

    fn spawn_rotate_key(&self, key_id: String) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            match api::rotate_api_key(&base_url, &api_key, &key_id).await {
                Ok(new_key) => {
                    let _ = tx.send(Msg::KeyRotated(new_key));
                }
                Err(e) => {
                    let _ = tx.send(Msg::RotationError(format!("Key rotation failed: {e}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_test_connection(&mut self, key: String) {
        self.testing_connection = true;
        self.test_connection_result = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let base_url = self.settings.api_base();
        tokio::spawn(async move {
            let result = match api::get_billing_info(&base_url, &key).await {
                Ok(info) => Ok(format!(
                    "Connected! Plan: {} · {} ops/month",
                    info.plan, info.quota.operations
                )),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(Msg::TestConnectionResult(result));
            ctx.request_repaint();
        });
    }

    fn spawn_load_preview(&self, job_id: String, path: PathBuf) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        tokio::spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let cursor = std::io::Cursor::new(bytes);
                let reader = image::ImageReader::new(cursor)
                    .with_guessed_format()
                    .map_err(|e| e.to_string())?;
                let img = reader.decode().map_err(|e| e.to_string())?;
                let img = img.thumbnail(200, 200);
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let pixels: Vec<egui::Color32> = rgba
                    .pixels()
                    .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                    .collect();
                Ok::<_, String>((w as usize, h as usize, pixels))
            })
            .await;
            match loaded {
                Ok(Ok((width, height, pixels))) => {
                    let _ = tx.send(Msg::ImageLoaded {
                        job_id,
                        width,
                        height,
                        pixels,
                    });
                }
                _ => {
                    let _ = tx.send(Msg::ImageLoadFailed { job_id });
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_load_preview_window(&self, path: PathBuf, request_id: u64) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let cursor = std::io::Cursor::new(bytes);
                let reader = image::ImageReader::new(cursor)
                    .with_guessed_format()
                    .map_err(|e| e.to_string())?;
                let img = reader.decode().map_err(|e| e.to_string())?;
                let img = img.thumbnail(2048, 2048);
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let pixels: Vec<egui::Color32> = rgba
                    .pixels()
                    .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                    .collect();
                Ok::<_, String>((w as usize, h as usize, pixels))
            })
            .await;
            match result {
                Ok(Ok((width, height, pixels))) => {
                    let _ = tx.send(Msg::PreviewImageLoaded {
                        request_id,
                        width,
                        height,
                        pixels,
                    });
                }
                Ok(Err(e)) => {
                    let _ = tx.send(Msg::PreviewImageFailed {
                        request_id,
                        reason: e,
                    });
                }
                Err(e) => {
                    let _ = tx.send(Msg::PreviewImageFailed {
                        request_id,
                        reason: e.to_string(),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    // -----------------------------------------------------------------------
    // Message processing
    // -----------------------------------------------------------------------

    fn process_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::JobSubmitted {
                    job_id,
                    operation,
                    file_name,
                    output_ext,
                    source_path,
                    batch_tag,
                } => {
                    if batch_tag.is_some() {
                        self.pending_batch_submits = self.pending_batch_submits.saturating_sub(1);
                    }
                    let mut job = Job::new(
                        job_id,
                        operation,
                        file_name.clone(),
                        output_ext,
                        source_path.clone(),
                    );
                    job.batch_tag = batch_tag;
                    self.jobs.push(job);
                    save_jobs(&self.jobs);
                    self.status = Some(StatusMsg::ok("File queued for processing"));
                    // Push to recent files
                    if let Some(p) = source_path {
                        self.settings.push_recent(p);
                        self.settings.save();
                    }
                }
                Msg::JobStatus {
                    job_id,
                    status,
                    error,
                } => {
                    let mut auto_save_info: Option<(String, String, PathBuf)> = None;
                    let mut needs_save = false;
                    let mut batch_completed: Option<u64> = None;

                    if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
                        job.poll_in_flight = false;
                        if !job.state.is_terminal() {
                            job.state = JobState::from_api(&status, error.as_deref());
                            job.last_polled = Some(Instant::now());
                            if job.state.is_terminal() {
                                needs_save = true;
                                batch_completed = job.batch_tag;
                                if matches!(job.state, JobState::Completed) && !job.downloaded {
                                    if self.settings.auto_save {
                                        if let Some(ref src) = job.source_path {
                                            auto_save_info = Some((
                                                job.id.clone(),
                                                job.output_ext.clone(),
                                                src.clone(),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if needs_save {
                        save_jobs(&self.jobs);
                    }
                    // Update batch progress and feed the next queued item.
                    // Both Completed AND Failed free a server slot.
                    if let Some(btag) = batch_completed {
                        if let Some(ref mut active) = self.batch_active {
                            if active.0 == btag {
                                active.1 += 1;
                            }
                        }
                    }
                    if needs_save {
                        // Any terminal state freed a server slot — try to submit next item.
                        self.drain_pending_batch();
                    }
                    if let Some((jid, ext, src)) = auto_save_info {
                        self.auto_save_job(&jid, &ext, &src);
                    }
                }
                Msg::DownloadDone {
                    job_id,
                    path,
                    notify_text,
                } => {
                    if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
                        job.downloaded = true;
                        job.saved_path = Some(path.clone());
                        save_jobs(&self.jobs);
                    }
                    self.status = Some(StatusMsg::ok(format!("Saved → {}", path.display())));

                    // Auto-preview images in-app on save
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    let is_image = matches!(
                        ext.as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "tiff" | "tif"
                    );
                    if is_image {
                        self.preview_request_id += 1;
                        self.preview_file = Some(path.clone());
                        self.preview_file_texture = None;
                        self.preview_loading = false;
                        self.preview_load_failed = false;
                        self.preview_load_error = None;
                    }

                    // OS notification (notify only — preview is shown in-app)
                    if self.settings.notify_on_complete {
                        if let Some(text) = notify_text {
                            std::thread::spawn(move || {
                                let _ = notify_rust::Notification::new()
                                    .summary("Rendrift")
                                    .body(&text)
                                    .show();
                            });
                        }
                    }
                }
                Msg::DownloadError { error, .. } => {
                    self.status = Some(StatusMsg::err(format!("Download failed: {error}")));
                }
                Msg::Usage(info) | Msg::UsageRefreshed(info) => {
                    self.usage = Some(info);
                    if self.onboarding_connecting {
                        self.onboarding_connecting = false;
                        self.onboarding_error = None;
                        self.spawn_fetch_billing();
                    }
                }
                Msg::UsageDetails(info) => {
                    self.usage = Some(UsageInfo {
                        plan: info.plan.clone(),
                        usage_this_month: info.usage_this_month,
                        limit: info.limit,
                        remaining: info.remaining,
                        reset_at: info.reset_at.clone(),
                    });
                    self.usage_details = Some(info);
                }
                Msg::BillingInfo(info) => {
                    self.billing_info = Some(info);
                    self.refresh_folder_size_warning();
                }
                Msg::ApiKeys(keys) => {
                    self.api_key_list = keys;
                    self.refresh_rotation_pending_key();
                }
                Msg::KeyRotated(new_key) => {
                    self.settings.api_key = new_key.clone();
                    self.settings_temp.api_key = new_key;
                    self.settings.save();
                    self.rotating_key = false;
                    self.rotation_pending_key_id = None;
                    self.last_usage_fetch = None;
                    self.usage = None;
                    self.usage_details = None;
                    self.status = Some(StatusMsg::ok("Account key rotated. New key saved."));
                    self.spawn_fetch_usage();
                    self.spawn_list_api_keys();
                }
                Msg::RotationError(error) => {
                    self.rotating_key = false;
                    self.status = Some(StatusMsg::err(error));
                }
                Msg::BatchSubmitFailed { batch_tag, error } => {
                    self.pending_batch_submits = self.pending_batch_submits.saturating_sub(1);
                    self.status = Some(StatusMsg::err(error));
                    if let Some(ref mut active) = self.batch_active {
                        if active.0 == batch_tag {
                            active.1 += 1;
                        }
                    }
                    self.drain_pending_batch();
                }
                Msg::JobPollError { job_id } => {
                    if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
                        job.poll_in_flight = false;
                        job.last_polled = Some(Instant::now());
                    }
                }
                Msg::Error(e) => {
                    let friendly = api::friendly_error_message(&e);
                    if self.onboarding_connecting {
                        self.onboarding_connecting = false;
                        self.onboarding_error = Some(friendly.clone());
                        self.settings.api_key.clear();
                        self.settings.save();
                        self.settings_temp.api_key.clear();
                        self.usage = None;
                        self.usage_details = None;
                        self.status = Some(StatusMsg::err(&friendly));
                    } else {
                        self.status = Some(StatusMsg::err(friendly));
                    }
                    // Submission error may have freed a pending batch slot.
                    self.drain_pending_batch();
                }
                Msg::FilePicked(path) => {
                    self.file_pick_pending = false;
                    if let Some(path) = path {
                        self.apply_selected_file(path);
                    }
                }
                Msg::FolderPicked(path) => {
                    self.folder_pick_pending = false;
                    if let Some(path) = path {
                        self.folder_path = Some(path);
                        self.selected_file = None;
                        self.file_info = None;
                        self.params.optimize_width.clear();
                        self.params.optimize_height.clear();
                        self.rescan_folder();
                    }
                }
                Msg::OutputDirPicked(path) => {
                    self.output_dir_pick_pending = false;
                    if let Some(path) = path {
                        self.settings_temp.default_output_dir = Some(path);
                    }
                }
                Msg::ImageLoaded {
                    job_id,
                    width,
                    height,
                    pixels,
                } => {
                    let img = egui::ColorImage {
                        size: [width, height],
                        pixels,
                        source_size: egui::Vec2::new(width as f32, height as f32),
                    };
                    let handle = self.ctx.load_texture(
                        format!("preview_{job_id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.preview_failed.remove(&job_id);
                    self.preview_requested.insert(job_id.clone());
                    self.preview_textures.insert(job_id, handle);
                }
                Msg::ImageLoadFailed { job_id } => {
                    self.preview_failed.insert(job_id.clone());
                    self.preview_textures.remove(&job_id);
                }
                Msg::PreviewImageLoaded {
                    request_id,
                    width,
                    height,
                    pixels,
                } => {
                    if request_id != self.preview_request_id {
                        continue;
                    }
                    let color_img = egui::ColorImage {
                        size: [width, height],
                        pixels,
                        source_size: egui::Vec2::new(width as f32, height as f32),
                    };
                    self.preview_file_texture = Some(self.ctx.load_texture(
                        "preview_window",
                        color_img,
                        egui::TextureOptions::LINEAR,
                    ));
                    self.preview_loading = false;
                    self.preview_load_failed = false;
                    self.preview_load_error = None;
                }
                Msg::PreviewImageFailed { request_id, reason } => {
                    if request_id != self.preview_request_id {
                        continue;
                    }
                    self.preview_file_texture = None;
                    self.preview_loading = false;
                    self.preview_load_failed = true;
                    self.preview_load_error = Some(reason);
                }
                Msg::TestConnectionResult(result) => {
                    self.testing_connection = false;
                    self.test_connection_result = Some(result);
                }
            }
        }
        if let Some(ref s) = self.status {
            if s.expired() {
                self.status = None;
            }
        }
    }

    fn poll_active_jobs(&mut self) {
        let limit = self.concurrency_limit();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();

        // Mark cancelled jobs as terminal so they stop polling
        for job in self.jobs.iter_mut() {
            if self.cancelled_jobs.contains(&job.id) && !job.state.is_terminal() {
                job.state = JobState::Cancelled;
            }
        }

        // Count polls already in flight — don't exceed plan's concurrency limit
        let in_flight = self.jobs.iter().filter(|j| j.poll_in_flight).count();
        let mut slots = limit.saturating_sub(in_flight);

        for job in self.jobs.iter_mut() {
            if slots == 0 {
                break;
            }
            if !job.needs_poll() {
                continue;
            }
            job.poll_in_flight = true;
            job.last_polled = Some(Instant::now());
            slots -= 1;
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            let api_key = api_key.clone();
            let base_url = base_url.clone();
            let job_id = job.id.clone();
            tokio::spawn(async move {
                match api::get_job_status(&base_url, &api_key, &job_id).await {
                    Ok(s) => {
                        let _ = tx.send(Msg::JobStatus {
                            job_id,
                            status: s.status,
                            error: s.error,
                        });
                    }
                    Err(_) => {
                        let _ = tx.send(Msg::JobPollError { job_id });
                    }
                }
                ctx.request_repaint();
            });
        }
    }

    fn refresh_folder_size_warning(&mut self) {
        self.folder_too_large = self
            .billing_info
            .as_ref()
            .map(|b| {
                self.folder_files.iter().any(|path| {
                    std::fs::metadata(path)
                        .map(|m| m.len() as f64 / 1_048_576.0 > b.quota.max_file_mb as f64)
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
    }

    fn rescan_folder(&mut self) {
        let Some(ref path) = self.folder_path else {
            self.folder_files.clear();
            self.folder_too_large = false;
            return;
        };
        let path = path.clone();
        let exts: Vec<String> = self
            .selected_op
            .info()
            .file_filter
            .1
            .iter()
            .map(|e| e.to_lowercase())
            .collect();
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                        if exts.contains(&ext.to_lowercase()) {
                            files.push(p);
                        }
                    }
                }
            }
        }
        files.sort();
        self.folder_files = files;
        self.refresh_folder_size_warning();
    }

    fn pick_folder(&mut self) {
        if self.folder_pick_pending {
            return;
        }
        self.folder_pick_pending = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        tokio::spawn(async move {
            let picked = rfd::AsyncFileDialog::new().pick_folder().await;
            let path = picked.map(|h| h.path().to_path_buf());
            let _ = tx.send(Msg::FolderPicked(path));
            ctx.request_repaint();
        });
    }

    /// Use the file browser's current directory as the batch-folder source.
    fn select_current_dir_as_batch(&mut self) {
        let path = self.fb_dir.clone();
        self.folder_path = Some(path);
        self.selected_file = None;
        self.file_info = None;
        self.params.optimize_width.clear();
        self.params.optimize_height.clear();
        self.rescan_folder();
    }

    fn pick_output_dir(&mut self) {
        if self.output_dir_pick_pending {
            return;
        }
        self.output_dir_pick_pending = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        tokio::spawn(async move {
            let picked = rfd::AsyncFileDialog::new()
                .set_title("Select Default Output Directory")
                .pick_folder()
                .await;
            let path = picked.map(|h| h.path().to_path_buf());
            let _ = tx.send(Msg::OutputDirPicked(path));
            ctx.request_repaint();
        });
    }

    // -----------------------------------------------------------------------
    // File browser side panel
    // -----------------------------------------------------------------------

    fn refresh_fb_entries(&mut self) {
        let mut entries = Vec::new();
        if let Ok(read) = std::fs::read_dir(&self.fb_dir) {
            for entry in read.flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if name.starts_with('.') {
                    continue;
                }
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = if !is_dir { meta.map(|m| m.len()) } else { None };
                entries.push(FsEntry { path, name, is_dir, size });
            }
        }
        entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        });
        self.fb_entries = entries;
    }

    fn render_file_browser_panel(&mut self, ui: &mut Ui) {
        // ── Header ──────────────────────────────────────────────
        ui.horizontal(|ui| {
            ui.label(RichText::new("Browse Files").strong().small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Checkbox::without_text(&mut self.fb_filter_op))
                    .on_hover_text("Only show compatible files for the selected operation");
                ui.label(RichText::new("Compatible only").size(9.0).color(theme::text_dim()));
            });
        });
        ui.separator();

        // ── Quick access strip ───────────────────────────────────
        ui.horizontal_wrapped(|ui| {
            let places: &[(&str, fn() -> Option<PathBuf>)] = &[
                ("Home", dirs::home_dir as fn() -> Option<PathBuf>),
                ("Desktop", dirs::desktop_dir),
                ("Docs", dirs::document_dir),
                ("Downloads", dirs::download_dir),
            ];
            let mut quick_nav: Option<PathBuf> = None;
            for (label, get_path) in places {
                if let Some(path) = get_path() {
                    let active = !self.fb_at_drives && self.fb_dir == path;
                    let btn = egui::Button::new(
                        RichText::new(*label)
                            .size(10.0)
                            .color(if active { theme::BRAND_LIGHT } else { theme::text_muted() }),
                    )
                    .fill(if active { theme::surface2() } else { egui::Color32::TRANSPARENT })
                    .corner_radius(4);
                    if ui.add(btn).clicked() {
                        quick_nav = Some(path);
                    }
                }
            }
            if let Some(path) = quick_nav {
                self.fb_dir = path;
                self.fb_at_drives = false;
                self.refresh_fb_entries();
            }
        });
        ui.add_space(2.0);
        ui.separator();

        // ── Breadcrumb bar (truncated, no scrollbar) ─────────────
        {
            let at_drives = self.fb_at_drives;
            let fb_dir = self.fb_dir.clone();
            let mut crumb_nav: Option<PathBuf> = None;
            let mut go_to_drives = false;

            ui.horizontal(|ui| {
                // "Drives" button → shows all drives
                let pc_btn = egui::Button::new(
                    RichText::new("Drives")
                        .size(10.0)
                        .color(if at_drives { theme::BRAND_LIGHT } else { theme::text_muted() }),
                )
                .fill(egui::Color32::TRANSPARENT)
                .corner_radius(3);
                if ui.add(pc_btn).on_hover_text("Show all drives").clicked() {
                    go_to_drives = true;
                }

                if !at_drives {
                    // Build all crumbs, then show only the last 3
                    let mut acc = PathBuf::new();
                    let mut crumbs: Vec<(PathBuf, String)> = vec![];
                    for comp in fb_dir.components() {
                        acc.push(comp);
                        let label = acc
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(acc.to_str().unwrap_or(""))
                            .to_string();
                        crumbs.push((acc.clone(), label));
                    }

                    let max_visible = 3usize;
                    let start = crumbs.len().saturating_sub(max_visible);
                    if start > 0 {
                        ui.label(RichText::new("›").size(10.0).color(theme::text_dim()));
                        let ellipsis_path = crumbs[start.saturating_sub(1)].0.clone();
                        let hover = ellipsis_path.to_string_lossy().to_string();
                        let ellipsis_btn = egui::Button::new(
                            RichText::new("…").size(11.0).color(theme::text_dim()),
                        )
                        .fill(egui::Color32::TRANSPARENT)
                        .corner_radius(3);
                        if ui.add(ellipsis_btn).on_hover_text(hover).clicked() {
                            crumb_nav = Some(ellipsis_path);
                        }
                    }

                    let visible = &crumbs[start..];
                    for (i, (crumb_path, label)) in visible.iter().enumerate() {
                        ui.label(RichText::new("›").size(10.0).color(theme::text_dim()));
                        let is_last = i == visible.len() - 1;
                        if is_last {
                            ui.label(
                                RichText::new(label).size(11.0).strong().color(theme::text()),
                            );
                        } else {
                            let btn = egui::Button::new(
                                RichText::new(label).size(11.0).color(theme::text_muted()),
                            )
                            .fill(egui::Color32::TRANSPARENT)
                            .corner_radius(3);
                            if ui.add(btn).clicked() {
                                crumb_nav = Some(crumb_path.clone());
                            }
                        }
                    }
                }
            });

            if go_to_drives {
                self.fb_at_drives = true;
            }
            if let Some(path) = crumb_nav {
                self.fb_dir = path;
                self.fb_at_drives = false;
                self.refresh_fb_entries();
            }
        }
        ui.separator();

        // ── Compute extension filter ─────────────────────────────
        let filter_exts: Vec<String> = if self.fb_filter_op {
            self.selected_op
                .info()
                .file_filter
                .1
                .iter()
                .map(|s| s.to_lowercase())
                .collect()
        } else {
            vec![]
        };
        let any_filter = !filter_exts.is_empty() && !filter_exts.contains(&"*".to_string());

        // ── Scrollable listing ───────────────────────────────────
        let at_drives = self.fb_at_drives;
        let entries = self.fb_entries.clone();
        let selected_file = self.selected_file.clone();
        let mut navigate_to: Option<PathBuf> = None;
        let mut goto_drives = false;
        let mut select_file: Option<PathBuf> = None;
        let mut use_as_batch = false;

        egui::ScrollArea::vertical()
            .id_salt("fb_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());

                if at_drives {
                    // ── Drive list ───────────────────────────────
                    for drive in &system_drives() {
                        let label = drive.to_str().unwrap_or("?");
                        let row = ui.selectable_label(
                            false,
                            RichText::new(format!("> {label}"))
                                .size(12.0)
                                .color(theme::text())
                                .strong(),
                        );
                        if row.clicked() {
                            navigate_to = Some(drive.clone());
                        }
                    }
                } else {
                    // ── Directory contents ───────────────────────

                    // ".." go-up entry at top
                    let current = self.fb_dir.clone();
                    if let Some(parent) = current.parent() {
                        let row = ui.selectable_label(
                            false,
                            RichText::new("..").size(11.0).color(theme::text_muted()),
                        );
                        if row.clicked() {
                            navigate_to = Some(parent.to_path_buf());
                        }
                    } else {
                        // At drive root — ".." goes to drives list
                        if ui
                            .selectable_label(
                                false,
                                RichText::new("..").size(11.0).color(theme::text_muted()),
                            )
                            .clicked()
                        {
                            goto_drives = true;
                        }
                    }

                    for entry in &entries {
                        if !entry.is_dir && any_filter {
                            let ext = entry
                                .path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_lowercase();
                            if !filter_exts.contains(&ext) {
                                continue;
                            }
                        }
                        let is_sel = !entry.is_dir
                            && selected_file.as_deref() == Some(entry.path.as_path());
                        let name_color = if is_sel {
                            theme::BRAND_LIGHT
                        } else if entry.is_dir {
                            theme::text()
                        } else {
                            theme::text_muted()
                        };
                        let display_text = if entry.is_dir {
                            format!("> {}", entry.name)
                        } else {
                            let icon = file_type_icon(&entry.path);
                            format!("{} {}", icon, entry.name)
                        };
                        let text = if entry.is_dir {
                            RichText::new(display_text)
                                .size(12.0)
                                .color(name_color)
                                .strong()
                        } else {
                            RichText::new(display_text).size(11.0).color(name_color)
                        };
                        let row = ui.selectable_label(is_sel, text);
                        if !entry.is_dir {
                            if let Some(sz) = entry.size {
                                row.clone().on_hover_text(format_bytes(sz));
                            }
                        }
                        if row.clicked() {
                            if entry.is_dir {
                                navigate_to = Some(entry.path.clone());
                            } else {
                                select_file = Some(entry.path.clone());
                            }
                        }
                    }
                }
            });

        if goto_drives {
            self.fb_at_drives = true;
        }
        if let Some(path) = navigate_to {
            self.fb_dir = path.clone();
            self.fb_at_drives = false;
            self.refresh_fb_entries();
        }

        // ── Footer: status + batch action ──────────────────────────
        ui.separator();
        ui.horizontal(|ui| {
            // Current selection indicator
            if let Some(ref f) = self.selected_file.clone() {
                let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                ui.label(
                    RichText::new(format!("✓ {name}"))
                        .size(10.0)
                        .color(theme::BRAND_LIGHT),
                )
                .on_hover_text(f.display().to_string());
            } else if let Some(ref fp) = self.folder_path.clone() {
                let name = fp.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                let count = self.folder_files.len();
                ui.label(
                    RichText::new(format!("Batch: {name}/ ({count})"))
                        .size(10.0)
                        .color(theme::BRAND_LIGHT),
                );
            } else {
                ui.label(
                    RichText::new("Click a file to select it")
                        .size(10.0)
                        .color(theme::text_dim()),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.fb_at_drives {
                    let batch_btn = egui::Button::new(
                        RichText::new("Batch folder").size(10.0).color(theme::ON_BRAND),
                    )
                    .fill(theme::BRAND)
                    .corner_radius(4);
                    if ui
                        .add(batch_btn)
                        .on_hover_text("Use current folder for batch processing all matching files")
                        .clicked()
                    {
                        use_as_batch = true;
                    }
                }
            });
        });

        if let Some(path) = select_file {
            self.set_file_from_drop(path);
        }
        if use_as_batch {
            self.select_current_dir_as_batch();
        }
    }

    fn submit_folder_jobs(&mut self) {
        if self.folder_files.is_empty() || self.settings.api_key.is_empty() {
            return;
        }
        if let Some((_, done, total)) = self.batch_active {
            if done < total || self.pending_batch_submits > 0 {
                self.status = Some(StatusMsg::err("Wait for the current batch to finish first"));
                return;
            }
        }
        let files = self.folder_files.clone();
        let n = files.len();
        let (params, format_out) = self.build_params();
        let op = self.selected_op.clone();
        let op_name = op.display().to_string();
        let endpoint = op.endpoint().to_string();

        self.batch_counter += 1;
        let batch_tag = self.batch_counter;
        self.batch_active = Some((batch_tag, 0, n));

        // Enqueue all files; drain_pending_batch() will submit up to the plan limit.
        for file in files {
            let file_ext = file
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_string());
            let output_ext = op.suggested_extension(
                if format_out.is_empty() {
                    None
                } else {
                    Some(&format_out)
                },
                file_ext.as_deref(),
            );
            self.pending_batch.push_back(PendingBatchItem {
                file,
                op_name: op_name.clone(),
                endpoint: endpoint.clone(),
                params: params.clone(),
                output_ext,
                batch_tag,
            });
        }

        self.drain_pending_batch();
    }

    /// Submit pending batch items into any free server-side concurrency slots.
    /// Counts active (non-terminal) jobs to stay within the plan's concurrent job limit.
    fn drain_pending_batch(&mut self) {
        if self.pending_batch.is_empty() {
            return;
        }

        let limit = self.concurrency_limit();
        let active = self.jobs.iter().filter(|j| !j.state.is_terminal()).count();
        let occupied = active + self.pending_batch_submits;
        let slots = limit.saturating_sub(occupied);

        for _ in 0..slots {
            let Some(item) = self.pending_batch.pop_front() else {
                break;
            };

            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            let api_key = self.settings.api_key.clone();
            let base_url = self.settings.api_base();

            let PendingBatchItem {
                file,
                op_name,
                endpoint,
                params,
                output_ext,
                batch_tag,
            } = item;
            let file_name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .to_string();
            self.pending_batch_submits += 1;

            tokio::spawn(async move {
                match api::submit_job(&base_url, &api_key, &endpoint, &file, params).await {
                    Ok(job_id) => {
                        let _ = tx.send(Msg::JobSubmitted {
                            job_id,
                            operation: op_name,
                            file_name,
                            output_ext,
                            source_path: Some(file),
                            batch_tag: Some(batch_tag),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::BatchSubmitFailed {
                            batch_tag,
                            error: format!("{file_name}: {e}"),
                        });
                    }
                }
                ctx.request_repaint();
            });
        }
    }

    // -----------------------------------------------------------------------
    // Submit
    // -----------------------------------------------------------------------

    fn build_params(&self) -> (HashMap<String, String>, String) {
        let mut p: HashMap<String, String> = HashMap::new();
        let format_out;
        match &self.selected_op {
            Operation::Thumbnail => {
                p.insert("format".into(), self.params.thumbnail_format.clone());
                insert_if_nonempty(&mut p, "width", &self.params.thumbnail_width);
                insert_if_nonempty(&mut p, "height", &self.params.thumbnail_height);
                insert_if_nonempty(&mut p, "time_secs", &self.params.thumbnail_time);
                format_out = self.params.thumbnail_format.clone();
            }
            Operation::TranscodeVideo => {
                p.insert("format".into(), self.params.transcode_format.clone());
                format_out = self.params.transcode_format.clone();
            }
            Operation::Trim => {
                p.insert("start".into(), self.params.trim_start.clone());
                p.insert("duration".into(), self.params.trim_duration.clone());
                format_out = String::new();
            }
            Operation::Gif => {
                p.insert("start".into(), self.params.gif_start.clone());
                p.insert("duration".into(), self.params.gif_duration.clone());
                insert_if_nonempty(&mut p, "fps", &self.params.gif_fps);
                insert_if_nonempty(&mut p, "width", &self.params.gif_width);
                format_out = "gif".into();
            }
            Operation::Poster => {
                p.insert("timestamp".into(), self.params.poster_timestamp.clone());
                format_out = "jpg".into();
            }
            Operation::ExtractAudio | Operation::Probe | Operation::StripMetadata => {
                format_out = String::new();
            }
            Operation::Waveform => {
                insert_if_nonempty(&mut p, "samples", &self.params.waveform_samples);
                format_out = "json".into();
            }
            Operation::NormalizeAudio => {
                p.insert(
                    "target_loudness".into(),
                    self.params.normalize_loudness.clone(),
                );
                if self.params.normalize_format != "auto" {
                    p.insert("format".into(), self.params.normalize_format.clone());
                    format_out = self.params.normalize_format.clone();
                } else {
                    format_out = String::new();
                }
            }
            Operation::ConvertAudio => {
                p.insert("format".into(), self.params.convert_audio_format.clone());
                insert_if_nonempty(&mut p, "bitrate", &self.params.convert_audio_bitrate);
                format_out = self.params.convert_audio_format.clone();
            }
            Operation::OptimizeImage => {
                let source_dims = self.file_info.as_ref().and_then(|info| info.image_dims);
                let matches_source = source_dims
                    .map(|(w, h)| {
                        self.params.optimize_width == w.to_string()
                            && self.params.optimize_height == h.to_string()
                    })
                    .unwrap_or(false);
                if !matches_source {
                    insert_if_nonempty(&mut p, "width", &self.params.optimize_width);
                    insert_if_nonempty(&mut p, "height", &self.params.optimize_height);
                }
                insert_if_nonempty(&mut p, "quality", &self.params.optimize_quality);
                format_out = String::new();
            }
            Operation::ConvertImage => {
                p.insert("format".into(), self.params.convert_image_format.clone());
                format_out = self.params.convert_image_format.clone();
            }
        }
        (p, format_out)
    }

    fn submit_job(&mut self) {
        let Some(file) = self.selected_file.clone() else {
            self.status = Some(StatusMsg::err("Choose a file first"));
            return;
        };
        if self.settings.api_key.is_empty() {
            self.status = Some(StatusMsg::err("Connect your account key in Settings first"));
            return;
        }

        let (params, format_out) = self.build_params();
        let input_ext = file.extension().and_then(|e| e.to_str());
        let output_ext = self.selected_op.suggested_extension(
            if format_out.is_empty() {
                None
            } else {
                Some(&format_out)
            },
            input_ext,
        );
        let op_name = self.selected_op.display().to_string();
        let file_name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let endpoint = self.selected_op.endpoint().to_string();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();

        let upload_msg = if let Some(ref fi) = self.file_info {
            format!("Uploading {}…", fi.size_display())
        } else {
            "Uploading…".to_string()
        };
        self.status = Some(StatusMsg::ok(upload_msg));

        tokio::spawn(async move {
            match api::submit_job(&base_url, &api_key, &endpoint, &file, params).await {
                Ok(job_id) => {
                    let _ = tx.send(Msg::JobSubmitted {
                        job_id,
                        operation: op_name,
                        file_name,
                        output_ext,
                        source_path: Some(file),
                        batch_tag: None,
                    });
                }
                Err(e) => {
                    let _ = tx.send(Msg::Error(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn download_job(&self, job_id: &str, output_ext: &str, file_name: &str) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        let job_id = job_id.to_string();
        let ext = output_ext.to_string();
        let default_name = format!(
            "{}.{}",
            std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("result"),
            ext
        );

        tokio::spawn(async move {
            let save_path = rfd::AsyncFileDialog::new()
                .set_title("Save Result")
                .set_file_name(&default_name)
                .save_file()
                .await;
            let Some(handle) = save_path else { return };
            let path = handle.path().to_path_buf();
            match api::download_result(&base_url, &api_key, &job_id, &path).await {
                Ok(()) => {
                    let _ = tx.send(Msg::DownloadDone {
                        job_id,
                        path,
                        notify_text: None,
                    });
                }
                Err(e) => {
                    let _ = tx.send(Msg::DownloadError {
                        job_id,
                        error: e.to_string(),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    fn pick_file(&mut self) {
        if self.file_pick_pending {
            return;
        }
        self.file_pick_pending = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let info = self.selected_op.info();
        let filter_name = info.file_filter.0.to_string();
        let filter_exts: Vec<String> = info.file_filter.1.iter().map(|s| s.to_string()).collect();
        tokio::spawn(async move {
            let filter_exts_refs: Vec<&str> = filter_exts.iter().map(|s| s.as_str()).collect();
            let picked = rfd::AsyncFileDialog::new()
                .set_title("Select Media File")
                .add_filter(&filter_name, &filter_exts_refs)
                .add_filter("All Files", &["*"])
                .pick_file()
                .await;
            let _ = tx.send(Msg::FilePicked(picked.map(|h| h.path().to_path_buf())));
            ctx.request_repaint();
        });
    }

    /// Auto-save: derive output path from source path + postfix + optional output dir override.
    fn auto_save_job(&self, job_id: &str, output_ext: &str, source_path: &std::path::Path) {
        let stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output")
            .to_string();
        let postfix = self.settings.save_postfix.clone();
        let dir = self.settings.default_output_dir.clone().unwrap_or_else(|| {
            source_path
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .to_path_buf()
        });
        let filename = format!("{stem}{postfix}.{output_ext}");
        let save_path = dir.join(&filename);
        let notify_text = format!("Saved: {filename}");
        self.download_job_to_path(job_id, &save_path, Some(notify_text));
    }

    fn download_job_to_path(
        &self,
        job_id: &str,
        save_path: &std::path::Path,
        notify_text: Option<String>,
    ) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let api_key = self.settings.api_key.clone();
        let base_url = self.settings.api_base();
        let job_id = job_id.to_string();
        let path = save_path.to_path_buf();
        tokio::spawn(async move {
            match api::download_result(&base_url, &api_key, &job_id, &path).await {
                Ok(()) => {
                    let _ = tx.send(Msg::DownloadDone {
                        job_id,
                        path,
                        notify_text,
                    });
                }
                Err(e) => {
                    let _ = tx.send(Msg::DownloadError {
                        job_id,
                        error: e.to_string(),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    fn apply_selected_file(&mut self, path: PathBuf) {
        if self.selected_op == Operation::OptimizeImage {
            if let Ok((w, h)) = image::image_dimensions(&path) {
                self.params.optimize_width = w.to_string();
                self.params.optimize_height = h.to_string();
            }
        }
        self.folder_path = None;
        self.folder_files.clear();
        self.folder_too_large = false;
        self.selected_file = Some(path);
        self.file_info = self
            .selected_file
            .as_ref()
            .map(|selected| FileInfo::from_path(selected));
    }

    fn set_file_from_drop(&mut self, path: PathBuf) {
        self.apply_selected_file(path);
    }

    fn retry_job(&mut self, operation: &str, source_path: Option<&PathBuf>) {
        if let Some(op) = Operation::from_display(operation) {
            self.selected_op = op;
            self.prev_op = self.selected_op.clone();
        }
        if let Some(path) = source_path {
            self.set_file_from_drop(path.clone());
        }
    }

    fn export_jobs_csv(&self) -> String {
        let mut out =
            String::from("id,operation,file_name,status,output_ext,submitted_at,downloaded\n");
        for job in self.jobs.iter().rev() {
            let submitted = job
                .submitted_at
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().to_string())
                .unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{},{}\n",
                csv_field(&job.id),
                csv_field(&job.operation),
                csv_field(&job.file_name),
                csv_field(job.state.label()),
                csv_field(&job.output_ext),
                csv_field(&submitted),
                csv_field(&job.downloaded.to_string()),
            ));
        }
        out
    }

    // -----------------------------------------------------------------------
    // UI panels
    // -----------------------------------------------------------------------

    fn render_top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("◆").size(14.0).color(theme::BRAND));
            ui.label(
                RichText::new("RENDRIFT")
                    .size(14.0)
                    .strong()
                    .color(theme::text()),
            );
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            if let Some((_, done, total)) = self.batch_active {
                if done < total {
                    theme::badge(ui, &format!("Batch {done}/{total}"), theme::INFO);
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                } else {
                    self.batch_active = None;
                }
            }

            if let Some(ref u) = self.usage {
                let pct = if u.limit > 0 {
                    u.usage_this_month as f32 / u.limit as f32
                } else {
                    0.0
                };
                let color = if pct > 0.9 {
                    theme::ERROR
                } else if pct > 0.7 {
                    theme::WARN
                } else {
                    theme::BRAND
                };
                let plan_color = if u.plan == "free" { theme::text_dim() } else { theme::BRAND_LIGHT };
                theme::badge(ui, &u.plan.to_uppercase(), plan_color);
                ui.add_space(4.0);
                ui.add(egui::ProgressBar::new(pct).desired_width(60.0).fill(color));
                ui.label(
                    RichText::new(format!("{}/{} ops", u.usage_this_month, u.limit))
                        .small()
                        .color(color),
                );
                if ui
                    .add(
                        egui::Button::new(RichText::new("Usage").small())
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::new(1.0, theme::border())),
                    )
                    .on_hover_text("View usage dashboard")
                    .clicked()
                {
                    self.show_usage_window = true;
                    self.spawn_fetch_usage_details();
                }
                if u.limit > 0 && pct > 0.80 {
                    ui.add_space(4.0);
                    ui.hyperlink_to(
                        RichText::new("^ Upgrade").small().color(theme::WARN),
                        "https://rendrift.io/pricing",
                    );
                }
            } else if self.settings.api_key.is_empty() {
                theme::badge(ui, "! No account key", theme::WARN);
                ui.add_space(2.0);
                if ui.small_button("Connect →").clicked() {
                    self.settings_temp = self.settings.clone();
                    self.show_settings = true;
                    self.show_rotate_confirm = false;
                    self.rotation_pending_key_id = None;
                }
            } else {
                ui.spinner();
                ui.label(RichText::new("Connecting…").small().color(theme::text_dim()));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new(RichText::new("Settings").small())
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(egui::Stroke::new(1.0, theme::border()));
                if ui.add(btn).clicked() {
                    self.settings_temp = self.settings.clone();
                    self.show_settings = true;
                    self.show_rotate_confirm = false;
                    self.rotation_pending_key_id = None;
                    if !self.settings.api_key.is_empty() {
                        self.spawn_list_api_keys();
                    }
                }

                let (theme_icon, theme_tooltip) = match self.settings.theme_mode {
                    ThemeMode::Dark => ("☾", "Dark mode — click for Light"),
                    ThemeMode::Light => ("☀", "Light mode — click for System"),
                    ThemeMode::System => ("◑", "System mode — click for Dark"),
                };
                let toggle_btn = egui::Button::new(
                    RichText::new(theme_icon).size(14.0).color(theme::text_muted()),
                )
                .fill(egui::Color32::TRANSPARENT)
                .frame(false);
                if ui
                    .add(toggle_btn)
                    .on_hover_text(theme_tooltip)
                    .clicked()
                {
                    self.settings.theme_mode = match self.settings.theme_mode {
                        ThemeMode::Dark => ThemeMode::Light,
                        ThemeMode::Light => ThemeMode::System,
                        ThemeMode::System => {
                            if theme::is_dark() {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            }
                        }
                    };
                    self.settings_temp.theme_mode = self.settings.theme_mode.clone();
                    self.settings.save();
                    Self::apply_theme(&self.ctx, &self.settings.theme_mode);
                }
            });
        });
    }

    fn render_settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        egui::Window::new("Settings")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    theme::section_heading(ui, "API");
                    ui.label("Account Key");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_temp.api_key)
                            .password(true)
                            .desired_width(280.0)
                            .hint_text("rnd_…"),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let test_key = self.settings_temp.api_key.trim().to_string();
                        let can_test = !test_key.is_empty() && !self.testing_connection;
                        let test_label = if self.testing_connection { "Testing…" } else { "Test Connection" };
                        if ui.add_enabled(can_test, egui::Button::new(test_label)).clicked() {
                            self.spawn_test_connection(test_key);
                        }
                        if let Some(ref result) = self.test_connection_result.clone() {
                            match result {
                                Ok(msg) => {
                                    ui.label(RichText::new(msg).size(11.0).color(theme::BRAND));
                                }
                                Err(err) => {
                                    ui.label(RichText::new(format!("! {err}")).size(11.0).color(theme::ERROR));
                                }
                            }
                        }
                    });
                    ui.label(
                        RichText::new("This is your API Key from the Rendrift dashboard")
                            .size(10.0)
                            .color(theme::text_dim()),
                    );
                    ui.hyperlink_to(
                        RichText::new("Find it at rendrift.io/dashboard →")
                            .size(10.0)
                            .color(theme::BRAND),
                        "https://rendrift.io/dashboard",
                    );
                    ui.add_space(4.0);
                    ui.collapsing("* Advanced", |ui| {
                        egui::Grid::new("settings_advanced_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Base URL");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.settings_temp.base_url)
                                        .desired_width(280.0)
                                        .hint_text("https://rendrift.io"),
                                );
                                ui.end_row();
                            });
                    });

                    if !self.settings.api_key.is_empty() {
                        if self.rotation_pending_key_id.is_none() && !self.api_key_list.is_empty() {
                            self.refresh_rotation_pending_key();
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let rotate_label = if self.rotating_key {
                                "Rotating..."
                            } else {
                                "Rotate Key"
                            };
                            let can_rotate = self.rotation_pending_key_id.is_some();
                            if ui
                                .add_enabled(
                                    can_rotate && !self.rotating_key,
                                    egui::Button::new(rotate_label),
                                )
                                .clicked()
                            {
                                self.show_rotate_confirm = true;
                            }
                            if let Some(ref key_id) = self.rotation_pending_key_id.clone() {
                                if self.show_rotate_confirm {
                                    ui.label(RichText::new("Confirm rotation?").color(theme::WARN));
                                    if ui.button("Yes, rotate").clicked() {
                                        self.show_rotate_confirm = false;
                                        self.rotating_key = true;
                                        self.spawn_rotate_key(key_id.clone());
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.show_rotate_confirm = false;
                                    }
                                }
                            } else if self.api_key_list.is_empty() {
                                ui.label(
                                    RichText::new("Loading account keys…").color(theme::text_dim()),
                                );
                            } else {
                                ui.label(
                                    RichText::new("(current key not found in list)")
                                        .color(theme::text_dim()),
                                );
                            }
                        });
                    }

                    ui.add_space(8.0);
                    theme::section_heading(ui, "Save & Output");
                    egui::Grid::new("save_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Automatically save processed files");
                            ui.checkbox(&mut self.settings_temp.auto_save, "");
                            ui.end_row();

                            ui.label("Add to filename");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.settings_temp.save_postfix)
                                    .desired_width(160.0)
                                    .hint_text("empty = overwrite"),
                            );
                            ui.end_row();

                            ui.label("Save files to");
                            ui.horizontal(|ui| {
                                if let Some(ref d) = self.settings_temp.default_output_dir {
                                    ui.label(
                                        RichText::new(d.display().to_string())
                                            .small()
                                            .color(theme::text()),
                                    );
                                    if ui.small_button("✕").clicked() {
                                        self.settings_temp.default_output_dir = None;
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("Same as source").color(theme::text_muted()),
                                    );
                                }
                                if ui.small_button("Browse…").clicked() {
                                    self.pick_output_dir();
                                }
                            });
                            ui.end_row();

                            ui.label("Notify me when processing finishes");
                            ui.checkbox(&mut self.settings_temp.notify_on_complete, "");
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    theme::section_heading(ui, "Account Key Profiles");
                    ui.horizontal(|ui| {
                        if ui.small_button("+ Add").clicked() {
                            self.show_profiles_window = true;
                        }
                    });

                    for (i, profile) in self.settings_temp.profiles.clone().iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&profile.name).strong());
                            ui.label(
                                RichText::new(format!("{}…", truncate_chars(&profile.api_key, 12)))
                                    .small()
                                    .color(theme::text_muted()),
                            );
                            if ui.small_button("Use").clicked() {
                                self.settings_temp.api_key = profile.api_key.clone();
                                self.settings_temp.base_url = profile.base_url.clone();
                            }
                            if ui.small_button("✕").clicked() {
                                self.settings_temp.profiles.remove(i);
                            }
                        });
                    }

                    if !self.settings.recent_files.is_empty() {
                        ui.add_space(4.0);
                        theme::section_heading(ui, "Recent Files");
                        if ui.small_button("Clear").clicked() {
                            self.settings_temp.recent_files.clear();
                        }
                    }

                    ui.add_space(8.0);
                    theme::section_heading(ui, "Appearance");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Theme").color(theme::text_muted()));
                        let modes = [
                            (ThemeMode::Dark, "Dark"),
                            (ThemeMode::Light, "Light"),
                            (ThemeMode::System, "Follow system"),
                        ];
                        for (mode, label) in &modes {
                            let selected = &self.settings_temp.theme_mode == mode;
                            let btn = egui::Button::new(
                                RichText::new(*label).small().color(if selected {
                                    theme::BRAND_LIGHT
                                } else {
                                    theme::text_muted()
                                }),
                            )
                            .fill(if selected {
                                theme::surface2()
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(if selected {
                                egui::Stroke::new(1.0, theme::BRAND)
                            } else {
                                egui::Stroke::new(1.0, theme::border())
                            })
                            .corner_radius(4);
                            if ui.add(btn).clicked() {
                                self.settings_temp.theme_mode = mode.clone();
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Account key stored in plaintext in your system config dir.")
                            .small()
                            .color(theme::text_dim()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Rendrift v{}", env!("CARGO_PKG_VERSION")))
                                .small()
                                .color(theme::text_dim()),
                        );
                        if ui
                            .small_button("Check for updates")
                            .on_hover_text("Open rendrift.io/releases in browser")
                            .clicked()
                        {
                            let _ = open::that("https://rendrift.io/releases");
                        }
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        let save_btn = egui::Button::new(
                            RichText::new("Save").strong().color(theme::ON_BRAND),
                        )
                        .fill(theme::BRAND)
                        .corner_radius(6);
                        if ui.add(save_btn).clicked() {
                            self.settings_temp.api_key =
                                self.settings_temp.api_key.trim().to_string();
                            self.settings_temp.base_url =
                                self.settings_temp.base_url.trim().to_string();
                            self.settings = self.settings_temp.clone();
                            self.settings.save();
                            Self::apply_theme(ctx, &self.settings.theme_mode);
                            self.onboarding_connecting = false;
                            self.onboarding_error = None;
                            self.show_settings = false;
                            self.show_rotate_confirm = false;
                            self.rotation_pending_key_id = None;
                            self.last_usage_fetch = None;
                            self.usage = None;
                            self.usage_details = None;
                            if self.settings.api_key.is_empty() {
                                self.billing_info = None;
                            } else {
                                self.spawn_fetch_usage();
                                self.spawn_fetch_billing();
                            }
                        }
                        let cancel_btn = egui::Button::new("Cancel").corner_radius(6);
                        if ui.add(cancel_btn).clicked() {
                            self.show_settings = false;
                            self.show_rotate_confirm = false;
                        }
                    });
                });
            });
        if !open {
            self.show_settings = false;
            self.show_rotate_confirm = false;
        }
    }

    fn render_profiles_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_profiles_window;
        egui::Window::new("Add Account Key Profile")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(320.0)
            .show(ctx, |ui| {
                egui::Grid::new("profile_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Name");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profile_edit_name)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label("Account Key");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profile_edit_key)
                                .password(true)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label("Base URL");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profile_edit_url)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let valid =
                        !self.profile_edit_name.is_empty() && !self.profile_edit_key.is_empty();
                    if ui.add_enabled(valid, egui::Button::new("Add")).clicked() {
                        self.settings_temp.profiles.push(KeyProfile {
                            name: self.profile_edit_name.clone(),
                            api_key: self.profile_edit_key.clone(),
                            base_url: self.profile_edit_url.clone(),
                        });
                        self.profile_edit_name.clear();
                        self.profile_edit_key.clear();
                        self.show_profiles_window = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_profiles_window = false;
                    }
                });
            });
        if !open {
            self.show_profiles_window = false;
        }
    }

    fn render_preview_window(&mut self, ctx: &egui::Context) {
        // Clone path immediately to release the borrow on self.preview_file
        let path = match self.preview_file.clone() {
            Some(p) => p,
            None => return,
        };

        if self.preview_file_texture.is_none() && !self.preview_load_failed && !self.preview_loading
        {
            self.preview_loading = true;
            self.spawn_load_preview_window(path.clone(), self.preview_request_id);
        }

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Preview")
            .to_string();

        let path_str = path.display().to_string();
        let parent = path.parent().map(|p| p.to_path_buf());

        let mut open = true;
        egui::Window::new(file_name)
            .open(&mut open)
            .resizable(true)
            .min_size([300.0, 200.0])
            .default_size([700.0, 500.0])
            .show(ctx, |ui| {
                if let Some(ref tex) = self.preview_file_texture {
                    let [tw, th] = tex.size();
                    let avail = ui.available_size() - egui::vec2(0.0, 40.0); // leave room for footer
                    let scale = (avail.x / tw as f32).min(avail.y / th as f32).min(1.0);
                    let display_size = egui::vec2(tw as f32 * scale, th as f32 * scale);
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.image((tex.id(), display_size));
                    });
                } else if self.preview_loading {
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.label("Loading preview…");
                    });
                } else {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("!").size(28.0).color(theme::WARN));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Preview unavailable")
                                .size(14.0)
                                .color(theme::text_muted()),
                        );
                        if let Some(ref err) = self.preview_load_error {
                            ui.add_space(4.0);
                            ui.label(RichText::new(err).small().color(theme::ERROR));
                        }
                        ui.add_space(8.0);
                        if let Some(ref p) = self.preview_file {
                            if let Some(parent) = p.parent().map(|pp| pp.to_path_buf()) {
                                let btn =
                                    egui::Button::new(RichText::new("Open folder").small())
                                        .fill(theme::surface2())
                                        .stroke(egui::Stroke::new(1.0, theme::border_light()));
                                if ui.add(btn).clicked() {
                                    let parent_clone = parent.clone();
                                    std::thread::spawn(move || {
                                        let _ = std::process::Command::new("explorer")
                                            .arg(parent_clone)
                                            .spawn();
                                    });
                                }
                            }
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&path_str).small().color(theme::text_muted()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Show in Explorer").clicked() {
                            if let Some(dir) = parent {
                                std::thread::spawn(move || {
                                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                                });
                            }
                        }
                    });
                });
            });

        if !open {
            self.preview_request_id += 1;
            self.preview_file = None;
            self.preview_file_texture = None;
            self.preview_loading = false;
            self.preview_load_failed = false;
            self.preview_load_error = None;
        }
    }

    fn render_usage_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_usage_window;
        egui::Window::new("Usage Dashboard")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .default_size([600.0, 400.0])
            .show(ctx, |ui| {
                if let Some(ref d) = self.usage_details {
                    ui.horizontal(|ui| {
                        theme::badge(ui, &d.plan, theme::BRAND);
                        ui.add_space(8.0);
                        let pct = d.usage_percent as f32 / 100.0;
                        let color = if d.usage_percent > 90 {
                            theme::ERROR
                        } else if d.usage_percent > 70 {
                            theme::WARN
                        } else {
                            theme::BRAND
                        };
                        ui.add(
                            egui::ProgressBar::new(pct)
                                .desired_width(120.0)
                                .fill(color)
                                .show_percentage(),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}/{} ops this month",
                                d.usage_this_month, d.limit
                            ))
                            .color(theme::text_muted())
                            .small(),
                        );
                    });

                    // Billing limits
                    if let Some(ref b) = self.billing_info {
                        ui.horizontal(|ui| {
                            ui.label(format!("Max file: {}MB", b.quota.max_file_mb));
                            ui.separator();
                            ui.label(format!("Max duration: {}s", b.quota.max_duration_sec));
                        });
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new("By Endpoint").strong().size(14.0).color(theme::text()));
                    egui::ScrollArea::vertical()
                        .id_salt("usage_ep_scroll")
                        .max_height(160.0)
                        .show(ui, |ui| {
                            egui::Grid::new("usage_ep_grid")
                                .num_columns(4)
                                .spacing([16.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Operation").strong());
                                    ui.label(RichText::new("Calls").strong());
                                    ui.label(RichText::new("Avg (ms)").strong());
                                    ui.label(RichText::new("Total MB").strong());
                                    ui.end_row();
                                    for ep in &d.by_endpoint {
                                        ui.label(&ep.operation);
                                        ui.label(ep.calls.to_string());
                                        ui.label(format!("{:.0}", ep.avg_duration_ms));
                                        ui.label(format!(
                                            "{:.1}",
                                            ep.total_bytes as f64 / 1_048_576.0
                                        ));
                                        ui.end_row();
                                    }
                                });
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new("Recent Calls").strong().size(14.0).color(theme::text()));
                    egui::ScrollArea::vertical()
                        .id_salt("usage_recent_scroll")
                        .show(ui, |ui| {
                            egui::Grid::new("usage_recent_grid")
                                .num_columns(4)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Op").strong());
                                    ui.label(RichText::new("Status").strong());
                                    ui.label(RichText::new("Duration").strong());
                                    ui.label(RichText::new("Time").strong());
                                    ui.end_row();
                                    for call in d.recent_calls.iter().take(20) {
                                        ui.label(&call.operation);
                                        if call.success {
                                            ui.label(RichText::new("✓").color(theme::BRAND));
                                        } else {
                                            ui.label(RichText::new("✗").color(theme::ERROR));
                                        }
                                        ui.label(format!("{}ms", call.duration_ms));
                                        ui.label(
                                            RichText::new(
                                                call.created_at
                                                    .get(..16)
                                                    .unwrap_or(&call.created_at),
                                            )
                                            .small()
                                            .color(theme::text_muted()),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                } else {
                    ui.spinner();
                    ui.label("Loading usage details…");
                }
                ui.add_space(8.0);
                if ui.button("Refresh").clicked() {
                    self.last_usage_fetch = None;
                    self.spawn_fetch_usage();
                    self.spawn_fetch_billing();
                    self.spawn_fetch_usage_details();
                }
            });
        if !open {
            self.show_usage_window = false;
        }
    }

    fn render_submit_panel(&mut self, ui: &mut Ui) {
        if self.drag_over {
            let rect = ui.available_rect_before_wrap();
            // Semi-transparent branded overlay
            ui.painter().rect_filled(
                rect,
                8.0,
                egui::Color32::from_rgba_unmultiplied(34, 197, 94, 20),
            );
            ui.painter().rect_stroke(
                rect.shrink(3.0),
                8.0,
                egui::Stroke::new(2.5, theme::BRAND),
                egui::StrokeKind::Outside,
            );
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("↓").size(36.0).color(theme::BRAND));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Drop your file here")
                            .size(18.0)
                            .strong()
                            .color(theme::BRAND),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Video, audio, or image")
                            .size(12.0)
                            .color(theme::text_muted()),
                    );
                });
            });
            return;
        }

        if self.settings.api_key.is_empty() || self.onboarding_connecting {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("◆").size(36.0).color(theme::BRAND));
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Welcome to Rendrift")
                        .size(20.0)
                        .strong()
                        .color(theme::text()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Process videos, audio, and images with ease.")
                        .color(theme::text_muted())
                        .size(13.0),
                );
                ui.add_space(24.0);

                // Step guide — left-aligned block with fixed width
                let step_width = ui.available_width().min(380.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(step_width, 120.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        for (num, title, sub) in [
                            ("1", "Create a free account", "rendrift.io/register →"),
                            ("2", "Copy your Account Key", "Found in your dashboard under API Keys"),
                            ("3", "Paste your key below", ""),
                        ] {
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(num).size(14.0).strong().color(theme::BRAND),
                                );
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .size(12.0)
                                            .strong()
                                            .color(theme::text()),
                                    );
                                    if !sub.is_empty() {
                                        if num == "1" {
                                            ui.hyperlink_to(
                                                RichText::new(sub)
                                                    .size(11.0)
                                                    .color(theme::BRAND),
                                                "https://rendrift.io/register",
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new(sub)
                                                    .size(11.0)
                                                    .color(theme::text_dim()),
                                            );
                                        }
                                    }
                                });
                            });
                            ui.add_space(6.0);
                        }
                    },
                );
                ui.add_space(10.0);

                let input_width = ui.available_width().min(360.0);
                let can_connect =
                    !self.onboarding_key_input.trim().is_empty() && !self.onboarding_connecting;

                ui.allocate_ui_with_layout(
                    egui::vec2(input_width, 80.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.onboarding_key_input)
                                .desired_width(input_width)
                                .hint_text("Paste your Account Key here…")
                                .password(true),
                        );
                        ui.add_space(6.0);
                        let btn_label = if self.onboarding_connecting {
                            "Connecting…"
                        } else {
                            "◆  Connect Account Key"
                        };
                        let btn = egui::Button::new(
                            RichText::new(btn_label)
                                .color(if can_connect { theme::ON_BRAND } else { theme::text_dim() })
                                .strong()
                                .size(13.0),
                        )
                        .fill(if can_connect { theme::BRAND } else { theme::surface2() })
                        .corner_radius(8);
                        if ui
                            .add_enabled(can_connect, btn)
                            .on_hover_text("Verify your key and connect")
                            .clicked()
                        {
                            let key = self.onboarding_key_input.trim().to_string();
                            self.settings.api_key = key.clone();
                            self.settings_temp.api_key = key.clone();
                            self.settings.save();
                            self.onboarding_connecting = true;
                            self.onboarding_error = None;
                            self.last_usage_fetch = None;
                            self.usage = None;
                            let tx = self.tx.clone();
                            let ctx = self.ctx.clone();
                            let base = self.settings.api_base();
                            tokio::spawn(async move {
                                match api::get_usage(&base, &key).await {
                                    Ok(usage) => {
                                        let _ = tx.send(Msg::Usage(usage));
                                    }
                                    Err(error) => {
                                        let _ = tx.send(Msg::Error(error.to_string()));
                                    }
                                }
                                ctx.request_repaint();
                            });
                        }
                    },
                );
                if self.onboarding_connecting {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Connecting…")
                                .small()
                                .color(theme::text_muted()),
                        );
                    });
                }
                if let Some(ref err) = self.onboarding_error.clone() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("! {err}"))
                            .small()
                            .color(theme::ERROR),
                    );
                }

                ui.add_space(8.0);
                ui.hyperlink_to(
                    RichText::new("Create a free account at rendrift.io →")
                        .size(11.0)
                        .color(theme::BRAND),
                    "https://rendrift.io",
                );
            });
            return;
        }

        // Pre-compute everything needed for the pinned submit button
        let (_, format_out) = self.build_params();
        let input_ext = self
            .selected_file
            .as_deref()
            .and_then(|path| path.extension().and_then(|e| e.to_str()))
            .or_else(|| {
                self.folder_files
                    .first()
                    .and_then(|path| path.extension().and_then(|e| e.to_str()))
            });
        let out_ext = self.selected_op.suggested_extension(
            if format_out.is_empty() { None } else { Some(format_out.as_str()) },
            input_ext,
        );
        let postfix = if self.settings.auto_save { self.settings.save_postfix.as_str() } else { "" };
        let preview_name = if self.selected_file.is_some() {
            let out_stem = self.selected_file.as_deref()
                .and_then(|p| p.file_stem()).and_then(|s| s.to_str()).unwrap_or("file");
            format!("{out_stem}{postfix}.{out_ext}")
        } else if self.folder_path.is_some() {
            format!("<source>{postfix}.{out_ext}")
        } else {
            format!("file{postfix}.{out_ext}")
        };
        let has_file = self.selected_file.is_some();
        let has_folder = !self.folder_files.is_empty();
        let has_key = !self.settings.api_key.is_empty();
        let file_too_large = self.file_info.as_ref().zip(self.billing_info.as_ref())
            .map(|(fi, b)| fi.size_mb() > b.quota.max_file_mb as f64).unwrap_or(false);
        let folder_too_large = self.folder_too_large;
        let submit_enabled = (has_file || has_folder) && has_key && !file_too_large && !folder_too_large;
        let btn_label = if has_folder {
            format!("Process {} Files", self.folder_files.len())
        } else {
            "Process File".to_string()
        };

        // ── Scrollable content (shrinks to content height) ──
        let scroll_h = (ui.available_height() - 56.0).max(180.0);

        egui::ScrollArea::vertical()
            .id_salt("submit_main_scroll")
            .max_height(scroll_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("◆").size(14.0).color(theme::BRAND));
                    ui.label(RichText::new("Process File").size(14.0).strong().color(theme::text()));
                });
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(6.0);

                theme::section_heading(ui, "What do you want to do?");
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .id_salt("op_picker")
                    .show(ui, |ui| {
                        for category in categories() {
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(category)
                                        .size(10.0)
                                        .strong()
                                        .color(theme::text_dim()),
                                );
                            });
                            ui.add_space(2.0);
                            for info in ops_in_category(category) {
                                let selected = self.selected_op == info.op;
                                let frame = egui::Frame::new()
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .corner_radius(6)
                                    .fill(if selected { theme::surface2() } else { theme::bg() })
                                    .stroke(egui::Stroke::new(
                                        if selected { 1.5 } else { 1.0 },
                                        if selected { theme::BRAND } else { theme::border() },
                                    ));
                                let r = frame.show(ui, |ui| {
                                    ui.set_min_width((ui.available_width() - 16.0).max(0.0));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(info.icon).size(15.0));
                                        ui.vertical(|ui| {
                                            let name_color = if selected { theme::BRAND_LIGHT } else { theme::text() };
                                            ui.label(
                                                RichText::new(info.friendly_name)
                                                    .small().strong().color(name_color),
                                            );
                                            ui.label(
                                                RichText::new(info.description)
                                                    .size(10.0).color(theme::text_dim()),
                                            );
                                        });
                                    });
                                });
                                let response = r.response.interact(egui::Sense::click());
                                if selected {
                                    let accent_rect = egui::Rect::from_min_size(
                                        r.response.rect.min,
                                        egui::vec2(3.0, r.response.rect.height()),
                                    );
                                    ui.painter().rect_filled(accent_rect, egui::CornerRadius::ZERO, theme::BRAND);
                                }
                                if response.clicked() {
                                    self.selected_op = info.op.clone();
                                }
                                ui.add_space(3.0);
                            }
                            ui.add_space(4.0);
                        }
                    });

                ui.add_space(6.0);
                egui::Grid::new("source_grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Your file").color(theme::text_muted()).small());
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let browse_btn = egui::Button::new(
                                    RichText::new("Choose File...")
                                        .small()
                                        .color(if has_file { theme::text() } else { theme::ON_BRAND }),
                                )
                                .fill(if has_file { theme::surface2() } else { theme::BRAND })
                                .stroke(if has_file {
                                    egui::Stroke::new(1.0, theme::border_light())
                                } else {
                                    egui::Stroke::NONE
                                });
                                if ui.add(browse_btn).clicked() { self.pick_file(); }
                                if self.file_pick_pending { ui.spinner(); }
                                if let Some(ref path) = self.selected_file {
                                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                                    ui.label(RichText::new(name).color(theme::text()));
                                } else {
                                    ui.label(RichText::new("None selected").color(theme::text_dim()).small());
                                }
                            });
                            if let Some(ref info) = self.file_info {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(info.size_display()).small().color(theme::text_dim()));
                                    if let Some((w, h)) = info.image_dims {
                                        ui.label(RichText::new(format!("  {}x{}", w, h)).small().color(theme::text_dim()));
                                    }
                                    if let Some(ref b) = self.billing_info {
                                        let limit_mb = b.quota.max_file_mb as f64;
                                        if info.size_mb() > limit_mb {
                                            ui.add_space(4.0);
                                            theme::badge(ui, &format!("Exceeds {}MB limit", limit_mb as u32), theme::ERROR);
                                        }
                                    }
                                });
                            }
                            if let Some(ext) = self.selected_file.as_deref()
                                .and_then(|path| path.extension().and_then(|e| e.to_str()))
                                .map(|ext| ext.to_lowercase())
                            {
                                if let Some(hint) = file_type_mismatch(&self.selected_op, &ext) {
                                    theme::badge(ui, hint, theme::WARN);
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Batch folder").color(theme::text_muted()).small());
                        ui.horizontal(|ui| {
                            let browse_btn = egui::Button::new(RichText::new("Choose Folder...").small())
                                .fill(theme::surface2())
                                .stroke(egui::Stroke::new(1.0, theme::border_light()));
                            if ui.add(browse_btn).clicked() { self.pick_folder(); }
                            if self.folder_pick_pending { ui.spinner(); }
                            if let Some(ref path) = self.folder_path {
                                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                                let count = self.folder_files.len();
                                if count > 0 {
                                    ui.label(RichText::new(format!("{name}/ ({count} files)")).color(theme::text()));
                                } else {
                                    theme::badge(ui, "No matching files", theme::WARN);
                                }
                            } else {
                                ui.label(RichText::new("None selected").color(theme::text_dim()).small());
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Output").color(theme::text_muted()).small());
                        ui.label(RichText::new(format!("→ {preview_name}")).color(theme::BRAND_LIGHT).small());
                        ui.end_row();
                    });

                if let Some(ref b) = self.billing_info {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!(
                            "Plan limits: {}MB per file  ·  {}s max duration",
                            b.quota.max_file_mb, b.quota.max_duration_sec
                        ))
                        .small().color(theme::text_dim()),
                    );
                }

                if !self.settings.recent_files.is_empty() {
                    ui.add_space(4.0);
                    ui.collapsing("Recent files", |ui| {
                        let recents = self.settings.recent_files.clone();
                        for path in recents.iter().take(10) {
                            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                            if ui.small_button(name).on_hover_text(path.display().to_string()).clicked() {
                                self.set_file_from_drop(path.clone());
                            }
                        }
                    });
                }

                theme::section_heading(ui, "Settings for this task");
                self.render_op_params(ui);
                ui.add_space(8.0);

                // Operation info card — helps beginner users know what to expect
                let info = self.selected_op.info();
                let accepts_str = info.file_filter.1.join(", ");
                let usage_remaining = self.usage.as_ref().map(|u| {
                    (u.limit.saturating_sub(u.usage_this_month), u.limit, u.usage_this_month)
                });
                let info_frame = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .corner_radius(6)
                    .fill(theme::surface())
                    .stroke(egui::Stroke::new(1.0, theme::border_light()));
                info_frame.show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(info.friendly_name).strong().color(theme::text()));
                    ui.add_space(2.0);
                    ui.label(RichText::new(info.description).size(11.0).color(theme::text_muted()));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Works with: {accepts_str}"))
                            .size(10.0)
                            .color(theme::text_dim()),
                    );
                    if let Some((remaining, limit, used)) = usage_remaining {
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(2.0);
                        let pct_used = if limit > 0 { used * 100 / limit } else { 0 };
                        let quota_color = if pct_used > 80 { theme::WARN } else { theme::text_dim() };
                        ui.label(
                            RichText::new(format!("{remaining} of {limit} operations remaining this month"))
                                .size(10.0)
                                .color(quota_color),
                        );
                    }
                });
                ui.add_space(4.0);
            });

        // ── Submit button pinned to bottom via bottom_up layout ──────
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            // Added bottom-to-top: hint → button → separator
            if !submit_enabled {
                let hint = if !has_key {
                    "Connect your account key in Settings to get started"
                } else if file_too_large {
                    "File exceeds your plan's size limit"
                } else if folder_too_large {
                    "One or more folder files exceed your plan's size limit"
                } else {
                    "Select a file in the browser or use Choose File above"
                };
                ui.label(RichText::new(hint).size(11.0).color(theme::text_muted()));
            }
            let btn = egui::Button::new(
                RichText::new(&btn_label)
                    .color(if submit_enabled { theme::ON_BRAND } else { theme::text() })
                    .strong()
                    .size(14.0),
            )
            .fill(if submit_enabled { theme::BRAND } else { theme::surface2() })
            .stroke(if submit_enabled {
                egui::Stroke::NONE
            } else {
                egui::Stroke::new(1.0, theme::border())
            })
            .corner_radius(8);
            ui.add_enabled_ui(submit_enabled, |ui| {
                if ui.add_sized([ui.available_width(), 38.0], btn).clicked() {
                    if has_folder { self.submit_folder_jobs(); } else { self.submit_job(); }
                }
            });
            ui.separator();
        });
    }

    fn render_op_params(&mut self, ui: &mut Ui) {
        match &self.selected_op {
            Operation::Thumbnail => {
                param_row(ui, "File type", |ui| {
                    combo_str(
                        ui,
                        "thumb_fmt",
                        &mut self.params.thumbnail_format,
                        &["jpg", "png", "webp"],
                    );
                });
                ui.collapsing("Advanced options", |ui| {
                    param_row(ui, "Width (pixels)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.thumbnail_width)
                                .desired_width(80.0),
                        );
                    });
                    param_row(ui, "Height (pixels)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.thumbnail_height)
                                .desired_width(80.0),
                        );
                    });
                    param_row(ui, "Snapshot time (seconds)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.thumbnail_time)
                                .desired_width(80.0)
                                .hint_text("optional"),
                        );
                    });
                });
            }
            Operation::TranscodeVideo => {
                param_row(ui, "File type", |ui| {
                    combo_str(
                        ui,
                        "transcode_fmt",
                        &mut self.params.transcode_format,
                        &["mp4", "webm", "mov", "avi"],
                    );
                });
            }
            Operation::Trim => {
                param_row(ui, "Start at (seconds)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.trim_start).desired_width(80.0),
                    );
                });
                param_row(ui, "Length (seconds)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.trim_duration)
                            .desired_width(80.0),
                    );
                });
            }
            Operation::Gif => {
                param_row(ui, "Start at (seconds)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.gif_start).desired_width(80.0),
                    );
                });
                param_row(ui, "Length (seconds)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.gif_duration)
                            .desired_width(80.0),
                    );
                });
                ui.collapsing("Advanced options", |ui| {
                    param_row(ui, "Speed (frames/sec)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.gif_fps)
                                .desired_width(80.0)
                                .hint_text("optional"),
                        );
                    });
                    param_row(ui, "Width (pixels)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.gif_width)
                                .desired_width(80.0)
                                .hint_text("optional"),
                        );
                    });
                });
            }
            Operation::Poster => {
                param_row(ui, "Snapshot at (seconds)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.poster_timestamp)
                            .desired_width(80.0),
                    );
                });
            }
            Operation::Waveform => {
                param_row(ui, "Detail level", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.params.waveform_samples)
                            .desired_width(80.0)
                            .hint_text("optional"),
                    );
                });
            }
            Operation::NormalizeAudio => {
                param_row(ui, "File type", |ui| {
                    combo_str(
                        ui,
                        "norm_fmt",
                        &mut self.params.normalize_format,
                        &["auto", "mp3", "wav", "aac"],
                    );
                });
                ui.collapsing("Advanced options", |ui| {
                    param_row(ui, "Volume target (LUFS)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.normalize_loudness)
                                .desired_width(80.0),
                        );
                    });
                    ui.label(
                        RichText::new("The default is a good choice for most users")
                            .size(10.0)
                            .color(theme::text_dim()),
                    );
                });
            }
            Operation::ConvertAudio => {
                param_row(ui, "File type", |ui| {
                    combo_str(
                        ui,
                        "conv_audio_fmt",
                        &mut self.params.convert_audio_format,
                        &["mp3", "wav", "aac", "ogg", "flac"],
                    );
                });
                ui.collapsing("Advanced options", |ui| {
                    param_row(ui, "Audio quality", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.convert_audio_bitrate)
                                .desired_width(80.0)
                                .hint_text("e.g. 192k"),
                        );
                    });
                });
            }
            Operation::OptimizeImage => {
                param_row(ui, "Quality", |ui| {
                    ui.vertical(|ui| {
                        let mut quality: i32 = self
                            .params
                            .optimize_quality
                            .parse()
                            .unwrap_or(85)
                            .clamp(1, 100);
                        if ui
                            .add(
                                egui::Slider::new(&mut quality, 1..=100)
                                    .suffix("%")
                                    .show_value(true),
                            )
                            .changed()
                        {
                            self.params.optimize_quality = quality.to_string();
                        }
                        ui.label(
                            RichText::new("Higher = better quality, larger file")
                                .size(10.0)
                                .color(theme::text_dim()),
                        );
                    });
                });
                ui.collapsing("Advanced options", |ui| {
                    param_row(ui, "Width (pixels)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.optimize_width)
                                .desired_width(80.0)
                                .hint_text("optional"),
                        );
                    });
                    param_row(ui, "Height (pixels)", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.params.optimize_height)
                                .desired_width(80.0)
                                .hint_text("optional"),
                        );
                    });
                });
            }
            Operation::ConvertImage => {
                param_row(ui, "File type", |ui| {
                    combo_str(
                        ui,
                        "conv_img_fmt",
                        &mut self.params.convert_image_format,
                        &["jpg", "png", "webp", "gif", "avif"],
                    );
                });
            }
            Operation::ExtractAudio | Operation::Probe | Operation::StripMetadata => {
                ui.label(
                    RichText::new("No extra settings needed")
                        .small()
                        .color(theme::text_dim()),
                );
            }
        }
    }

    fn render_jobs_panel(&mut self, ui: &mut Ui) {
        let count_all = self.jobs.len();
        let count_active = self
            .jobs
            .iter()
            .filter(|job| !job.state.is_terminal())
            .count();
        let count_done = self
            .jobs
            .iter()
            .filter(|job| matches!(job.state, JobState::Completed))
            .count();
        let count_failed = self
            .jobs
            .iter()
            .filter(|job| matches!(job.state, JobState::Failed(_)))
            .count();

        ui.horizontal(|ui| {
            ui.label(RichText::new("Recent Tasks").strong().size(15.0).color(theme::text()));
            if !self.pending_batch.is_empty() {
                ui.add_space(4.0);
                theme::badge(
                    ui,
                    &format!("{} queued", self.pending_batch.len()),
                    theme::text_muted(),
                );
            }

            let filters: &[(JobStatusFilter, usize)] = &[
                (JobStatusFilter::All, count_all),
                (JobStatusFilter::Active, count_active),
                (JobStatusFilter::Done, count_done),
                (JobStatusFilter::Failed, count_failed),
            ];
            for (filter, count) in filters {
                let selected = self.job_status_filter == *filter;
                let label = if *count > 0 {
                    format!("{} {}", filter.label(), count)
                } else {
                    filter.label().to_string()
                };
                let text_color = if selected {
                    match filter {
                        JobStatusFilter::Failed if *count > 0 => theme::ERROR,
                        JobStatusFilter::Active if *count > 0 => theme::WARN,
                        _ => theme::BRAND,
                    }
                } else {
                    theme::text_muted()
                };
                let btn = egui::Button::new(RichText::new(label).small().color(text_color))
                    .fill(if selected {
                        theme::surface2()
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        egui::Stroke::new(1.0, theme::border_light())
                    } else {
                        egui::Stroke::NONE
                    });
                if ui.add(btn).clicked() {
                    self.job_status_filter = filter.clone();
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("↓ CSV").on_hover_text("Export job history as CSV").clicked() {
                    let csv = self.export_jobs_csv();
                    let tx = self.tx.clone();
                    let ctx_clone = self.ctx.clone();
                    tokio::spawn(async move {
                        if let Some(handle) = rfd::AsyncFileDialog::new()
                            .set_title("Export Jobs CSV")
                            .set_file_name("rendrift-jobs.csv")
                            .save_file()
                            .await
                        {
                            let path = handle.path().to_path_buf();
                            match tokio::fs::write(&path, csv.as_bytes()).await {
                                Ok(()) => {
                                    let _ = tx.send(Msg::DownloadDone {
                                        job_id: String::new(),
                                        path,
                                        notify_text: None,
                                    });
                                }
                                Err(error) => {
                                    let _ = tx.send(Msg::DownloadError {
                                        job_id: String::new(),
                                        error: format!("CSV export failed: {error}"),
                                    });
                                }
                            }
                            ctx_clone.request_repaint();
                        }
                    });
                }
                if ui.small_button("Clear Done").on_hover_text("Remove completed and saved tasks").clicked() {
                    self.jobs
                        .retain(|job| !job.state.is_terminal() || !job.downloaded);
                    let remaining: std::collections::HashSet<String> =
                        self.jobs.iter().map(|job| job.id.clone()).collect();
                    self.preview_requested
                        .retain(|job_id| remaining.contains(job_id));
                    self.preview_failed
                        .retain(|job_id| remaining.contains(job_id));
                    self.preview_textures
                        .retain(|job_id, _| remaining.contains(job_id));
                    save_jobs(&self.jobs);
                }
            });
        });

        ui.horizontal(|ui| {
            ui.label(RichText::new("Filter:").small().color(theme::text_muted()));
            ui.add(
                egui::TextEdit::singleline(&mut self.job_filter)
                    .desired_width(200.0)
                    .hint_text("filename or operation…"),
            );
            if !self.job_filter.is_empty() && ui.small_button("✕").clicked() {
                self.job_filter.clear();
            }
        });

        ui.separator();

        let filter_text = self.job_filter.to_lowercase();
        let visible: Vec<usize> = self
            .jobs
            .iter()
            .enumerate()
            .filter(|(_, job)| {
                let friendly_operation = Operation::from_display(&job.operation)
                    .map(|op| op.info().friendly_name.to_lowercase())
                    .unwrap_or_else(|| job.operation.to_lowercase());
                self.job_status_filter.matches(job)
                    && (filter_text.is_empty()
                        || job.file_name.to_lowercase().contains(&filter_text)
                        || friendly_operation.contains(&filter_text)
                        || job.operation.to_lowercase().contains(&filter_text))
            })
            .map(|(index, _)| index)
            .collect();

        if visible.is_empty() {
            let mut do_pick_file = false;
            ui.add_space(28.0);
            ui.vertical_centered(|ui| {
                let is_empty = self.jobs.is_empty();
                let msg = if is_empty { "No tasks yet" } else { "No matching tasks" };
                ui.label(RichText::new("◆").size(36.0).color(theme::border()));
                ui.add_space(6.0);
                ui.label(RichText::new(msg).size(15.0).color(theme::text_muted()));
                if is_empty {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Select a file in the browser and choose an operation")
                            .small()
                            .color(theme::text_dim()),
                    );
                    ui.add_space(12.0);
                    let btn = egui::Button::new(
                        RichText::new("Open a file…").small().color(theme::ON_BRAND),
                    )
                    .fill(theme::BRAND)
                    .corner_radius(6);
                    if ui.add(btn).clicked() {
                        do_pick_file = true;
                    }
                }
            });
            if do_pick_file {
                self.pick_file();
            }
            return;
        }

        let mut download_action: Option<(String, String, String)> = None;
        let mut retry_action: Option<(String, Option<PathBuf>)> = None;
        let mut open_action: Option<PathBuf> = None;
        let mut open_folder_action: Option<PathBuf> = None;
        let mut copy_path_action: Option<PathBuf> = None;
        let mut cancel_action: Option<String> = None;
        let mut preview_loads: Vec<(String, PathBuf)> = Vec::new();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for &idx in visible.iter().rev() {
                let job = &self.jobs[idx];
                let accent_color = job.state.color();
                let operation_name = Operation::from_display(&job.operation)
                    .map(|op| op.info().friendly_name.to_string())
                    .unwrap_or_else(|| job.operation.clone());
                let state_label = match &job.state {
                    JobState::Queued => "Queued",
                    JobState::Processing => "Working on it…",
                    JobState::Completed => {
                        if job.downloaded {
                            "Saved to your files"
                        } else {
                            "Done! Ready to save"
                        }
                    }
                    JobState::Failed(_) => "Something went wrong",
                    JobState::Cancelled => "Cancelled",
                };

                let frame = egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 10,
                        top: 7,
                        bottom: 7,
                    })
                    .corner_radius(6)
                    .fill(theme::surface())
                    .stroke(egui::Stroke::new(1.0, theme::border()));

                let r = frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(ref src) = job.source_path {
                            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
                            let is_img = matches!(
                                ext.to_lowercase().as_str(),
                                "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tiff" | "avif"
                            );
                            if is_img {
                                if let Some(tex) = self.preview_textures.get(&job.id) {
                                    let [w, h] = tex.size();
                                    let scale = 40.0 / h.max(1) as f32;
                                    ui.image(egui::load::SizedTexture::new(
                                        tex.id(),
                                        egui::vec2(w as f32 * scale, 40.0),
                                    ));
                                } else if !self.preview_requested.contains(&job.id)
                                    && !self.preview_failed.contains(&job.id)
                                {
                                    preview_loads.push((job.id.clone(), src.clone()));
                                }
                            }
                        }

                        ui.label(
                            RichText::new(format!("{} {state_label}", job.state.icon()))
                                .color(accent_color)
                                .monospace(),
                        );
                        if !job.state.is_terminal() {
                            ui.spinner();
                        }
                        ui.separator();

                        ui.vertical(|ui| {
                            ui.label(RichText::new(&operation_name).strong());
                            if job.downloaded {
                                if let Some(ref saved) = job.saved_path {
                                    let saved_name = saved
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or(&job.file_name);
                                    ui.label(
                                        RichText::new(saved_name)
                                            .small()
                                            .color(theme::BRAND_LIGHT),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(&job.file_name)
                                            .small()
                                            .color(theme::text_muted()),
                                    );
                                }
                            } else {
                                ui.label(
                                    RichText::new(&job.file_name)
                                        .small()
                                        .color(theme::text_muted()),
                                );
                            }
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let elapsed = format_elapsed(&job.submitted_at);
                            ui.label(RichText::new(elapsed).small().color(theme::text_dim()));

                            if matches!(job.state, JobState::Completed) && !job.downloaded {
                                let save_btn = egui::Button::new(
                                    RichText::new("↓ Save file")
                                        .small()
                                        .color(theme::ON_BRAND)
                                        .strong(),
                                )
                                .fill(theme::BRAND)
                                .corner_radius(4);
                                if ui.add(save_btn).clicked() {
                                    download_action = Some((
                                        job.id.clone(),
                                        job.output_ext.clone(),
                                        job.file_name.clone(),
                                    ));
                                }
                            } else if job.downloaded {
                                ui.label(RichText::new("✓ Saved").small().color(theme::BRAND));
                                if let Some(ref saved) = job.saved_path {
                                    if ui
                                        .small_button("View")
                                        .on_hover_text("Preview / open file")
                                        .clicked()
                                    {
                                        open_action = Some(saved.clone());
                                    }
                                    if ui
                                        .small_button("Folder")
                                        .on_hover_text("Open containing folder")
                                        .clicked()
                                    {
                                        open_folder_action = Some(saved.clone());
                                    }
                                    if ui
                                        .small_button("Copy path")
                                        .on_hover_text("Copy file path to clipboard")
                                        .clicked()
                                    {
                                        copy_path_action = Some(saved.clone());
                                    }
                                }
                            }

                            // Cancel button for non-terminal jobs
                            if !job.state.is_terminal() {
                                let cancel_btn = egui::Button::new(
                                    RichText::new("Cancel").small().color(theme::text_muted()),
                                )
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::new(1.0, theme::border_light()))
                                .corner_radius(4);
                                if ui
                                    .add(cancel_btn)
                                    .on_hover_text("Stop tracking this job")
                                    .clicked()
                                {
                                    cancel_action = Some(job.id.clone());
                                }
                            }

                            if matches!(job.state, JobState::Failed(_)) && job.source_path.is_some()
                            {
                                let retry_btn = egui::Button::new(
                                    RichText::new("↺ Retry")
                                        .small()
                                        .color(theme::ON_BRAND)
                                        .strong(),
                                )
                                .fill(theme::WARN)
                                .corner_radius(4);
                                if ui.add(retry_btn).clicked() {
                                    retry_action =
                                        Some((job.operation.clone(), job.source_path.clone()));
                                }
                            }
                        });
                    });

                    if let JobState::Failed(ref err) = job.state {
                        let friendly = job.state.friendly_error().unwrap_or_else(|| err.clone());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(friendly).small().color(theme::ERROR));
                            if ui.small_button("details").on_hover_text(err).clicked() {
                                self.ctx.copy_text(err.clone());
                            }
                        });
                    }
                });

                let accent_rect = egui::Rect::from_min_size(
                    r.response.rect.min,
                    egui::vec2(3.0, r.response.rect.height()),
                );
                ui.painter()
                    .rect_filled(accent_rect, egui::CornerRadius::ZERO, accent_color);

                ui.add_space(4.0);
            }
        });

        for (job_id, path) in preview_loads {
            self.preview_requested.insert(job_id.clone());
            self.spawn_load_preview(job_id, path);
        }

        if let Some((job_id, ext, file_name)) = download_action {
            self.download_job(&job_id, &ext, &file_name);
        }
        if let Some((op, src)) = retry_action {
            let src_clone = src.clone();
            self.retry_job(&op, src_clone.as_ref());
        }
        if let Some(path) = open_action {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let is_image = matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" | "tif" | "avif"
            );
            if is_image {
                if self.preview_file.as_deref() != Some(&path) {
                    self.preview_request_id += 1;
                    self.preview_file = Some(path);
                    self.preview_file_texture = None;
                    self.preview_loading = false;
                    self.preview_load_failed = false;
                    self.preview_load_error = None;
                }
            } else if let Some(parent) = path.parent().map(|p| p.to_path_buf()) {
                std::thread::spawn(move || {
                    let _ = std::process::Command::new("explorer").arg(parent).spawn();
                });
            }
        }

        if let Some(path) = open_folder_action {
            let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or(path);
            std::thread::spawn(move || {
                let _ = open::that(parent);
            });
        }

        if let Some(path) = copy_path_action {
            let path_str = path.to_string_lossy().to_string();
            ui.ctx().copy_text(path_str);
            self.status = Some(StatusMsg::ok("Path copied to clipboard"));
        }

        if let Some(job_id) = cancel_action {
            self.cancelled_jobs.insert(job_id);
        }
    }
}

// -----------------------------------------------------------------------
// eframe::App
// -----------------------------------------------------------------------

impl eframe::App for RendriftApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Always re-apply theme each frame — eframe resets visuals between frames
        Self::apply_theme(&ctx, &self.settings.theme_mode);

        // Handle drag-and-drop
        let dropped = ctx.input(|i| i.raw.dropped_files.first().cloned());
        if let Some(dropped_file) = dropped {
            if let Some(path) = dropped_file.path {
                self.drag_over = false;
                self.set_file_from_drop(path);
            }
        }
        let hovered = ctx.input(|i| !i.raw.hovered_files.is_empty());
        self.drag_over = hovered;

        // Rescan folder when operation changes
        if self.prev_op != self.selected_op {
            self.prev_op = self.selected_op.clone();
            if self.folder_path.is_some() {
                self.rescan_folder();
            }
            if self.selected_op == Operation::OptimizeImage {
                if let Some(path) = self.selected_file.clone() {
                    if let Ok((w, h)) = image::image_dimensions(&path) {
                        self.params.optimize_width = w.to_string();
                        self.params.optimize_height = h.to_string();
                    }
                } else if self.folder_path.is_some() {
                    self.params.optimize_width.clear();
                    self.params.optimize_height.clear();
                }
            }
        }

        self.process_messages();

        // Keyboard shortcuts
        let shortcuts_enabled =
            !ctx.egui_wants_keyboard_input() && !self.show_settings && !self.show_profiles_window;
        let modal_open = self.show_settings || self.show_profiles_window;
        let (ctrl_o, ctrl_enter, escape_pressed) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::O) && i.modifiers.ctrl && shortcuts_enabled,
                i.key_pressed(egui::Key::Enter) && i.modifiers.ctrl && shortcuts_enabled,
                i.key_pressed(egui::Key::Escape) && modal_open,
            )
        });
        if escape_pressed {
            if self.show_settings {
                self.show_settings = false;
                self.settings_temp = self.settings.clone();
            }
            self.show_profiles_window = false;
            self.show_rotate_confirm = false;
        }
        if ctrl_o {
            self.pick_file();
        }
        if ctrl_enter {
            let has_file = self.selected_file.is_some();
            let has_folder = !self.folder_files.is_empty();
            let has_key = !self.settings.api_key.is_empty();
            let file_too_large = self
                .file_info
                .as_ref()
                .zip(self.billing_info.as_ref())
                .map(|(fi, b)| fi.size_mb() > b.quota.max_file_mb as f64)
                .unwrap_or(false);
            let folder_too_large = self.folder_too_large;
            if (has_file || has_folder) && has_key && !file_too_large && !folder_too_large {
                if has_folder {
                    self.submit_folder_jobs();
                } else {
                    self.submit_job();
                }
            }
        }

        self.poll_active_jobs();

        if self.jobs.iter().any(|j| !j.state.is_terminal()) {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }

        // Overlay windows
        if self.show_settings {
            self.render_settings_window(&ctx);
        }
        if self.show_profiles_window {
            self.render_profiles_window(&ctx);
        }
        if self.show_usage_window {
            self.render_usage_window(&ctx);
        }
        if self.preview_file.is_some() {
            self.render_preview_window(&ctx);
        }

        // Paint full UI background first (panels may be transparent in show_inside)
        ui.painter().rect_filled(ui.max_rect(), egui::CornerRadius::ZERO, theme::bg());

        // Top bar
        egui::Panel::top("header")
            .frame(egui::Frame::new())
            .show_inside(ui, |ui| {
                // Use Frame::show() which reliably paints fills (unlike Panel frame)
                egui::Frame::new()
                    .fill(theme::surface())
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .stroke(egui::Stroke::new(1.0, theme::border()))
                    .show(ui, |ui| {
                        self.render_top_bar(ui);
                    });
            });

        // Status bar
        egui::Panel::bottom("status_bar")
            .frame(egui::Frame::new())
            .show_inside(ui, |ui| {
                // Use Frame::show() which reliably paints fills (unlike Panel frame)
                egui::Frame::new()
                    .fill(theme::surface())
                    .inner_margin(egui::Margin::symmetric(12, 5))
                    .stroke(egui::Stroke::new(1.0, theme::border()))
                    .show(ui, |ui| {
                        if let Some(ref s) = self.status {
                            let (color, icon) = if s.is_error {
                                (theme::ERROR, "⊘ ")
                            } else {
                                (theme::BRAND, "✓ ")
                            };
                            ui.label(
                                RichText::new(format!("{}{}", icon, s.text))
                                    .small()
                                    .color(color),
                            );
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Ready to process files")
                                        .small()
                                        .color(theme::text_dim()),
                                );
                                ui.label(
                                    RichText::new("  ·  Ctrl+O to open  ·  Ctrl+Enter to submit")
                                        .size(9.5)
                                        .color(theme::text_dim()),
                                );
                            });
                        }
                    });
            });

        // Main content
        let available = ui.available_size();
        let fb_width = 240.0_f32;
        let remaining_x = (available.x - fb_width - 4.0).max(0.0);
        let left_width = (remaining_x * 0.45).max(280.0).min(420.0);

        ui.horizontal_top(|ui| {
            // File browser side panel
            ui.allocate_ui(egui::vec2(fb_width, available.y), |ui| {
                ui.vertical(|ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(8))
                        .fill(theme::surface())
                        .show(ui, |ui| {
                            self.render_file_browser_panel(ui);
                        });
                });
            });
            ui.separator();
            // Submit panel
            ui.allocate_ui(egui::vec2(left_width, available.y), |ui| {
                ui.vertical(|ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(12))
                        .fill(theme::bg())
                        .show(ui, |ui| {
                            self.render_submit_panel(ui);
                        });
                });
            });
            ui.separator();
            // Jobs panel
            ui.vertical(|ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(12))
                    .fill(theme::bg())
                    .show(ui, |ui| {
                        self.render_jobs_panel(ui);
                    });
            });
        });
    }
}

// -----------------------------------------------------------------------
// Helpers
// -----------------------------------------------------------------------

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(windows)]
    {
        // Load Segoe UI for much better Unicode coverage (arrows, symbols, etc.)
        let fonts_dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        // Load Segoe UI as primary, then symbol/emoji fonts as fallbacks
        let font_files = [
            ("SegoeUI", fonts_dir.join("segoeui.ttf"), 0usize),
            ("SegoeUIEmoji", fonts_dir.join("seguiemj.ttf"), 1),
            ("SegoeSymbol", fonts_dir.join("seguisym.ttf"), 2),
        ];
        for (name, path, priority) in font_files {
            if let Ok(data) = std::fs::read(&path) {
                fonts
                    .font_data
                    .insert(name.to_string(), egui::FontData::from_owned(data).into());
                let props = fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default();
                if priority == 0 {
                    props.insert(0, name.to_string());
                } else {
                    props.push(name.to_string());
                }
            }
        }
    }
    ctx.set_fonts(fonts);
}

fn format_bytes(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1_048_576 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    }
}

#[cfg(windows)]
fn system_drives() -> Vec<PathBuf> {
    ('A'..='Z')
        .map(|c| PathBuf::from(format!("{c}:\\")))
        .filter(|p| p.exists())
        .collect()
}

#[cfg(not(windows))]
fn system_drives() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

fn param_row(ui: &mut Ui, label: &str, add_contents: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [150.0, ui.spacing().interact_size.y],
            egui::Label::new(label),
        );
        add_contents(ui);
    });
    ui.add_space(4.0);
}

fn insert_if_nonempty(map: &mut HashMap<String, String>, key: &str, val: &str) {
    let trimmed = val.trim();
    if !trimmed.is_empty() {
        map.insert(key.to_string(), trimmed.to_string());
    }
}

fn combo_str(ui: &mut Ui, id: &str, current: &mut String, options: &[&str]) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(current.as_str())
        .width(120.0)
        .show_ui(ui, |ui| {
            for &opt in options {
                ui.selectable_value(current, opt.to_string(), opt);
            }
        });
}

fn first_chars(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

fn last_chars(value: &str, count: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    let start = chars.len().saturating_sub(count);
    chars[start..].iter().collect()
}

fn truncate_chars(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

fn csv_field(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn file_type_mismatch(op: &Operation, ext: &str) -> Option<&'static str> {
    let is_video = matches!(
        ext,
        "mp4" | "webm" | "mov" | "avi" | "mkv" | "flv" | "wmv" | "m4v" | "ts"
    );
    let is_audio = matches!(ext, "mp3" | "wav" | "aac" | "ogg" | "flac" | "m4a" | "wma");
    let is_image = matches!(
        ext,
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "avif" | "ico"
    );
    match op {
        Operation::Thumbnail
        | Operation::TranscodeVideo
        | Operation::Gif
        | Operation::Poster
        | Operation::ExtractAudio => {
            if !is_video {
                Some("! Expects a video file")
            } else {
                None
            }
        }
        Operation::Trim => {
            if !is_audio && !is_video {
                Some("! Expects audio or video")
            } else {
                None
            }
        }
        Operation::NormalizeAudio | Operation::ConvertAudio => {
            if !is_audio {
                Some("! Expects an audio file")
            } else {
                None
            }
        }
        Operation::Waveform => {
            if !is_audio && !is_video {
                Some("! Expects audio or video")
            } else {
                None
            }
        }
        Operation::OptimizeImage | Operation::ConvertImage => {
            if !is_image {
                Some("! Expects an image file")
            } else {
                None
            }
        }
        Operation::Probe | Operation::StripMetadata => None,
    }
}

fn format_elapsed(since: &std::time::SystemTime) -> String {
    let elapsed = since.elapsed().unwrap_or_default();
    let s = elapsed.as_secs();
    if s < 60 {
        format!("{}s ago", s)
    } else if s < 3600 {
        format!("{}m ago", s / 60)
    } else {
        format!("{}h {}m ago", s / 3600, (s % 3600) / 60)
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use crate::operations::Operation;

    #[test]
    fn file_type_mismatch_video_ops() {
        assert!(file_type_mismatch(&Operation::Thumbnail, "mp4").is_none());
        assert!(file_type_mismatch(&Operation::Thumbnail, "mov").is_none());
        assert!(file_type_mismatch(&Operation::Thumbnail, "mp3").is_some());
        assert!(file_type_mismatch(&Operation::Thumbnail, "jpg").is_some());
        assert!(file_type_mismatch(&Operation::TranscodeVideo, "avi").is_none());
        assert!(file_type_mismatch(&Operation::TranscodeVideo, "png").is_some());
        assert!(file_type_mismatch(&Operation::Gif, "webm").is_none());
        assert!(file_type_mismatch(&Operation::Gif, "wav").is_some());
        assert!(file_type_mismatch(&Operation::Poster, "mkv").is_none());
        assert!(file_type_mismatch(&Operation::ExtractAudio, "mp4").is_none());
        assert!(file_type_mismatch(&Operation::ExtractAudio, "mp3").is_some());
    }

    #[test]
    fn file_type_mismatch_audio_ops() {
        assert!(file_type_mismatch(&Operation::NormalizeAudio, "mp3").is_none());
        assert!(file_type_mismatch(&Operation::NormalizeAudio, "wav").is_none());
        assert!(file_type_mismatch(&Operation::NormalizeAudio, "mp4").is_some());
        assert!(file_type_mismatch(&Operation::ConvertAudio, "aac").is_none());
        assert!(file_type_mismatch(&Operation::ConvertAudio, "png").is_some());
    }

    #[test]
    fn file_type_mismatch_image_ops() {
        assert!(file_type_mismatch(&Operation::OptimizeImage, "jpg").is_none());
        assert!(file_type_mismatch(&Operation::OptimizeImage, "png").is_none());
        assert!(file_type_mismatch(&Operation::OptimizeImage, "webp").is_none());
        assert!(file_type_mismatch(&Operation::OptimizeImage, "mp4").is_some());
        assert!(file_type_mismatch(&Operation::ConvertImage, "png").is_none());
        assert!(file_type_mismatch(&Operation::ConvertImage, "mp3").is_some());
    }

    #[test]
    fn file_type_mismatch_neutral_ops() {
        assert!(file_type_mismatch(&Operation::Probe, "mp4").is_none());
        assert!(file_type_mismatch(&Operation::Probe, "mp3").is_none());
        assert!(file_type_mismatch(&Operation::Probe, "png").is_none());
        assert!(file_type_mismatch(&Operation::StripMetadata, "jpg").is_none());
    }

    #[test]
    fn file_type_mismatch_trim_waveform() {
        assert!(file_type_mismatch(&Operation::Trim, "mp4").is_none());
        assert!(file_type_mismatch(&Operation::Trim, "mp3").is_none());
        assert!(file_type_mismatch(&Operation::Trim, "png").is_some());
        assert!(file_type_mismatch(&Operation::Waveform, "wav").is_none());
        assert!(file_type_mismatch(&Operation::Waveform, "mp4").is_none());
        assert!(file_type_mismatch(&Operation::Waveform, "jpg").is_some());
    }

    #[test]
    fn format_elapsed_seconds() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::now() - Duration::from_secs(30);
        let s = format_elapsed(&t);
        assert!(s.ends_with("s ago"), "got: {s}");
    }

    #[test]
    fn format_elapsed_minutes() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::now() - Duration::from_secs(125);
        let s = format_elapsed(&t);
        assert!(s.ends_with("m ago"), "got: {s}");
        assert!(s.starts_with("2"), "got: {s}");
    }

    #[test]
    fn format_elapsed_hours() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::now() - Duration::from_secs(7500);
        let s = format_elapsed(&t);
        assert!(s.contains('h'), "got: {s}");
    }
}
