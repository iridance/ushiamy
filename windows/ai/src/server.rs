//! 等輸入法透過具名管道送來文字，回覆要改的地方。沒有網路功能，也不寫入檔案。

use crate::check::Checker;
use crate::model::Error;
use std::time::{Duration, Instant};
use ushiamy_shared::{Settings, ai_dir, ai_pipe};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows_core::HSTRING;

/// 這麼久沒用就結束，釋放記憶體；下次要用時輸入法會再啟動
const IDLE: Duration = Duration::from_secs(600);
/// 多久確認一次是不是該結束
const TICK: u32 = 30_000;
/// 輸入法連上後應該立刻送出要求
const PATIENCE: u32 = 2_000;

/// 等一個非同步動作完成；逾時就取消，回傳 None。
unsafe fn finish(pipe: HANDLE, started: windows_core::Result<()>, io: &OVERLAPPED, ms: u32) -> Option<windows_core::Result<u32>> {
    unsafe {
        if let Err(e) = started
            && e.code() != ERROR_IO_PENDING.to_hresult()
        {
            return Some(if e.code() == ERROR_PIPE_CONNECTED.to_hresult() { Ok(0) } else { Err(e) });
        }
        let late = WaitForSingleObject(io.hEvent, ms) != WAIT_OBJECT_0;
        if late {
            let _ = CancelIoEx(pipe, Some(io));
        }
        let mut n = 0;
        let result = GetOverlappedResult(pipe, io, &mut n, true).map(|()| n);
        // 取消前剛好完成的仍然算數
        if late && result.is_err() { None } else { Some(result) }
    }
}

pub fn run() -> Result<(), Error> {
    let name = HSTRING::from(ai_pipe().ok_or("找不到使用者資料夾")?);
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let rule = HSTRING::from(ushiamy_shared::only_me()?);
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut descriptor, None)?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // 已經有一個在執行時會失敗，這個就結束。先建立管道再載入模型，輸入法才知道已經啟動
        let pipe = CreateNamedPipeW(
            &name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS,
            1, 4096, 4096, 0, Some(&security),
        );
        if pipe.is_invalid() {
            return Err(windows_core::Error::from_thread().into());
        }
        let event = CreateEventW(None, true, false, None)?;
        let mut checker = Checker::load(&ai_dir().ok_or("找不到使用者資料夾")?)?;
        let mut used = Instant::now();
        loop {
            let io = || {
                let _ = ResetEvent(event);
                OVERLAPPED { hEvent: event, ..Default::default() }
            };
            let mut wait = io();
            let started = ConnectNamedPipe(pipe, Some(&mut wait));
            if finish(pipe, started, &wait, TICK).is_none() {
                let s = Settings::load();
                if used.elapsed() > IDLE || !(s.proofread && s.proofread_ai) {
                    return Ok(());
                }
                continue;
            }
            used = Instant::now();
            let mut buf = [0u8; 4096];
            let mut read = io();
            let started = ReadFile(pipe, Some(&mut buf), None, Some(&mut read));
            if let Some(Ok(n)) = finish(pipe, started, &read, PATIENCE)
                && let Ok(request) = std::str::from_utf8(&buf[..n as usize])
            {
                let reply = checker.answer(request).unwrap_or_default();
                // 空訊息也要送，輸入法才知道檢查完了
                let mut write = io();
                let started = WriteFile(pipe, Some(reply.as_bytes()), None, Some(&mut write));
                let sent = finish(pipe, started, &write, PATIENCE);
                if matches!(sent, Some(Ok(_))) {
                    // 等輸入法讀完並關閉，太早中斷會讓它收不到
                    let mut last = io();
                    let started = ReadFile(pipe, Some(&mut buf), None, Some(&mut last));
                    let _ = finish(pipe, started, &last, PATIENCE);
                }
            }
            let _ = DisconnectNamedPipe(pipe);
        }
    }
}
