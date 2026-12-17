/// Token 相关：DPAPI 加密 / 解密、注册表写入、登录逻辑

// 与 D2Loader.ps1 保持完全一致的 Entropy
const ENTROPY: [u8; 16] = [
    0xc8, 0x76, 0xf4, 0xae, 0x4c, 0x95, 0x2e, 0xfe,
    0xf2, 0xfa, 0x0f, 0x54, 0x19, 0xc0, 0x9c, 0x43,
];

/// 直接声明 DPAPI FFI，避免 windows crate 版本差异
#[cfg(windows)]
#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[cfg(windows)]
extern "system" {
    #[link_name = "CryptProtectData"]
    fn crypt_protect_data(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut core::ffi::c_void,
        p_prompt_struct: *const core::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;

    #[link_name = "CryptUnprotectData"]
    fn crypt_unprotect_data(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut core::ffi::c_void,
        p_prompt_struct: *const core::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;

    #[link_name = "LocalFree"]
    fn local_free(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

/// 用 Windows DPAPI (CurrentUser scope) 加密 token bytes
pub fn dpapi_encrypt_token(plain_token: &str) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let mut token_bytes = plain_token.as_bytes().to_vec();
        let mut entropy_copy = ENTROPY;
        let entropy_blob = DataBlob {
            cb_data: entropy_copy.len() as u32,
            pb_data: entropy_copy.as_mut_ptr(),
        };
        let input_blob = DataBlob {
            cb_data: token_bytes.len() as u32,
            pb_data: token_bytes.as_mut_ptr(),
        };
        let mut output_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };

        let ok = unsafe {
            crypt_protect_data(
                &input_blob,
                std::ptr::null(),
                &entropy_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &mut output_blob,
            )
        };

        if ok == 0 {
            return Err(format!(
                "CryptProtectData failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let data = unsafe {
            let len = output_blob.cb_data as usize;
            let d = std::slice::from_raw_parts(output_blob.pb_data, len).to_vec();
            local_free(output_blob.pb_data as *mut _);
            d
        };
        Ok(data)
    }
    #[cfg(not(windows))]
    {
        Err("DPAPI is only available on Windows".to_string())
    }
}

/// 用 Windows DPAPI 解密 token bytes → 明文 token string
pub fn dpapi_decrypt_token(encrypted: &[u8]) -> Result<String, String> {
    #[cfg(windows)]
    {
        let mut enc_copy = encrypted.to_vec();
        let mut entropy_copy = ENTROPY;
        let entropy_blob = DataBlob {
            cb_data: entropy_copy.len() as u32,
            pb_data: entropy_copy.as_mut_ptr(),
        };
        let input_blob = DataBlob {
            cb_data: enc_copy.len() as u32,
            pb_data: enc_copy.as_mut_ptr(),
        };
        let mut output_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let mut desc_ptr: *mut u16 = std::ptr::null_mut();

        let ok = unsafe {
            crypt_unprotect_data(
                &input_blob,
                &mut desc_ptr,
                &entropy_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &mut output_blob,
            )
        };

        if ok == 0 {
            return Err(format!(
                "CryptUnprotectData failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let data = unsafe {
            let len = output_blob.cb_data as usize;
            let d = std::slice::from_raw_parts(output_blob.pb_data, len).to_vec();
            local_free(output_blob.pb_data as *mut _);
            d
        };
        String::from_utf8(data).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("DPAPI is only available on Windows".to_string())
    }
}

/// 将 token 加密后写入对应游戏的注册表键
/// uid 见 games::get_game（"osic" / "wow"）；region 为服务器代码（CN/KR/EU/US）
pub fn write_token_to_registry(
    plain_token: String,
    game: String,
    region: String,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use winreg::{enums::*, RegKey};

        let cfg = crate::games::get_game(&game)
            .ok_or_else(|| format!("不支持的游戏 uid: {}", game))?;
        let region = if region.trim().is_empty() {
            "CN".to_string()
        } else {
            region
        };
        let protected = dpapi_encrypt_token(&plain_token)?;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(cfg.registry_path()).map_err(|e| e.to_string())?;

        key.set_value("REGION", &region).map_err(|e| e.to_string())?;
        key.set_raw_value(
            "WEB_TOKEN",
            &winreg::RegValue {
                bytes: protected,
                vtype: RegType::REG_BINARY,
            },
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = game;
        let _ = region;
        Err("Registry operations are only available on Windows".to_string())
    }
}

