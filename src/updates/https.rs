use std::ffi::c_void;
use std::fmt;

use windows::Win32::Networking::WinHttp::{
	INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
	WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
	WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
	WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
	WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

const TIMEOUT_MILLISECONDS: i32 = 10_000;
const MAXIMUM_BODY_BYTES: usize = 1024 * 1024;
const HTTP_STATUS_OK: u32 = 200;
const HEADERS: &str =
	"Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";

#[derive(Debug)]
pub enum RequestError {
	Windows(windows::core::Error),
	Status(u32),
	TooLarge,
	NotText,
}

impl From<windows::core::Error> for RequestError {
	fn from(error: windows::core::Error) -> Self {
		Self::Windows(error)
	}
}

impl fmt::Display for RequestError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Windows(error) => write!(formatter, "{error}"),
			Self::Status(status) => write!(formatter, "HTTP status {status}"),
			Self::TooLarge => {
				write!(formatter, "the response exceeds {MAXIMUM_BODY_BYTES} bytes")
			},
			Self::NotText => write!(formatter, "the response is not UTF-8"),
		}
	}
}

impl std::error::Error for RequestError {}

/// A WinHTTP handle that closes when it drops.
struct InternetHandle(*mut c_void);

impl InternetHandle {
	fn open(handle: *mut c_void) -> Result<Self, RequestError> {
		if handle.is_null() {
			return Err(windows::core::Error::from_thread().into());
		}
		Ok(Self(handle))
	}
}

impl Drop for InternetHandle {
	fn drop(&mut self) {
		// SAFETY: The handle is open, and nothing uses it after the drop.
		// A failed close leaks only this handle.
		let _ = unsafe { WinHttpCloseHandle(self.0) };
	}
}

/// Sends a GET request over HTTPS and returns the body of a 200 response.
pub(super) fn get_text(
	host: &str,
	path: &str,
	user_agent: &str,
) -> Result<String, RequestError> {
	let user_agent = HSTRING::from(user_agent);
	let host = HSTRING::from(host);
	let path = HSTRING::from(path);
	let headers: Vec<u16> = HEADERS.encode_utf16().collect();
	// SAFETY: Each string outlives the call that reads it.
	let session = InternetHandle::open(unsafe {
		WinHttpOpen(
			&user_agent,
			WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
			PCWSTR::null(),
			PCWSTR::null(),
			0,
		)
	})?;
	// SAFETY: The session handle is open.
	unsafe {
		WinHttpSetTimeouts(
			session.0,
			TIMEOUT_MILLISECONDS,
			TIMEOUT_MILLISECONDS,
			TIMEOUT_MILLISECONDS,
			TIMEOUT_MILLISECONDS,
		)
	}?;
	// SAFETY: The session handle is open, and the host outlives the call.
	let connection = InternetHandle::open(unsafe {
		WinHttpConnect(session.0, &host, INTERNET_DEFAULT_HTTPS_PORT, 0)
	})?;
	// SAFETY: The connection handle is open, and each string outlives the call. A
	// null list of accepted types sends no Accept header of its own.
	let request = InternetHandle::open(unsafe {
		WinHttpOpenRequest(
			connection.0,
			w!("GET"),
			&path,
			PCWSTR::null(),
			PCWSTR::null(),
			std::ptr::null(),
			WINHTTP_FLAG_SECURE,
		)
	})?;
	// SAFETY: The request handle is open, and the headers outlive the call.
	unsafe { WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0) }?;
	// SAFETY: The request was sent, and the reserved parameter must be null.
	unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }?;
	let status = read_status(&request)?;
	if status != HTTP_STATUS_OK {
		return Err(RequestError::Status(status));
	}
	String::from_utf8(read_body(&request)?).map_err(|_| RequestError::NotText)
}

fn read_status(request: &InternetHandle) -> Result<u32, RequestError> {
	let mut status = 0_u32;
	let mut size_bytes = u32::try_from(size_of::<u32>()).expect("a u32 has 4 bytes");
	// SAFETY: The response was received, and the buffer holds the u32 that a number
	// query writes.
	unsafe {
		WinHttpQueryHeaders(
			request.0,
			WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
			PCWSTR::null(),
			Some((&raw mut status).cast()),
			&raw mut size_bytes,
			std::ptr::null_mut(),
		)
	}?;
	Ok(status)
}

fn read_body(request: &InternetHandle) -> Result<Vec<u8>, RequestError> {
	let mut body = Vec::new();
	// The size limit bounds the loop, because each pass reads at least one byte.
	loop {
		let mut available_bytes = 0_u32;
		// SAFETY: The response was received, and the count is a valid u32.
		unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available_bytes) }?;
		let available_bytes =
			usize::try_from(available_bytes).expect("a u32 fits a usize on x64");
		if available_bytes == 0 {
			return Ok(body);
		}
		if body.len() + available_bytes > MAXIMUM_BODY_BYTES {
			return Err(RequestError::TooLarge);
		}
		let start = body.len();
		body.resize(start + available_bytes, 0);
		let mut read_bytes = 0_u32;
		// SAFETY: The buffer has room for the bytes that WinHTTP reported.
		unsafe {
			WinHttpReadData(
				request.0,
				body[start..].as_mut_ptr().cast(),
				u32::try_from(available_bytes).expect("the count came from a u32"),
				&raw mut read_bytes,
			)
		}?;
		body.truncate(
			start + usize::try_from(read_bytes).expect("a u32 fits a usize on x64"),
		);
		if read_bytes == 0 {
			return Ok(body);
		}
	}
}
