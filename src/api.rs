use anyhow::{anyhow, Context};
use reqwest::multipart;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

#[derive(Deserialize, Debug, Clone)]
pub struct JobSubmitResponse {
    pub job_id: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct JobStatusResponse {
    pub status: String,
    pub error: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct UsageInfo {
    pub plan: String,
    pub usage_this_month: u64,
    pub limit: u64,
    pub remaining: u64,
    #[allow(dead_code)]
    pub reset_at: String,
}

fn upload_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(600)) // 10 min for large uploads
        .build()
}

fn api_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
}

fn map_http_error(status: reqwest::StatusCode, body: &str) -> anyhow::Error {
    match status.as_u16() {
        401 => anyhow!("Your account key isn't working — check it in Settings"),
        403 => anyhow!("Access denied — check your account key"),
        429 => anyhow!("You've reached your monthly limit — upgrade at rendrift.io/pricing"),
        413 => anyhow!("This file is too big for your current plan"),
        400 | 422 => anyhow!("Invalid parameters: {body}"),
        500 | 503 => anyhow!("Rendrift is temporarily unavailable — try again in a moment"),
        501..=599 => anyhow!("Rendrift is temporarily unavailable — try again in a moment"),
        code => anyhow!("API error {code}: {body}"),
    }
}

fn map_request_error(error: reqwest::Error, fallback: &str) -> anyhow::Error {
    if error.is_timeout() {
        anyhow!("Can't reach the server — check your internet connection")
    } else {
        anyhow!("{fallback}: {error}")
    }
}

pub fn friendly_error_message(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("401")
        || lower.contains("unauthorized")
        || lower.contains("invalid api key")
        || lower.contains("account key isn't working")
    {
        "Your account key isn't working — check it in Settings".to_string()
    } else if lower.contains("403")
        || lower.contains("forbidden")
        || lower.contains("access denied")
    {
        "Access denied — check your account key".to_string()
    } else if lower.contains("429")
        || lower.contains("rate limit")
        || lower.contains("quota")
        || lower.contains("monthly limit")
    {
        "You've reached your monthly limit — upgrade at rendrift.io/pricing".to_string()
    } else if lower.contains("413")
        || lower.contains("payload too large")
        || lower.contains("file too large")
        || lower.contains("too big for your current plan")
        || lower.contains("too large for your plan")
    {
        "This file is too big for your current plan".to_string()
    } else if lower.contains("500")
        || lower.contains("503")
        || lower.contains("server error")
        || lower.contains("service unavailable")
        || lower.contains("temporarily unavailable")
    {
        "Rendrift is temporarily unavailable — try again in a moment".to_string()
    } else if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("deadline has elapsed")
    {
        "Can't reach the server — check your internet connection".to_string()
    } else {
        raw.to_string()
    }
}

pub async fn submit_job(
    base_url: &str,
    api_key: &str,
    endpoint: &str,
    file_path: &Path,
    params: HashMap<String, String>,
) -> anyhow::Result<String> {
    let client = upload_client()?;

    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();

    // Stream the file directly — avoids loading large media into memory
    let file = tokio::fs::File::open(file_path)
        .await
        .context("Failed to open file")?;
    let file_size = tokio::fs::metadata(file_path)
        .await
        .context("Failed to read file metadata")?
        .len();

    let file_part = multipart::Part::stream_with_length(file, file_size)
        .file_name(filename)
        .mime_str("application/octet-stream")?;

    let mut form = multipart::Form::new().part("file", file_part);
    for (k, v) in params {
        form = form.text(k, v);
    }

    let url = format!("{}/v1/{}", base_url, endpoint);
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .multipart(form)
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error while uploading"))?;

    let status = resp.status();
    if !status.is_success() && status.as_u16() != 202 {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }

    let job: JobSubmitResponse = resp.json().await.context("Failed to parse job response")?;
    Ok(job.job_id)
}

pub async fn get_job_status(
    base_url: &str,
    api_key: &str,
    job_id: &str,
) -> anyhow::Result<JobStatusResponse> {
    let client = api_client()?;
    let url = format!("{}/v1/jobs/{}", base_url, job_id);
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error polling job"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }

    Ok(resp.json().await.context("Failed to parse job status")?)
}

