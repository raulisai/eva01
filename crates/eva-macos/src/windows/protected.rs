//! What Windows encrypted for this user (DPAPI): only their own account, on
//! this machine, can read it back.

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

/// The bytes inside `sealed`, or `None` if this user did not seal them.
pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
    let mut copy = sealed.to_vec();
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(copy.len()).ok()?, pbData: copy.as_mut_ptr() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` points at `copy`, alive for the call; on success
    // `output` is a LocalAlloc block of the given length, copied then freed.
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output).ok()?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_nobody_sealed_does_not_open() {
        assert_eq!(super::open(b"cualquier cosa"), None);
        assert_eq!(super::open(b""), None);
    }
}
