//! Пароли мультиаккаунтов — только в Windows Credential Manager (DPAPI делает сама Windows).
//! Видно в «Панель управления → Диспетчер учётных данных → Учётные данные Windows»
//! как записи «arz-wiki-launcher:<id>».
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn target(id: &str) -> Vec<u16> {
    wide(&format!("arz-wiki-launcher:{id}"))
}

pub fn save(id: &str, user: &str, password: &str) -> Result<(), String> {
    let mut t = target(id);
    let mut u = wide(user);
    let mut blob: Vec<u8> = password.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: t.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: u.as_mut_ptr(),
    };
    let ok = unsafe { CredWriteW(&cred, 0) };
    blob.iter_mut().for_each(|b| *b = 0);
    if ok == 0 {
        Err(format!("CredWriteW: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

pub fn read(id: &str) -> Result<Option<String>, String> {
    let t = target(id);
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) };
    if ok == 0 {
        return Ok(None);
    }
    let pass = unsafe {
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let words: Vec<u16> = bytes.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]])).collect();
        let s = String::from_utf16_lossy(&words);
        CredFree(p as *const _);
        s
    };
    Ok(Some(pass))
}

pub fn delete(id: &str) {
    let t = target(id);
    unsafe {
        CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0);
    }
}
