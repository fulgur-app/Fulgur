use super::state::{ProfileFetchState, ShareSheetState};
use crate::fulgur::shared_state::AppNotification;
use crate::fulgur::{
    Fulgur,
    settings::{ProfileId, ServerProfile},
    state::{DeviceKeyPins, DeviceKeyStatus},
    sync::share::{
        Device, ProfileShareOutcome, ShareFileRequest, format_multi_profile_summary, get_devices,
        published_keys, share_file,
    },
    ui::{components_utils::UNTITLED, notifications::progress::start_progress},
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Entity, SharedString, Window};
use std::sync::Arc;

/// Snapshot of the file content captured from the active editor tab when Share is pressed. Reused across each per-profile share request.
struct ShareContext {
    content: Arc<str>,
    file_name: String,
    file_path: Option<std::path::PathBuf>,
}

/// Resources required to share to a single profile inside the fan-out.
struct ProfileShareResources {
    profile: ServerProfile,
    devices: Arc<Vec<Device>>,
    device_ids: Vec<String>,
    token_state: Arc<crate::fulgur::sync::access_token::TokenStateManager>,
    max_file_size_bytes: u64,
}

/// Capture the file content snapshot from the active editor tab, with its line
/// breaks written in the tab's style so the recipient gets the file as it is on disk.
///
/// ### Arguments
/// - `entity`: The Fulgur entity owning the active tab.
/// - `cx`: The application context.
///
/// ### Returns
/// - `ShareContext`: The captured file content, name, and optional file path.
fn capture_share_context(entity: &Entity<Fulgur>, cx: &mut App) -> ShareContext {
    entity.update(cx, |this, cx| {
        let active_tab = this.get_active_editor_tab(cx);
        let content: Arc<str> = active_tab.as_ref().map_or_else(
            || Arc::from(""),
            |tab| Arc::from(tab.line_ending.apply(tab.content.read(cx).value().as_str())),
        );
        let file_path = active_tab.as_ref().and_then(|tab| tab.file_path().cloned());
        let file_name = active_tab
            .as_ref()
            .map_or_else(|| UNTITLED.to_string(), |tab| tab.share_file_name());
        ShareContext {
            content,
            file_name,
            file_path,
        }
    })
}

/// Pin the keys of every device seen for the first time in the loaded profiles.
///
/// ### Arguments
/// - `state`: Shared sheet state holding per-profile loaded devices.
/// - `cx`: The application context.
pub(super) fn pin_loaded_device_keys(state: &ShareSheetState, cx: &mut App) {
    let loaded: Vec<(ProfileId, Arc<Vec<Device>>)> = state
        .per_profile
        .read()
        .iter()
        .filter_map(|(profile_id, fetch_state)| match fetch_state {
            ProfileFetchState::Loaded(devices) => Some((profile_id.clone(), Arc::clone(devices))),
            _ => None,
        })
        .collect();
    for (profile_id, devices) in loaded {
        Fulgur::pin_first_seen_device_keys(&profile_id, published_keys(&devices), cx);
    }
}

/// Split selected device ids into those whose reported key is the pinned one and the rest.
///
/// ### Arguments
/// - `profile_id`: The profile the devices belong to.
/// - `device_ids`: The selected device ids.
/// - `devices`: The devices the profile's server reported.
/// - `pins`: The pinned device keys.
///
/// ### Returns
/// - `(Vec<String>, Vec<String>)`: The ids of the trusted devices, then the
///   names of the devices left out because their key is not the pinned one.
fn split_trusted_devices(
    profile_id: &str,
    device_ids: Vec<String>,
    devices: &[Device],
    pins: &DeviceKeyPins,
) -> (Vec<String>, Vec<String>) {
    let mut trusted = Vec::new();
    let mut untrusted_names = Vec::new();
    for device_id in device_ids {
        let device = devices.iter().find(|device| device.id == device_id);
        let status = device.and_then(|device| {
            device
                .public_key
                .as_deref()
                .map(|key| pins.status(profile_id, &device.id, key))
        });
        match (status, device) {
            (Some(DeviceKeyStatus::Trusted), _) => trusted.push(device_id),
            (_, Some(device)) => untrusted_names.push(device.name.clone()),
            (_, None) => untrusted_names.push(device_id),
        }
    }
    (trusted, untrusted_names)
}

