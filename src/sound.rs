use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

const SND_SYNC: u32 = 0x0000;
const SND_NODEFAULT: u32 = 0x0002;
const SND_ALIAS: u32 = 0x0001_0000;
const SND_FILENAME: u32 = 0x0002_0000;
const MB_ICONASTERISK: u32 = 0x0000_0040;

#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(sound: *const u16, module: *mut c_void, flags: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(sound_type: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn Beep(frequency: u32, duration: u32) -> i32;
}

/// 播放完成提醒音效：默认使用 Windows 系统提示音，也可指定 WAV 文件。
/// 使用同步播放，确保在禁用暂停、程序马上退出时也能把音效播放完整。
pub fn play(sound_file: Option<&Path>) -> Result<String, String> {
    if let Some(path) = sound_file {
        if !path.is_file() {
            return Err(format!("音效文件不存在：{}", path.display()));
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let played = unsafe {
            PlaySoundW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                SND_FILENAME | SND_SYNC | SND_NODEFAULT,
            )
        };
        if played != 0 {
            Ok(format!("已播放自定义音效：{}", path.display()))
        } else {
            Err(format!(
                "无法播放音效文件（仅支持 WAV，且需要可用的音频输出设备）：{}",
                path.display()
            ))
        }
    } else {
        let alias: Vec<u16> = "SystemAsterisk".encode_utf16().chain(Some(0)).collect();
        let played = unsafe {
            PlaySoundW(
                alias.as_ptr(),
                std::ptr::null_mut(),
                SND_ALIAS | SND_SYNC | SND_NODEFAULT,
            )
        };
        if played != 0 {
            return Ok("已播放系统提示音".to_string());
        }

        // 极少数系统没有注册 SystemAsterisk 别名，退回系统信息提示音。
        let beeped = unsafe { MessageBeep(MB_ICONASTERISK) };
        if beeped != 0 {
            Ok("已播放系统提示音".to_string())
        } else {
            Err("系统提示音播放失败（可能没有可用的音频输出设备）".to_string())
        }
    }
}

/// 与 PowerShell 脚本中的 [System.Console]::Beep(1000, 300) 对应：
/// 某个服务从异常恢复为正常时响一声。
pub fn beep_recovered() {
    unsafe {
        let _ = Beep(1000, 300);
    }
}
