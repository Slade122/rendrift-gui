use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JobState {
    Queued,
    Processing,
    Completed,
    Failed(String),
    Cancelled,
}

impl JobState {
    pub fn from_api(status: &str, error: Option<&str>) -> Self {
        match status {
            "processing" => JobState::Processing,
            "completed" => JobState::Completed,
            "failed" => JobState::Failed(error.unwrap_or("Unknown error").to_string()),
            _ => JobState::Queued,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, JobState::Completed | JobState::Failed(_) | JobState::Cancelled)
    }

    pub fn label(&self) -> &str {
        match self {
            JobState::Queued => "queued",
            JobState::Processing => "processing",
            JobState::Completed => "done",
            JobState::Failed(_) => "failed",
            JobState::Cancelled => "cancelled",
        }
    }

    pub fn friendly_error(&self) -> Option<String> {
        match self {
            JobState::Failed(error) => Some(crate::api::friendly_error_message(error)),
            _ => None,
        }
    }

    pub fn icon(&self) -> &str {
        match self {
            JobState::Queued => "○",
            JobState::Processing => "●",
            JobState::Completed => "✓",
            JobState::Failed(_) => "✗",
            JobState::Cancelled => "✕",
        }
    }

    pub fn color(&self) -> egui::Color32 {
        match self {
            JobState::Queued => egui::Color32::from_rgb(160, 160, 160),
            JobState::Processing => egui::Color32::from_rgb(100, 180, 255),
            JobState::Completed => egui::Color32::from_rgb(100, 210, 100),
            JobState::Failed(_) => egui::Color32::from_rgb(220, 80, 80),
            JobState::Cancelled => egui::Color32::from_rgb(130, 130, 140),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub operation: String,
    pub file_name: String,
    pub state: JobState,
    pub submitted_at: SystemTime,
    pub output_ext: String,
    /// Original input file path — used for auto-save to the same directory
    #[serde(default)]
    pub source_path: Option<PathBuf>,
    /// Where the result was saved after download (enables "Open" button)
    #[serde(default)]
    pub saved_path: Option<PathBuf>,
    /// Whether the result has been downloaded/saved
    #[serde(default)]
    pub downloaded: bool,
    /// Batch group ID (set to a shared u64 for all jobs in a folder batch)
    #[serde(default)]
    pub batch_tag: Option<u64>,
    #[serde(skip)]
    pub last_polled: Option<Instant>,
    #[serde(skip)]
    pub poll_in_flight: bool,
}

impl Job {
    pub fn new(
        id: String,
        operation: String,
        file_name: String,
        output_ext: String,
        source_path: Option<PathBuf>,
    ) -> Self {
        Self {
            id,
            operation,
            file_name,
            state: JobState::Queued,
            submitted_at: SystemTime::now(),
            output_ext,
            source_path,
            saved_path: None,
            downloaded: false,
            batch_tag: None,
            last_polled: None,
            poll_in_flight: false,
        }
    }

    pub fn needs_poll(&self) -> bool {
        if self.state.is_terminal() || self.poll_in_flight {
            return false;
        }
        match self.last_polled {
            None => true,
            Some(t) => t.elapsed() >= Duration::from_secs(2),
        }
    }
}

// --- Persistence ---

#[derive(Serialize, Deserialize, Default)]
struct PersistedJobs {
    jobs: Vec<Job>,
}

fn jobs_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|p| p.join("rendrift-gui").join("jobs.json"))
}

pub fn load_jobs() -> Vec<Job> {
    let Some(path) = jobs_path() else {
        return vec![];
    };
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<PersistedJobs>(&s).ok())
        .map(|p| p.jobs)
        .unwrap_or_default()
}

