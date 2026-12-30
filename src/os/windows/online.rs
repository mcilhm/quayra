//! The only code in Quayra that opens a connection. Nothing here runs unless the user turned
//! on the weather, a calendar feed, or the daily look for updates, or asks for an update.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{h, w, Error, Result, HSTRING};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

use crate::features::updates::{Asset, Release, LATEST};
use crate::features::weather::{request_url, Sky, Weather};

/// Calendar feeds are text; a larger answer is not a calendar.
const MAX_LENGTH: usize = 20_000_000;

/// Closes a WinHTTP handle when it goes out of scope.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            Err(Error::from_win32())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn get(url: &str) -> std::result::Result<String, String> {
    let body = get_bytes(url, MAX_LENGTH, &mut |_| {})?;
    String::from_utf8(body).map_err(|_| "The server did not send text.".to_string())
}

/// `progress` hears how many bytes have arrived.
fn get_bytes(
    url: &str,
    max_length: usize,
    progress: &mut dyn FnMut(usize),
) -> std::result::Result<Vec<u8>, String> {
    // Feed addresses work like passwords, so they never travel unencrypted.
    let address = url
        .strip_prefix("https://")
        .ok_or("The address must start with https://")?;
    let (host, path) = match address.find(['/', '?']) {
        Some(at) => address.split_at(at),
        None => (address, "/"),
    };
    if host.is_empty() || host.contains(['@', ':']) {
        return Err("That address is not valid.".to_string());
    }
    // The messages must not repeat the address.
    let (status, body) = request(host, path, max_length, progress)
        .map_err(|error| format!("Could not connect ({:#010x}).", error.code().0))?;
    if status != 200 {
        return Err(format!("The server answered with code {status}."));
    }
    if body.len() > max_length {
        return Err("The server sent too much data.".to_string());
    }
    Ok(body)
}

/// Status and body. Windows checks the certificate and follows redirects to other `https`
/// addresses only.
fn request(
    host: &str,
    path: &str,
    max_length: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<(u32, Vec<u8>)> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Quayra"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000)?;
        let connection = Handle::new(WinHttpConnect(
            session.0,
            &HSTRING::from(host),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;

        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )?;
            if read == 0 || body.len() > max_length {
                return Ok((status, body));
            }
            body.extend_from_slice(&buffer[..read as usize]);
            progress(body.len());
        }
    }
}

/// Blocks; call from a worker thread.
pub fn weather(latitude: f64, longitude: f64) -> std::result::Result<Weather, String> {
    let text = get(&request_url(latitude, longitude))?;
    (|| -> Result<Weather> {
        let current =
            JsonObject::Parse(&HSTRING::from(text))?.GetNamedObject(&HSTRING::from("current"))?;
        let number = |name: &str| current.GetNamedNumber(&HSTRING::from(name));
        Ok(Weather {
            celsius: number("temperature_2m")?,
            sky: Sky::from_code(number("weather_code")? as u32),
            is_day: number("is_day")? != 0.0,
        })
    })()
    .map_err(|_| "The weather service sent an unexpected answer.".to_string())
}

/// Blocks; call from a worker thread.
pub fn calendar_feed(url: &str) -> std::result::Result<String, String> {
    // Calendar programs offer the same address with their own scheme.
    let url = url.trim();
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    let text = get(&url)?;
    if text.trim_start().starts_with("BEGIN:VCALENDAR") {
        Ok(text)
    } else {
        Err("There is no iCal calendar at that address.".to_string())
    }
}

/// Blocks; call from a worker thread.
pub fn latest_release() -> std::result::Result<Release, String> {
    let text = get(LATEST)?;
    read_release(&text).ok_or_else(|| "GitHub sent an unexpected answer.".to_string())
}

fn read_release(text: &str) -> Option<Release> {
    let answer = JsonObject::Parse(&HSTRING::from(text)).ok()?;
    let assets: Vec<Asset> = answer
        .GetNamedArray(h!("assets"))
        .ok()?
        .into_iter()
        .filter_map(|asset| {
            let asset = asset.GetObject().ok()?;
            let text = |name: &HSTRING| Some(asset.GetNamedString(name).ok()?.to_string());
            Some(Asset {
                name: text(h!("name"))?,
                url: text(h!("browser_download_url"))?,
                size: asset.GetNamedNumber(h!("size")).ok()? as u64,
                digest: text(h!("digest"))?,
            })
        })
        .collect();
    let tag = answer.GetNamedString(h!("tag_name")).ok()?.to_string();
    Release::from_answer(&tag, &assets)
}

/// The setup program, exactly as GitHub describes it. Blocks; call from a worker thread.
/// `progress` hears the percentage.
pub fn download(
    release: &Release,
    mut progress: impl FnMut(u32),
) -> std::result::Result<Vec<u8>, String> {
    let size = release.size as usize;
    let mut last = 0;
    let program = get_bytes(&release.url, size, &mut |arrived| {
        let percent = (arrived as u64 * 100 / release.size) as u32;
        if percent != last {
            last = percent;
            progress(percent);
        }
    })?;
    if program.len() != size || sha256(&program).as_ref() != Some(&release.hash) {
        return Err("The download is not the file GitHub announced, so it was thrown away.".into());
    }
    Ok(program)
}

fn sha256(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }
        .ok()
        .ok()?;
    Some(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_read_from_the_answer_of_github() {
        let answer = |digest: &str| {
            format!(
                r#"{{"tag_name": "v0.5.0", "draft": false, "assets": [
                    {{"name": "LICENSE", "size": 12, "digest": null, "browser_download_url": "x"}},
                    {{"name": "Quayra-Setup-0.5.0.exe", "size": 42, "digest": "sha256:{digest}",
                      "browser_download_url": "https://github.com/mcilhm/quayra/releases/download/v0.5.0/Quayra-Setup-0.5.0.exe"}}
                ]}}"#
            )
        };
        let hash = sha256(b"abc").unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let release = read_release(&answer(&hash)).unwrap();
        assert_eq!((release.size, release.hash), (42, hash));
        assert_eq!(read_release(&answer("")), None);
        assert_eq!(read_release(r#"{"message": "Not Found"}"#), None);
        assert_eq!(read_release("<html>"), None);
    }

    #[test]
    fn unsafe_or_odd_addresses_are_refused_before_any_connection() {
        for url in [
            "http://example.test/a.ics",
            "file:///C:/secret.ics",
            "https://",
            "https://name:password@example.test/a.ics",
            "https://example.test:8443/a.ics",
        ] {
            let error = calendar_feed(url).unwrap_err();
            assert!(!error.contains("example.test"), "{error}");
        }
    }
}