pub async fn download_result(
    base_url: &str,
    api_key: &str,
    job_id: &str,
    save_path: &Path,
) -> anyhow::Result<()> {
    let client = upload_client()?;
    let url = format!("{}/v1/jobs/{}/result", base_url, job_id);
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error downloading result"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }

    let bytes = resp.bytes().await.context("Failed to read response body")?;
    tokio::fs::write(save_path, bytes)
        .await
        .context("Failed to write file")?;
    Ok(())
}

pub async fn get_usage(base_url: &str, api_key: &str) -> anyhow::Result<UsageInfo> {
    let client = api_client()?;
    let url = format!("{}/v1/usage", base_url);
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error fetching usage"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }

    Ok(resp
        .json()
        .await
        .context("Failed to parse usage response")?)
}

// ── Extended usage / billing ──────────────────────────────────────────────────

#[derive(Deserialize, Debug, Clone)]
pub struct EndpointUsage {
    pub operation: String,
    pub calls: u64,
    pub avg_duration_ms: f64,
    pub total_bytes: u64,
}

#[derive(Deserialize, Debug, Clone)]
pub struct RecentCall {
    pub operation: String,
    // Server returns 0/1 integer, not JSON boolean
    #[serde(deserialize_with = "deserialize_int_bool")]
    pub success: bool,
    pub error: Option<String>,
    pub duration_ms: u64,
    pub file_size_mb: Option<String>,
    pub created_at: String,
}

fn deserialize_int_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = bool;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "bool or integer")
        }
        fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<bool, E> {
            Ok(v)
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<bool, E> {
            Ok(v != 0)
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<bool, E> {
            Ok(v != 0)
        }
    }
    d.deserialize_any(Visitor)
}

