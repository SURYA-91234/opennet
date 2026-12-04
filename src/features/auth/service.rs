//! sastrakit plumbing: the on-device captcha solver, opening the vault and the
//! kit, sign-out, and the remembered register number.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use sastrakit::{
    CaptchaImage, CaptchaSolver, KitConfig, OsVault, PortalError, Resource, Sastrakit, SyncOptions,
    Vault, VaultConfig,
};

use super::accounts;
use crate::ui::theme::prefs::data_dir;

/// The portal data the app shows today. sastrakit can fetch 23 resources;
/// syncing only these keeps the first sign-in short and spares the portal.
/// Add a resource here when a screen starts reading it.
pub const APP_RESOURCES: [Resource; 7] = [
    Resource::Profile,           // Home greeting, residence, account list
    Resource::AttendanceSummary, // Attendance tab
    Resource::Timetable,         // Timetable tab, Home "today" card
    Resource::Courses,           // course titles + faculty shown in the timetable
    Resource::PeriodTimes,       // timetable bell schedule
    Resource::Hostel,            // mess name for the Home mess card
    Resource::MessMenu,          // Home mess card
];

/// Sync options for the app's resources; `force` also refreshes fresh data.
pub fn app_sync(force: bool) -> SyncOptions {
    SyncOptions {
        resources: Some(APP_RESOURCES.to_vec()),
        force,
    }
}

const VAULT_SERVICE: &str = "opennet";
const VAULT_ACCOUNT: &str = "default";
const LAST_REG_FILE: &str = "last-reg-no";

/// On-device OCR. Inference is CPU-bound (~25 ms, ~180 ms on the first solve
/// while the model is prepared), so it runs on its own thread instead of
/// blocking the async executor the UI shares. A failed solve becomes
/// `Cancelled`, which sastrakit reports as a login error.
pub struct OcrSolver;

#[async_trait]
impl CaptchaSolver for OcrSolver {
    async fn solve(&self, image: &CaptchaImage, _attempt: u32) -> Result<String, PortalError> {
        let bytes = image.bytes.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(sastrakit_captcha::solve_captcha_bytes(&bytes));
        });
        rx.await
            .ok()
            .and_then(Result::ok)
            .ok_or(PortalError::Cancelled)
    }
}

/// An open sastrakit plus the vault it seals secrets with. `OsVault::forget`
/// makes the vault unusable, so sign-out drops this and opens a new one.
#[derive(Clone)]
pub struct KitHandle {
    pub kit: Sastrakit,
    vault: Arc<OsVault>,
}

/// Opens the OS vault and sastrakit for account slot `slot` (see
/// [`super::accounts`]). Restores a stored account, so `kit.is_logged_in()` is
/// true on a returning launch.
pub fn open_kit(slot: &str) -> Result<KitHandle, String> {
    let base = data_dir().ok_or("The app has no writable data folder on this device.")?;
    let (vault_dir, kit_dir) = accounts::slot_dirs(&base, slot);
    let vault_account = if slot == accounts::LEGACY_SLOT {
        VAULT_ACCOUNT
    } else {
        slot
    };
    let vault = OsVault::open(VaultConfig {
        service: VAULT_SERVICE.into(),
        account: vault_account.into(),
        data_dir: vault_dir,
    })
    .map_err(|e| format!("Could not open the secure credential store: {e}"))?;
    let vault = Arc::new(vault);
    let sealed: Arc<dyn Vault> = vault.clone();
    let kit = Sastrakit::open(KitConfig::new(kit_dir), sealed, Arc::new(OcrSolver))
        .map_err(|e| format!("Could not open the local database: {e}"))?;
    Ok(KitHandle { kit, vault })
}

/// Wipes local data and stored credentials. After this the handle is unusable:
/// call [`open_kit`] again for a fresh one.
pub async fn wipe(handle: &KitHandle) -> Result<(), String> {
    handle
        .kit
        .logout()
        .await
        .map_err(|e| format!("Could not clear local data: {e}"))?;
    // The data is already gone; a key left in the OS store is harmless.
    if let Err(e) = handle.vault.forget() {
        log::warn!("auth: could not delete the vault key: {e}");
    }
    Ok(())
}

fn last_reg_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join(LAST_REG_FILE))
}

/// The register number used for the last sign-in (not secret).
pub fn load_last_reg_no() -> String {
    let text = last_reg_path().and_then(|p| std::fs::read_to_string(p).ok());
    text.unwrap_or_default().trim().to_owned()
}

/// Remembers the register number to prefill next time. Errors are only logged.
pub fn save_last_reg_no(reg_no: &str) {
    let Some(path) = last_reg_path() else { return };
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, reg_no.trim()));
    if let Err(e) = result {
        log::warn!("auth: could not save the register number: {e}");
    }
}

/// Deletes a removed slot's folder (after [`wipe`]). Errors are only logged.
pub fn delete_slot(slot: &str) {
    let Some(root) = data_dir().and_then(|base| accounts::slot_root(&base, slot)) else {
        return;
    };
    if let Err(e) = std::fs::remove_dir_all(&root) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::warn!("auth: could not delete account folder: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 30×10 all-white PNG: decodes, runs the model, reads no text.
    const BLANK_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x1e, 0x00, 0x00, 0x00, 0x0a, 0x08, 0x00, 0x00, 0x00, 0x00, 0x86,
        0x1c, 0xb1, 0xf3, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc,
        0xcf, 0x80, 0x0f, 0x30, 0x31, 0x8c, 0x4a, 0x63, 0x01, 0x00, 0x41, 0x2c, 0x01, 0x13, 0xe3,
        0x1f, 0x5c, 0xbe, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    async fn solve(bytes: &[u8]) -> Result<String, PortalError> {
        let image = CaptchaImage {
            bytes: bytes.to_vec(),
        };
        OcrSolver.solve(&image, 1).await
    }

    #[tokio::test]
    async fn unreadable_captchas_cancel_the_login() {
        // Runs the real model on the worker thread; a blank image has no text.
        assert!(matches!(
            solve(BLANK_PNG).await,
            Err(PortalError::Cancelled)
        ));
        assert!(matches!(
            solve(b"not an image").await,
            Err(PortalError::Cancelled)
        ));
    }
}