/// Group selected `(profile_id, device_id)` pairs into per-profile resource bundles.
///
/// ### Arguments
/// - `selected_keys`: The user's selection across all groups.
/// - `state`: Shared sheet state holding per-profile loaded devices.
/// - `entity`: The Fulgur entity (used to read shared state for tokens and limits).
/// - `cx`: The application context.
///
/// ### Returns
/// - `(Vec<ProfileShareResources>, Vec<String>)`: One bundle per profile with
///   at least one trusted selected device, then the names of the selected
///   devices left out because their key changed since it was trusted.
fn build_profile_share_resources(
    selected_keys: &[(ProfileId, String)],
    state: &Arc<ShareSheetState>,
    entity: &Entity<Fulgur>,
    cx: &mut App,
) -> (Vec<ProfileShareResources>, Vec<String>) {
    pin_loaded_device_keys(state, cx);
    let pins = Fulgur::shared_state(cx).device_key_pins.clone();
    let mut bundles: Vec<ProfileShareResources> = Vec::new();
    let mut untrusted_names: Vec<String> = Vec::new();
    let map = state.per_profile.read();
    for profile in &state.profiles {
        let device_ids: Vec<String> = selected_keys
            .iter()
            .filter(|(pid, _)| pid == &profile.id)
            .map(|(_, did)| did.clone())
            .collect();
        if device_ids.is_empty() {
            continue;
        }
        let devices = if let Some(ProfileFetchState::Loaded(devices)) = map.get(&profile.id) {
            Arc::clone(devices)
        } else {
            log::warn!(
                "Profile '{}': selection present but no loaded devices, skipping",
                profile.name
            );
            continue;
        };
        let (device_ids, mut untrusted) =
            split_trusted_devices(&profile.id, device_ids, &devices, &pins);
        untrusted_names.append(&mut untrusted);
        if device_ids.is_empty() {
            continue;
        }
        let (token_state, max_file_size_bytes) = entity.update(cx, |_, cx| {
            let sync_state = Fulgur::shared_state(cx).sync_state_for(&profile.id);
            (
                Arc::clone(&sync_state.token_state),
                sync_state
                    .max_file_size_bytes
                    .load(std::sync::atomic::Ordering::Acquire),
            )
        });
        bundles.push(ProfileShareResources {
            profile: profile.clone(),
            devices,
            device_ids,
            token_state,
            max_file_size_bytes,
        });
    }
    (bundles, untrusted_names)
}

/// Run a single profile's share request and translate the result into a
/// `ProfileShareOutcome` for aggregation.
///
/// ### Arguments
/// - `resources`: The profile and its selected device subset.
/// - `request`: The shared request payload (content, filename, `file_path`).
/// - `http_agent`: Shared HTTP agent.
///
/// ### Returns
/// - `ProfileShareOutcome`: `Completed` for a per-device dispatch result;
///   `Aborted` when validation prevented any per-device call.
fn execute_profile_share(
    resources: &ProfileShareResources,
    request: &ShareFileRequest,
    http_agent: &ureq::Agent,
) -> ProfileShareOutcome {
    let result = share_file(
        &resources.profile,
        request,
        &resources.devices,
        &resources.token_state,
        http_agent,
        resources.max_file_size_bytes,
    );
    match result {
        Ok(share_result) => ProfileShareOutcome::Completed(share_result),
        Err(e) => {
            log::error!(
                "Profile '{}': share aborted: {e}",
                resources.profile.name.as_str()
            );
            ProfileShareOutcome::Aborted(e)
        }
    }
}

/// Pick the right notification type for an aggregated multi-profile share.
///
/// ### Arguments
/// - `outcomes`: Per-profile outcomes after fan-out.
///
/// ### Returns
/// - `NotificationType`: `Success` if every profile completely succeeded,
///   `Error` if no profile had any success, otherwise `Warning`.
fn aggregate_notification_type(outcomes: &[(String, ProfileShareOutcome)]) -> NotificationType {
    let any_success = outcomes.iter().any(|(_, o)| o.has_success());
    let any_failure = outcomes.iter().any(|(_, o)| o.has_failure());
    match (any_success, any_failure) {
        (true, false) => NotificationType::Success,
        (true, true) => NotificationType::Warning,
        _ => NotificationType::Error,
    }
}

