//! Replaces the installed Quayra with a newer one, through the same setup program that people
//! download by hand.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Where `installer.iss` and `install.ps1` put Quayra.
fn install_folder() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(local.join("Programs").join("Quayra"))
}

/// Holds the setup program only, so all of it can go once it has done its work.
fn download_folder() -> PathBuf {
    std::env::temp_dir().join("Quayra update")
}

/// Whether the setup would replace this very program, and not put a second one next to it.
pub fn replaces_this_program() -> bool {
    let own = std::env::current_exe().and_then(fs::canonicalize);
    let installed = install_folder().map(|folder| fs::canonicalize(folder.join("quayra.exe")));
    matches!((own, installed), (Ok(own), Some(Ok(installed))) if own == installed)
}

/// The setup closes this program when it is ready to replace it, and starts the new one.
pub fn run(version: &str, program: &[u8]) -> Result<(), String> {
    let folder = download_folder();
    let path = folder.join(format!("Quayra-Setup-{version}.exe"));
    fs::create_dir_all(&folder)
        .and_then(|()| fs::write(&path, program))
        .map_err(|e| format!("Could not save the update: {e}"))?;
    Command::new(&path)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start the update: {e}"))
}

/// After an update. The setup may still be about to end, and then the next start does this.
pub fn remove_download() {
    let _ = fs::remove_dir_all(download_folder());
}