#[derive(Deserialize, Debug, Clone)]
pub struct UsageDetailsInfo {
    pub plan: String,
    pub usage_this_month: u64,
    pub limit: u64,
    pub remaining: u64,
    pub usage_percent: u64,
    pub reset_at: String,
    pub by_endpoint: Vec<EndpointUsage>,
    pub recent_calls: Vec<RecentCall>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct BillingQuota {
    pub operations: u64,
    pub max_file_mb: u64,
    pub max_duration_sec: u64,
    #[serde(default = "default_concurrent_jobs")]
    pub max_concurrent_jobs: u64,
}

fn default_concurrent_jobs() -> u64 {
    2
}

#[derive(Deserialize, Debug, Clone)]
pub struct BillingInfo {
    pub plan: String,
    pub price: u64,
    pub quota: BillingQuota,
    pub billing_email: String,
    pub created_at: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct KeyInfo {
    pub id: String,
    pub name: String,
    pub plan: String,
    pub created_at: String,
    pub active: bool,
    pub key_preview: String,
}

#[derive(Deserialize, Debug, Clone)]
struct RotateKeyResponse {
    pub new_key: String,
}

pub async fn get_usage_details(base_url: &str, api_key: &str) -> anyhow::Result<UsageDetailsInfo> {
    let client = api_client()?;
    let resp = client
        .get(format!("{}/v1/usage/details", base_url))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error fetching usage details"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }
    Ok(resp.json().await.context("Failed to parse usage details")?)
}

pub async fn get_billing_info(base_url: &str, api_key: &str) -> anyhow::Result<BillingInfo> {
    let client = api_client()?;
    let resp = client
        .get(format!("{}/v1/billing/info", base_url))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error fetching billing info"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }
    Ok(resp.json().await.context("Failed to parse billing info")?)
}

pub async fn list_api_keys(base_url: &str, api_key: &str) -> anyhow::Result<Vec<KeyInfo>> {
    #[derive(Deserialize)]
    struct Resp {
        keys: Vec<KeyInfo>,
    }
    let client = api_client()?;
    let resp = client
        .get(format!("{}/v1/api-keys", base_url))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error listing API keys"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }
    Ok(resp
        .json::<Resp>()
        .await
        .context("Failed to parse key list")?
        .keys)
}

pub async fn rotate_api_key(base_url: &str, api_key: &str, key_id: &str) -> anyhow::Result<String> {
    let client = api_client()?;
    let resp = client
        .post(format!("{}/v1/api-keys/{}/rotate", base_url, key_id))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await
        .map_err(|error| map_request_error(error, "Network error rotating key"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }
    Ok(resp
        .json::<RotateKeyResponse>()
        .await
        .context("Failed to parse rotate response")?
        .new_key)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── deserialize_int_bool ─────────────────────────────────────────────────

    #[derive(serde::Deserialize)]
    struct BoolWrapper {
        #[serde(deserialize_with = "deserialize_int_bool")]
        val: bool,
    }

    fn parse_bool(json: &str) -> bool {
        serde_json::from_str::<BoolWrapper>(json).unwrap().val
    }

    #[test]
    fn int_bool_zero_is_false() {
        assert!(!parse_bool(r#"{"val": 0}"#));
    }

    #[test]
    fn int_bool_one_is_true() {
        assert!(parse_bool(r#"{"val": 1}"#));
    }

    #[test]
    fn int_bool_native_true() {
        assert!(parse_bool(r#"{"val": true}"#));
    }

    #[test]
    fn int_bool_native_false() {
        assert!(!parse_bool(r#"{"val": false}"#));
    }

    // ── RecentCall deserialization ───────────────────────────────────────────

    #[test]
    fn recent_call_integer_success_one() {
        let json = r#"{
            "operation": "optimize_image",
            "success": 1,
            "error": null,
            "duration_ms": 516,
            "file_size_mb": "1.63",
            "created_at": "2026-05-09T12:00:11Z"
        }"#;
        let call: RecentCall = serde_json::from_str(json).unwrap();
        assert!(call.success);
        assert_eq!(call.operation, "optimize_image");
        assert_eq!(call.duration_ms, 516);
        assert_eq!(call.file_size_mb.as_deref(), Some("1.63"));
    }

    #[test]
    fn recent_call_integer_success_zero() {
        let json = r#"{
            "operation": "transcode_video",
            "success": 0,
            "error": "ffmpeg error",
            "duration_ms": 100,
            "file_size_mb": null,
            "created_at": "2026-05-09T12:00:00Z"
        }"#;
        let call: RecentCall = serde_json::from_str(json).unwrap();
        assert!(!call.success);
        assert_eq!(call.error.as_deref(), Some("ffmpeg error"));
    }

    #[test]
    fn recent_call_native_bool_success() {
        let json = r#"{
            "operation": "gif",
            "success": true,
            "error": null,
            "duration_ms": 200,
            "file_size_mb": null,
            "created_at": "2026-05-09T10:00:00Z"
        }"#;
        let call: RecentCall = serde_json::from_str(json).unwrap();
        assert!(call.success);
    }

    // ── UsageDetailsInfo deserialization ─────────────────────────────────────

    #[test]
    fn usage_details_full_roundtrip() {
        let json = r#"{
            "plan": "free",
            "usage_this_month": 6,
            "limit": 500,
            "remaining": 494,
            "usage_percent": 1,
            "reset_at": "2026-06-08T11:59:25Z",
            "by_endpoint": [
                {"operation": "optimize_image", "calls": 6, "avg_duration_ms": 481.67, "total_bytes": 6697761}
            ],
            "recent_calls": [
                {"operation": "optimize_image", "success": 1, "error": null, "duration_ms": 516, "file_size_mb": "1.63", "created_at": "2026-05-09T12:00:11Z"}
            ]
        }"#;
        let info: UsageDetailsInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.plan, "free");
        assert_eq!(info.usage_this_month, 6);
        assert_eq!(info.limit, 500);
        assert_eq!(info.remaining, 494);
        assert_eq!(info.usage_percent, 1);
        assert_eq!(info.by_endpoint.len(), 1);
        assert_eq!(info.by_endpoint[0].calls, 6);
        assert!((info.by_endpoint[0].avg_duration_ms - 481.67).abs() < 0.01);
        assert_eq!(info.recent_calls.len(), 1);
        assert!(info.recent_calls[0].success);
    }

    #[test]
    fn usage_details_empty_arrays() {
        let json = r#"{
            "plan": "free",
            "usage_this_month": 0,
            "limit": 500,
            "remaining": 500,
            "usage_percent": 0,
            "reset_at": "2026-06-08T00:00:00Z",
            "by_endpoint": [],
            "recent_calls": []
        }"#;
        let info: UsageDetailsInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.usage_this_month, 0);
        assert!(info.by_endpoint.is_empty());
        assert!(info.recent_calls.is_empty());
    }

    // ── BillingQuota / BillingInfo deserialization ───────────────────────────

    #[test]
    fn billing_quota_default_concurrent_jobs_when_absent() {
        let json = r#"{"operations": 500, "max_file_mb": 100, "max_duration_sec": 300}"#;
        let quota: BillingQuota = serde_json::from_str(json).unwrap();
        assert_eq!(quota.max_concurrent_jobs, 2);
    }

    #[test]
    fn billing_quota_explicit_concurrent_jobs() {
        let json = r#"{"operations": 500, "max_file_mb": 200, "max_duration_sec": 600, "max_concurrent_jobs": 5}"#;
        let quota: BillingQuota = serde_json::from_str(json).unwrap();
        assert_eq!(quota.max_concurrent_jobs, 5);
        assert_eq!(quota.max_file_mb, 200);
    }

    #[test]
    fn billing_info_full_deserialize() {
        let json = r#"{
            "plan": "free",
            "price": 0,
            "quota": {"operations": 500, "max_file_mb": 100, "max_duration_sec": 300, "max_concurrent_jobs": 2},
            "billing_email": "test@example.com",
            "created_at": "2026-01-01T00:00:00Z"
        }"#;
        let info: BillingInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.plan, "free");
        assert_eq!(info.price, 0);
        assert_eq!(info.quota.max_file_mb, 100);
        assert_eq!(info.billing_email, "test@example.com");
    }

    // ── HTTP error mapping ───────────────────────────────────────────────────

    #[test]
    fn http_error_401_is_auth_message() {
        let e = map_http_error(reqwest::StatusCode::UNAUTHORIZED, "");
        assert_eq!(
            e.to_string(),
            "Your account key isn't working — check it in Settings"
        );
    }

    #[test]
    fn http_error_403_is_auth_message() {
        let e = map_http_error(reqwest::StatusCode::FORBIDDEN, "");
        assert_eq!(e.to_string(), "Access denied — check your account key");
    }

    #[test]
    fn http_error_429_is_rate_limit() {
        let e = map_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS, "");
        assert_eq!(
            e.to_string(),
            "You've reached your monthly limit — upgrade at rendrift.io/pricing"
        );
    }

