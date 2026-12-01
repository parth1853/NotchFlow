// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DECOMPRESSION_FLAG_DEFLATE, WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

pub struct HttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
}

struct HandleGuard(*mut std::ffi::c_void);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn parse_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else if let Some(r) = url.strip_prefix("webcal://") {
        (true, r)
    } else {
        return None;
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port_num) = p.parse::<u16>() {
            (h.to_string(), port_num)
        } else {
            (authority.to_string(), if https { 443 } else { 80 })
        }
    } else {
        (authority.to_string(), if https { 443 } else { 80 })
    };
    Some((https, host, port, path.to_string()))
}

pub fn get_with_headers(
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    timeout_ms: i32,
    max_bytes: usize,
) -> Result<HttpResponse, String> {
    let (https, host, port, path) =
        parse_url(url).ok_or_else(|| format!("Invalid URL: {url}"))?;

    let ua_w = to_wide_null(user_agent);
    let session = unsafe {
        WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("WinHttpOpen failed".into());
    }
    let _s_guard = HandleGuard(session);

    unsafe {
        let _ = WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let decomp = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&decomp.to_ne_bytes()),
        );
    }

    let host_w = to_wide_null(&host);
    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0) };
    if conn.is_null() {
        return Err(format!("WinHttpConnect failed for {host}"));
    }
    let _c_guard = HandleGuard(conn);

    let verb_w = to_wide_null("GET");
    let path_w = to_wide_null(&path);
    let flags = if https {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    };
    if req.is_null() {
        return Err("WinHttpOpenRequest failed".into());
    }
    let _r_guard = HandleGuard(req);

    let mut hdr_str = String::new();
    for (k, v) in headers {
        hdr_str.push_str(k);
        hdr_str.push_str(": ");
        hdr_str.push_str(v);
        hdr_str.push_str("\r\n");
    }
    let hdr_w = if hdr_str.is_empty() {
        None
    } else {
        Some(to_wide_null(&hdr_str))
    };

    unsafe {
        let hdr_slice = hdr_w.as_ref().map(|v| &v[..v.len() - 1]);
        WinHttpSendRequest(req, hdr_slice, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;
        WinHttpReceiveResponse(req, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;
    }

    let mut status: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut std::ffi::c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("WinHttpQueryHeaders failed: {e}"))?;
    }

    let mut body = Vec::new();
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let mut avail: u32 = 0;
        unsafe {
            WinHttpQueryDataAvailable(req, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len());
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                req,
                buf.as_mut_ptr() as *mut std::ffi::c_void,
                to_read as u32,
                &mut read,
            )
            .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
        }
        if read == 0 {
            break;
        }
        if body.len() + read as usize > max_bytes {
            return Err("Response exceeded size limit".into());
        }
        body.extend_from_slice(&buf[..read as usize]);
    }

    Ok(HttpResponse { status, body })
}

pub fn get_string(url: &str, user_agent: &str, timeout_ms: i32) -> Result<String, String> {
    let resp = get_with_headers(url, user_agent, &[], timeout_ms, 32 * 1024 * 1024)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("HTTP {}", resp.status));
    }
    String::from_utf8(resp.body).map_err(|e| format!("UTF-8 error: {e}"))
}

pub fn download_to_file_with_sha256(
    url: &str,
    user_agent: &str,
    dest: &Path,
    timeout_ms: i32,
    max_bytes: usize,
) -> Result<String, String> {
    let resp = get_with_headers(url, user_agent, &[], timeout_ms, max_bytes)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("HTTP {}", resp.status));
    }
    let hash = sha256_hex(&resp.body);
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    let mut f = File::create(dest).map_err(|e| format!("Create file failed: {e}"))?;
    f.write_all(&resp.body)
        .map_err(|e| format!("Write file failed: {e}"))?;
    Ok(hash)
}

use std::fs;

/// Compact, dependency-free SHA-256 implementation for verifying update installers.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:08x}", word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