pub fn save_jobs(jobs: &[Job]) {
    let Some(path) = jobs_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let persisted = PersistedJobs {
        jobs: jobs.to_vec(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&persisted) {
        let _ = std::fs::write(path, json);
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── JobState::from_api ───────────────────────────────────────────────────

    #[test]
    fn from_api_processing() {
        assert_eq!(JobState::from_api("processing", None), JobState::Processing);
    }

    #[test]
    fn from_api_completed() {
        assert_eq!(JobState::from_api("completed", None), JobState::Completed);
    }

    #[test]
    fn from_api_failed_with_error() {
        assert_eq!(
            JobState::from_api("failed", Some("disk full")),
            JobState::Failed("disk full".to_string())
        );
    }

    #[test]
    fn from_api_failed_no_error_message() {
        assert_eq!(
            JobState::from_api("failed", None),
            JobState::Failed("Unknown error".to_string())
        );
    }

    #[test]
    fn from_api_unknown_status_is_queued() {
        assert_eq!(JobState::from_api("pending", None), JobState::Queued);
        assert_eq!(JobState::from_api("", None), JobState::Queued);
    }

    // ── JobState::is_terminal ────────────────────────────────────────────────

    #[test]
    fn is_terminal_for_all_states() {
        assert!(!JobState::Queued.is_terminal());
        assert!(!JobState::Processing.is_terminal());
        assert!(JobState::Completed.is_terminal());
        assert!(JobState::Failed("e".into()).is_terminal());
        assert!(JobState::Cancelled.is_terminal());
    }

    // ── JobState label / icon ────────────────────────────────────────────────

    #[test]
    fn label_all_states() {
        assert_eq!(JobState::Queued.label(), "queued");
        assert_eq!(JobState::Processing.label(), "processing");
        assert_eq!(JobState::Completed.label(), "done");
        assert_eq!(JobState::Failed("x".into()).label(), "failed");
        assert_eq!(JobState::Cancelled.label(), "cancelled");
    }

    #[test]
    fn icon_all_states() {
        assert_eq!(JobState::Queued.icon(), "○");
        assert_eq!(JobState::Processing.icon(), "●");
        assert_eq!(JobState::Completed.icon(), "✓");
        assert_eq!(JobState::Failed("x".into()).icon(), "✗");
        assert_eq!(JobState::Cancelled.icon(), "✕");
    }

    #[test]
    fn friendly_error_maps_for_display_but_preserves_raw_state() {
        let state = JobState::Failed("401 unauthorized".into());
        assert_eq!(state, JobState::Failed("401 unauthorized".into()));
        assert_eq!(
            state.friendly_error().as_deref(),
            Some("Your account key isn't working — check it in Settings")
        );
    }

    // ── Job::new ─────────────────────────────────────────────────────────────

    #[test]
    fn job_new_initial_state() {
        let job = Job::new(
            "abc".to_string(),
            "optimize_image".to_string(),
            "photo.jpg".to_string(),
            "jpg".to_string(),
            Some(PathBuf::from("/tmp/photo.jpg")),
        );
        assert_eq!(job.id, "abc");
        assert_eq!(job.operation, "optimize_image");
        assert_eq!(job.file_name, "photo.jpg");
        assert_eq!(job.output_ext, "jpg");
        assert_eq!(job.state, JobState::Queued);
        assert!(!job.downloaded);
        assert!(job.saved_path.is_none());
        assert!(job.batch_tag.is_none());
        assert!(job.last_polled.is_none());
        assert!(!job.poll_in_flight);
    }

    // ── Job::needs_poll ──────────────────────────────────────────────────────

    #[test]
    fn needs_poll_fresh_job() {
        let job = Job::new("x".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        assert!(job.needs_poll());
    }

    #[test]
    fn needs_poll_false_when_completed() {
        let mut job = Job::new("x".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        job.state = JobState::Completed;
        assert!(!job.needs_poll());
    }

    #[test]
    fn needs_poll_false_when_failed() {
        let mut job = Job::new("x".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        job.state = JobState::Failed("err".into());
        assert!(!job.needs_poll());
    }

    #[test]
    fn needs_poll_false_when_in_flight() {
        let mut job = Job::new("x".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        job.poll_in_flight = true;
        assert!(!job.needs_poll());
    }

    #[test]
    fn needs_poll_false_when_just_polled() {
        let mut job = Job::new("x".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        job.last_polled = Some(Instant::now());
        assert!(!job.needs_poll()); // within the 2-second window
    }

    // ── Persistence JSON round-trip ──────────────────────────────────────────

    #[test]
    fn jobs_json_round_trip() {
        let mut j2 = Job::new(
            "j2".into(),
            "gif".into(),
            "b.mp4".into(),
            "gif".into(),
            None,
        );
        j2.state = JobState::Completed;
        j2.downloaded = true;
        j2.batch_tag = Some(42);

        let jobs = vec![
            Job::new(
                "j1".into(),
                "optimize_image".into(),
                "a.jpg".into(),
                "jpg".into(),
                None,
            ),
            j2,
        ];
        let persisted = PersistedJobs { jobs };
        let json = serde_json::to_string_pretty(&persisted).unwrap();
        let loaded: PersistedJobs = serde_json::from_str(&json).unwrap();

        assert_eq!(loaded.jobs.len(), 2);
        assert_eq!(loaded.jobs[0].id, "j1");
        assert_eq!(loaded.jobs[0].state, JobState::Queued);
        assert_eq!(loaded.jobs[1].id, "j2");
        assert_eq!(loaded.jobs[1].state, JobState::Completed);
        assert!(loaded.jobs[1].downloaded);
        assert_eq!(loaded.jobs[1].batch_tag, Some(42));
        // Skipped fields are reset to defaults
        assert!(loaded.jobs[1].last_polled.is_none());
        assert!(!loaded.jobs[1].poll_in_flight);
    }

    #[test]
    fn failed_state_serializes_error_string() {
        let mut job = Job::new("e1".into(), "op".into(), "f.jpg".into(), "jpg".into(), None);
        job.state = JobState::Failed("quota exceeded".into());
        let persisted = PersistedJobs { jobs: vec![job] };
        let json = serde_json::to_string(&persisted).unwrap();
        let loaded: PersistedJobs = serde_json::from_str(&json).unwrap();
        assert_eq!(
            loaded.jobs[0].state,
            JobState::Failed("quota exceeded".to_string())
        );
    }
}