    #[test]
    fn http_error_413_is_file_too_large() {
        let e = map_http_error(reqwest::StatusCode::PAYLOAD_TOO_LARGE, "");
        assert_eq!(e.to_string(), "This file is too big for your current plan");
    }

    #[test]
    fn http_error_500_is_server_error() {
        let e = map_http_error(reqwest::StatusCode::INTERNAL_SERVER_ERROR, "oops");
        assert_eq!(
            e.to_string(),
            "Rendrift is temporarily unavailable — try again in a moment"
        );
    }

    #[test]
    fn http_error_400_includes_body() {
        let e = map_http_error(reqwest::StatusCode::BAD_REQUEST, "missing field: width");
        assert!(e.to_string().contains("missing field: width"));
    }

    #[test]
    fn friendly_error_message_maps_timeout() {
        assert_eq!(
            friendly_error_message("operation timed out while uploading"),
            "Can't reach the server — check your internet connection"
        );
    }

    #[test]
    fn friendly_error_message_maps_auth_strings() {
        assert_eq!(
            friendly_error_message("401 unauthorized"),
            "Your account key isn't working — check it in Settings"
        );
    }

    #[test]
    fn friendly_error_message_preserves_unknown_errors() {
        assert_eq!(
            friendly_error_message("ffmpeg exited with code 1"),
            "ffmpeg exited with code 1"
        );
    }

