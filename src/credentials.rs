//! Desktop implementation of the same key envelope used by Android.
use crate::state::Vault;
use std::{fs, io, path::Path};
pub const KEY: &str = "voice-start.key";

pub fn vault(dir: &Path) -> Vault {
    #[cfg(target_os = "linux")]
    let path = dir.join("credentials.key");
    #[cfg(windows)]
    let _ = dir;
    Box::new(move |seal, data| {
        #[cfg(windows)]
        let result = protect(data, seal);
        #[cfg(target_os = "linux")]
        let result = linux_vault(&path, data, seal);
        result.map_err(|_| {
            if seal {
                "无法加密保存密钥，请检查本机账户和数据目录权限".into()
            } else {
                "无法解密本机密钥".into()
            }
        })
    })
}

#[cfg(target_os = "linux")]
fn linux_vault(path: &Path, data: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    use std::{io::Write, os::unix::fs::MetadataExt};
    let invalid = || io::Error::other("credential store unavailable");
    // The profile lock serializes key creation. Never regenerate on read.
    if seal && matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound) {
        let mut key = [0; 32];
        getrandom::getrandom(&mut key).map_err(|_| invalid())?;
        crate::state::write_atomic(path, |writer| writer.write_all(&key))?;
    }
    // Some shared filesystems ignore 0600. Check even on the first save.
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.len() != 32 {
        return Err(invalid());
    }
    let key = fs::read(path)?;
    let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).map_err(|_| invalid())?);
    let aad = Aad::from(b"hotdog.credentials.v1");
    if seal {
        let mut nonce = [0; 12];
        getrandom::getrandom(&mut nonce).map_err(|_| invalid())?;
        let mut bytes = data.to_vec();
        cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), aad, &mut bytes)
            .map_err(|_| invalid())?;
        Ok([nonce.as_slice(), &bytes].concat())
    } else {
        let (nonce, encrypted) = data.split_at_checked(12).ok_or_else(invalid)?;
        let mut buf = encrypted.to_vec();
        let decrypted = cipher
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?,
                aad,
                &mut buf,
            )
            .map_err(|_| invalid())?;
        Ok(decrypted.to_vec())
    }
}

#[cfg(windows)]
fn protect(data: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI owns the output. Copy it before freeing with LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(io::Error::last_os_error());
        }
        let v = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(v)
    }
}

// The legacy autostart file used DPAPI on Windows and plain bytes on Linux.
pub fn read_key(dir: &Path) -> io::Result<Option<String>> {
    let key = match fs::read(dir.join(KEY)) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    let key = protect(&key, false)?;
    if key.is_empty() || !key.iter().all(u8::is_ascii_graphic) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(String::from_utf8(key).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn legacy_bytes(data: &[u8]) -> Vec<u8> {
        #[cfg(windows)]
        return protect(data, true).unwrap();
        #[cfg(target_os = "linux")]
        data.to_vec()
    }
    #[test]
    fn read_legacy_voice_key() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let v = legacy_bytes(b"TEST-ONLY");
        #[cfg(windows)]
        assert_ne!(v, b"TEST-ONLY");
        fs::write(dir.join(KEY), &v).unwrap();
        assert_eq!(read_key(&dir).unwrap().unwrap(), "TEST-ONLY");
        fs::remove_file(dir.join(KEY)).unwrap();
        assert!(read_key(&dir).unwrap().is_none());
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn legacy_voice_key_survives_disabling_startup() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        fs::write(
            &path,
            r#"{"voice":{"startVoice":true,"engine":"seeduplex"}}"#,
        )
        .unwrap();
        fs::write(dir.join(KEY), legacy_bytes(b"legacy-key")).unwrap();
        let open = || crate::state::Store::open(&dir, None).unwrap();
        let mut s = open();
        assert_eq!(s.data.services.seeduplex.key, "legacy-key");
        let mut next = s.data.clone();
        next.voice.start_voice = false;
        s.save(next).unwrap();
        drop(s);
        assert!(!dir.join(KEY).exists());
        assert!(!fs::read_to_string(&path).unwrap().contains("legacy-key"));
        assert_eq!(open().data.services.seeduplex.key, "legacy-key");
        for name in ["state.json", ".hotdog.lock"] {
            fs::remove_file(dir.join(name)).unwrap()
        }
        #[cfg(target_os = "linux")]
        fs::remove_file(dir.join("credentials.key")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
