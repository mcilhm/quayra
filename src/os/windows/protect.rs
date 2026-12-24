//! Encrypts data for the signed-in Windows user (DPAPI).

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn input_blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    }
}

fn take_output(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let data = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(blob.pbData.cast()));
        data
    }
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input_blob(data),
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|e| format!("Could not encrypt the data: {e}"))?;
    Ok(take_output(output))
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input_blob(data),
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .ok()?;
    Some(take_output(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_roundtrips_and_is_unreadable_on_disk() {
        let secret = "secret text".as_bytes();
        let stored = protect(secret).unwrap();
        assert!(!stored.windows(secret.len()).any(|part| part == secret));
        assert_eq!(unprotect(&stored).as_deref(), Some(secret));
        assert_eq!(unprotect(b"rusak"), None);
    }
}
