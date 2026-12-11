use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    security::{
        lock_manager::{
            CreateProfileInput, LockSettingsInput, ProfileSummary, UnlockOutcome,
            SESSION_COOKIE_NAME,
        },
        request_guard::{is_loopback_peer, verify_recovery_code},
    },
    state::AppState,
};

#[derive(Serialize)]
pub struct LockStatusResponse {
    pub needs_setup: bool,
    pub is_locked: bool,
    pub secret_key_configured: bool,
    pub bypass_starter_lock: bool,
    pub profiles: Vec<ProfileSummary>,
    pub active_profile: Option<ProfileSummary>,
}

pub fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&format!("{SESSION_COOKIE_NAME}=")) {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn session_cookie_header(token: &str) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/"
    ))
    .expect("valid session cookie header")
}

fn clear_session_cookie_header() -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"
    ))
    .expect("valid clear cookie header")
}

pub async fn get_lock_status(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<LockStatusResponse>, AppError> {
    let profiles = state.lock_manager.list_profiles().await?;
    if state.config.bypass_starter_lock && profiles.is_empty() && is_loopback_peer(peer) {
        return Ok(Json(LockStatusResponse {
            needs_setup: false,
            is_locked: false,
            secret_key_configured: state.config.secret_key_configured,
            bypass_starter_lock: true,
            profiles,
            active_profile: None,
        }));
    }

    let needs_setup = profiles.is_empty();

    let mut active_profile = None;
    if let Some(token) = extract_session_cookie(&headers) {
        if let Some(session) = state.lock_manager.peek_session(&token).await {
            active_profile = state
                .lock_manager
                .get_profile(&session.profile_id)
                .await
                .ok();
        }
    }

    Ok(Json(LockStatusResponse {
        needs_setup,
        is_locked: active_profile.is_none(),
        secret_key_configured: state.config.secret_key_configured,
        bypass_starter_lock: false,
        profiles,
        active_profile,
    }))
}

pub async fn list_profiles(
    State(state): State<AppState>,
) -> Result<Json<Vec<ProfileSummary>>, AppError> {
    let profiles = state.lock_manager.list_profiles().await?;
    Ok(Json(profiles))
}

#[derive(Serialize)]
pub struct CreateProfileResponse {
    pub profile: ProfileSummary,
}

pub async fn create_profile(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<CreateProfileInput>,
) -> Result<impl IntoResponse, AppError> {
    let is_loopback = is_loopback_peer(peer);
    if !is_loopback {
        let profiles = state.lock_manager.list_profiles().await?;
        let has_unlocked_session = match extract_session_cookie(&headers) {
            Some(token) => state.lock_manager.peek_session(&token).await.is_some(),
            None => false,
        };
        let valid_recovery = input
            .recovery_code
            .as_deref()
            .map(|code| verify_recovery_code(state.config.recovery_code.as_str(), code))
            .unwrap_or(false);

        if !profiles.is_empty() && !has_unlocked_session && !valid_recovery {
            return Err(AppError::RecoveryCodeRequired(
                "Creating a new profile from a remote host requires an unlocked session or the server recovery code"
                    .into(),
            ));
        }
    }

    let (token, profile) = state
        .lock_manager
        .create_profile(input, &state.vault)
        .await?;

    let mut res = (StatusCode::CREATED, Json(CreateProfileResponse { profile })).into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, session_cookie_header(&token));
    Ok(res)
}

#[derive(Deserialize)]
pub struct UnlockProfileRequest {
    pub profile_id: String,
    pub pin: String,
}

pub async fn unlock_profile(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<UnlockProfileRequest>,
) -> Result<impl IntoResponse, AppError> {
    if let Err(retry_after) = state.unlock_rate_limiter.check_and_record(peer.ip()) {
        return Err(AppError::TooManyRequests(format!(
            "Too many unlock attempts from this IP; try again in {retry_after}s"
        )));
    }

    let (maybe_token, outcome) = state
        .lock_manager
        .unlock_profile(&req.profile_id, &req.pin)
        .await?;

    if let UnlockOutcome::Wiped { ref profile_id, .. } = outcome {
        state.job_manager.cancel_jobs_for_profile(profile_id).await;
    }

    let mut res = Json(outcome).into_response();
    if let Some(token) = maybe_token {
        if let Some(old_token) = extract_session_cookie(&headers) {
            state.lock_manager.lock_session(&old_token).await;
        }
        res.headers_mut()
            .insert(header::SET_COOKIE, session_cookie_header(&token));
    }
    Ok(res)
}

pub async fn lock_now(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    if let Some(token) = extract_session_cookie(&headers) {
        state.lock_manager.lock_session(&token).await;
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, clear_session_cookie_header());
    Ok(res)
}

pub async fn update_lock_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<LockSettingsInput>,
) -> Result<Json<ProfileSummary>, AppError> {
    let token = extract_session_cookie(&headers)
        .ok_or_else(|| AppError::Locked("No active unlocked session".into()))?;
    let session = state.lock_manager.validate_and_touch(&token).await?;
    let updated = state
        .lock_manager
        .update_settings(&token, &session.profile_id, input)
        .await?;
    Ok(Json(updated))
}

#[derive(Deserialize)]
pub struct ChangePinRequest {
    pub current_pin: String,
    pub new_pin: String,
}

pub async fn change_pin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ChangePinRequest>,
) -> Result<StatusCode, AppError> {
    let token = extract_session_cookie(&headers)
        .ok_or_else(|| AppError::Locked("No active unlocked session".into()))?;
    let session = state.lock_manager.validate_and_touch(&token).await?;
    state
        .lock_manager
        .change_pin(&session.profile_id, &req.current_pin, &req.new_pin)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ForgotWipeRequest {
    pub profile_id: String,
    pub confirm_text: String,
    pub recovery_code: Option<String>,
}

#[derive(Serialize)]
pub struct ForgotWipeResponse {
    pub wiped_profile_id: String,
    pub wiped_username: String,
}

pub async fn forgot_wipe_profile(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(req): Json<ForgotWipeRequest>,
) -> Result<impl IntoResponse, AppError> {
    if !is_loopback_peer(peer) {
        let valid_recovery = req
            .recovery_code
            .as_deref()
            .map(|code| verify_recovery_code(state.config.recovery_code.as_str(), code))
            .unwrap_or(false);
        if !valid_recovery {
            return Err(AppError::RecoveryCodeRequired(
                "Wiping a profile from a remote host requires the server recovery code shown in the server console"
                    .into(),
            ));
        }
    }

    let profile = state.lock_manager.get_profile(&req.profile_id).await?;
    let trimmed = req.confirm_text.trim();
    if !trimmed.eq_ignore_ascii_case(&profile.username) && trimmed != "RESET" {
        return Err(AppError::Validation(format!(
            "Type '{}' or 'RESET' to confirm permanent profile wipe",
            profile.username
        )));
    }

    state
        .job_manager
        .cancel_jobs_for_profile(&req.profile_id)
        .await;
    let wiped = state.lock_manager.wipe_profile(&req.profile_id).await?;

    let mut res = Json(ForgotWipeResponse {
        wiped_profile_id: wiped.id,
        wiped_username: wiped.username,
    })
    .into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, clear_session_cookie_header());
    Ok(res)
}