/// Handle the Share button: validate selection, fan out per profile, and queue an aggregated notification when every profile has reported back.
///
/// ### Arguments
/// - `state`: Shared sheet state.
/// - `entity`: The Fulgur entity.
/// - `window`: The current window context.
/// - `cx`: The application context.
pub(super) fn handle_share_file(
    state: &Arc<ShareSheetState>,
    entity: &Entity<Fulgur>,
    window: &mut Window,
    cx: &mut App,
) {
    let keys = state.selected.lock().clone();
    if keys.is_empty() {
        window.push_notification(
            (
                NotificationType::Warning,
                SharedString::from("Please select at least one device to share with."),
            ),
            cx,
        );
        return;
    }
    let (bundles, untrusted_names) = build_profile_share_resources(&keys, state, entity, cx);
    if !untrusted_names.is_empty() {
        log::warn!(
            "Share skipped {} device(s) whose key changed since it was trusted",
            untrusted_names.len()
        );
        window.push_notification(
            (
                NotificationType::Warning,
                SharedString::from(format!(
                    "Not shared with {}: the key changed since you trusted it. Verify and trust the new key first.",
                    untrusted_names.join(", ")
                )),
            ),
            cx,
        );
        if bundles.is_empty() {
            return;
        }
    }
    if bundles.is_empty() {
        log::warn!("Share aborted: no loaded profiles in selection");
        window.push_notification(
            (
                NotificationType::Warning,
                SharedString::from(
                    "No devices available to share with. Wait for the device list to load and try again.",
                ),
            ),
            cx,
        );
        return;
    }
    let share_context = capture_share_context(entity, cx);
    let http_agent = entity.update(cx, |_, cx| Arc::clone(&Fulgur::shared_state(cx).http_agent));
    let notification_tx =
        entity.update(cx, |_, cx| Fulgur::shared_state(cx).notification_tx.clone());
    entity.update(cx, |this, _| this.release_share_sheet_state(state));
    window.close_sheet(cx);
    let progress_label = format!("Sharing {}...", share_context.file_name);
    // No Cancel button: every per-device upload is dispatched in parallel via
    // nested `thread::scope` and `ureq` offers no in-flight abort, so a cancel
    // flag could not actually stop a share once started. See improvement 025.
    let progress = start_progress(window, cx, progress_label.into(), None);
    std::thread::spawn(move || {
        let _progress = progress;
        let outcomes: Vec<(String, ProfileShareOutcome)> = std::thread::scope(|scope| {
            let handles: Vec<_> = bundles
                .iter()
                .map(|bundle| {
                    let request = ShareFileRequest {
                        content: Arc::clone(&share_context.content),
                        file_name: share_context.file_name.clone(),
                        device_ids: bundle.device_ids.clone(),
                        file_path: share_context.file_path.clone(),
                    };
                    let http_agent_ref = &http_agent;
                    scope.spawn(move || {
                        let outcome = execute_profile_share(bundle, &request, http_agent_ref);
                        (bundle.profile.name.clone(), outcome)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join().unwrap_or_else(|e| {
                        log::error!("Per-profile share thread panicked: {e:?}");
                        (
                            String::from("(unknown)"),
                            ProfileShareOutcome::Aborted(
                                crate::fulgur::sync::synchronization::SynchronizationError::Other(
                                    "Internal issue".to_string(),
                                ),
                            ),
                        )
                    })
                })
                .collect()
        });
        let summary = format_multi_profile_summary(&outcomes);
        let notification_type = aggregate_notification_type(&outcomes);
        let _ =
            notification_tx.unbounded_send(AppNotification::background(notification_type, summary));
    });
}

/// Spawn a background thread that fetches one profile's devices and writes its outcome to the shared sheet state.
///
/// ### Arguments
/// - `profile`: Profile to fetch from.
/// - `state`: Shared sheet state to update.
/// - `sync_state`: Per-profile shared sync state.
/// - `http_agent`: Shared HTTP agent.
pub(super) fn spawn_profile_device_fetch(
    profile: ServerProfile,
    state: Arc<ShareSheetState>,
    sync_state: Arc<crate::fulgur::shared_state::SyncState>,
    http_agent: Arc<ureq::Agent>,
) {
    std::thread::spawn(move || {
        if !state.active.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let fetch_state = match get_devices(&profile, &sync_state.token_state, &http_agent) {
            Ok((devices, server_max_size)) => {
                crate::fulgur::sync::synchronization::store_server_max_file_size(
                    &sync_state.max_file_size_bytes,
                    server_max_size,
                );
                ProfileFetchState::Loaded(Arc::new(devices))
            }
            Err(e) => ProfileFetchState::Failed(format!("{e}")),
        };
        state.per_profile.write().insert(profile.id, fetch_state);
    });
}

#[cfg(test)]
mod tests {
    use super::split_trusted_devices;
    use crate::fulgur::{state::DeviceKeyPins, sync::share::Device};

    fn device(id: &str, public_key: &str) -> Device {
        Device {
            id: id.to_string(),
            name: format!("{id}-name"),
            device_type: "desktop".to_string(),
            public_key: Some(public_key.to_string()),
            created_at: "2024-01-01T00:00:00Z".to_string(),
            expires_at: "2025-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn only_devices_reporting_their_pinned_key_are_shared_with() {
        let mut pins = DeviceKeyPins::default();
        pins.pin_first_seen("p", [("kept", "age1kept"), ("swapped", "age1original")]);
        let devices = [
            device("kept", "age1kept"),
            device("swapped", "age1attacker"),
        ];
        let (trusted, untrusted) = split_trusted_devices(
            "p",
            vec![
                "kept".to_string(),
                "swapped".to_string(),
                "gone".to_string(),
            ],
            &devices,
            &pins,
        );
        assert_eq!(trusted, ["kept"]);
        assert_eq!(untrusted, ["swapped-name", "gone"]);
    }
}
