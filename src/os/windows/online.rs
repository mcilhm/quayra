//! The only code in Quayra that opens a connection. Nothing here runs unless the user turned
//! on the weather or a calendar feed.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, Error, Result, HSTRING};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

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
    let (status, body) = request(host, path)
        .map_err(|error| format!("Could not connect ({:#010x}).", error.code().0))?;
    if status != 200 {
        return Err(format!("The server answered with code {status}."));
    }
    if body.len() > MAX_LENGTH {
        return Err("The server sent too much data.".to_string());
    }
    String::from_utf8(body).map_err(|_| "The server did not send text.".to_string())
}

/// Status and body. Windows checks the certificate and follows redirects to other `https`
/// addresses only.
fn request(host: &str, path: &str) -> Result<(u32, Vec<u8>)> {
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
            if read == 0 || body.len() > MAX_LENGTH {
                return Ok((status, body));
            }
            body.extend_from_slice(&buffer[..read as usize]);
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

#[cfg(test)]
mod tests {
    use super::*;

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