    // ── UsageInfo deserialization ────────────────────────────────────────────

    #[test]
    fn usage_info_deserializes() {
        let json = r#"{"plan":"free","usage_this_month":3,"limit":500,"remaining":497,"reset_at":"2026-06-01T00:00:00Z"}"#;
        let info: UsageInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.plan, "free");
        assert_eq!(info.usage_this_month, 3);
        assert_eq!(info.remaining, 497);
    }

    // ── Live integration tests (require RENDRIFT_API_KEY env var) ────────────

    fn live_key() -> Option<String> {
        std::env::var("RENDRIFT_API_KEY").ok()
    }

    const PROD_BASE: &str = "https://rendrift.io";

    #[tokio::test]
    async fn live_get_usage() {
        let Some(key) = live_key() else { return };
        let usage = get_usage(PROD_BASE, &key).await.expect("get_usage failed");
        assert!(!usage.plan.is_empty());
        assert!(usage.limit > 0);
        assert!(usage.remaining <= usage.limit);
    }

    #[tokio::test]
    async fn live_get_usage_details_parses_int_bool() {
        let Some(key) = live_key() else { return };
        let details = get_usage_details(PROD_BASE, &key)
            .await
            .expect("get_usage_details failed");
        assert!(!details.plan.is_empty());
        assert!(details.limit > 0);
        // Verify every RecentCall.success deserialized without panic
        for c in &details.recent_calls {
            let _: bool = c.success;
        }
    }

    #[tokio::test]
    async fn live_get_billing_info() {
        let Some(key) = live_key() else { return };
        let billing = get_billing_info(PROD_BASE, &key)
            .await
            .expect("get_billing_info failed");
        assert!(!billing.plan.is_empty());
        assert!(billing.quota.max_file_mb > 0);
        assert!(billing.quota.max_concurrent_jobs >= 1);
    }

    #[tokio::test]
    async fn live_list_api_keys() {
        let Some(key) = live_key() else { return };
        let keys = list_api_keys(PROD_BASE, &key)
            .await
            .expect("list_api_keys failed");
        assert!(!keys.is_empty(), "should have at least one key");
        for k in &keys {
            assert!(!k.id.is_empty());
            assert!(!k.plan.is_empty());
        }
    }

    #[tokio::test]
    async fn live_invalid_key_returns_auth_error() {
        let err = get_usage(PROD_BASE, "not_a_real_key").await.unwrap_err();
        assert!(
            err.to_string().contains("account key") || err.to_string().contains("API error"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn live_optimize_image_end_to_end() {
        let Some(key) = live_key() else { return };

        // Create a 100x100 solid-colour PNG in a temp dir
        let tmp = tempfile::tempdir().expect("temp dir");
        let input = tmp.path().join("test_input.png");
        let img = image::RgbImage::from_pixel(100, 100, image::Rgb([180u8, 120u8, 60u8]));
        img.save(&input).expect("save test image");

        // Submit
        let params = std::collections::HashMap::new();
        let job_id = submit_job(PROD_BASE, &key, "optimize-image", &input, params)
            .await
            .expect("submit_job failed");
        assert!(!job_id.is_empty());

        // Poll until terminal (60s timeout)
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let s = get_job_status(PROD_BASE, &key, &job_id)
                .await
                .expect("get_job_status failed");
            if s.status == "completed" || s.status == "failed" {
                break s;
            }
            if std::time::Instant::now() > deadline {
                panic!("Job {job_id} did not finish within 60 s");
            }
        };
        assert_eq!(status.status, "completed", "job failed: {:?}", status.error);

        // Download
        let output = tmp.path().join("test_output.png");
        download_result(PROD_BASE, &key, &job_id, &output)
            .await
            .expect("download_result failed");
        assert!(output.exists());
        assert!(std::fs::metadata(&output).unwrap().len() > 0);
    }
}
