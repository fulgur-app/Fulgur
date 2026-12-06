use crate::fulgur::{
    settings::ServerProfile,
    sync::{
        access_token::{TokenStateManager, with_valid_token},
        synchronization::{
            MAX_HTTP_DEVICES_RESPONSE_BYTES, SynchronizationError, handle_ureq_error,
        },
    },
    ui::icons::CustomIcon,
    utils::crypto_helper::is_valid_public_key,
};
use fulgur_common::api::devices::{DeviceResponse, DevicesResponse};
use gpui_kit::component::Icon;
use std::sync::Arc;

pub type Device = DeviceResponse;

/// Get the icon for the device
///
/// ### Arguments
/// - `device`: The device
///
/// ### Returns
/// - `Icon`: The icon for the device
#[must_use]
pub fn get_icon(device: &Device) -> Icon {
    match device.device_type.to_lowercase().as_str() {
        "laptop" => Icon::new(CustomIcon::Laptop),
        "server" => Icon::new(CustomIcon::Server),
        _ => Icon::new(CustomIcon::Computer),
    }
}

/// List the public keys the server published for a set of devices.
///
/// ### Arguments
/// - `devices`: The devices returned by `get_devices`
///
/// ### Returns
/// - `impl Iterator<Item = (&str, &str)>`: The `(device_id, public_key)` pairs
///   of the devices that have a key
pub fn published_keys(devices: &[Device]) -> impl Iterator<Item = (&str, &str)> {
    devices.iter().filter_map(|device| {
        device
            .public_key
            .as_deref()
            .map(|key| (device.id.as_str(), key))
    })
}

/// Get the devices from the server
///
/// ### Arguments
/// - `profile`: The server profile to query
/// - `token_state`: Arc to the per-profile token state manager (thread-safe with condition variable)
/// - `http_agent`: Shared HTTP agent for connection pooling
///
/// ### Errors
/// Returns a `SynchronizationError` if the profile has no server URL, if the
/// authentication token cannot be obtained, or if the HTTP request fails or
/// returns a non-success status.
///
/// ### Returns
/// - `Ok((Vec<Device>, Option<u64>))`: The devices and the server-reported maximum share file size (if advertised)
/// - `Err(SynchronizationError)`: If the devices could not be retrieved
pub fn get_devices(
    profile: &ServerProfile,
    token_state: &Arc<TokenStateManager>,
    http_agent: &ureq::Agent,
) -> Result<(Vec<Device>, Option<u64>), SynchronizationError> {
    let Some(server_url) = profile.server_url.clone() else {
        return Err(SynchronizationError::ServerUrlMissing);
    };
    let devices_url = format!("{server_url}/api/devices");
    let mut response = with_valid_token(profile, token_state, http_agent, |token| {
        http_agent
            .get(&devices_url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| handle_ureq_error(e, "Failed to get devices"))
    })?;

    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_HTTP_DEVICES_RESPONSE_BYTES)
        .read_to_string()
        .map_err(|e| {
            log::error!("Failed to read devices response body: {e}");
            SynchronizationError::InvalidResponse(e.to_string())
        })?;
    let devices_response: DevicesResponse = serde_json::from_str(&body).map_err(|e| {
        log::error!("Failed to parse devices response body: {e}");
        SynchronizationError::InvalidResponse(e.to_string())
    })?;

    let devices = devices_response
        .devices
        .into_iter()
        .map(|mut device| {
            if let Some(ref key) = device.public_key
                && !is_valid_public_key(key)
            {
                log::warn!(
                    "Device '{}' has a malformed public key; ignoring it",
                    device.name
                );
                device.public_key = None;
            }
            device
        })
        .collect::<Vec<_>>();
    log::debug!("Retrieved {} devices from server", devices.len());
    Ok((devices, devices_response.max_file_size_bytes))
}

#[cfg(test)]
mod tests {
    use super::get_devices;
    use crate::fulgur::settings::ServerProfile;
    use crate::fulgur::sync::{
        access_token::TokenStateManager, synchronization::SynchronizationError,
    };
    use crate::fulgur::utils::http_agent::new_http_agent;
    use std::sync::Arc;

    fn make_http_agent() -> ureq::Agent {
        new_http_agent(None, None)
    }

    #[test]
    fn test_get_devices_fails_without_server_url() {
        let profile = ServerProfile::new("Test"); // server_url = None
        let result = get_devices(
            &profile,
            &Arc::new(TokenStateManager::new()),
            &make_http_agent(),
        );
        assert!(
            matches!(result, Err(SynchronizationError::ServerUrlMissing)),
            "Expected ServerUrlMissing, got: {:?}",
            result.err()
        );
    }
}
