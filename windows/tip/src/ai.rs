//! 向背景程式（windows/ai）詢問剛打的文字有沒有錯字。全部非同步，不讓打字停下來等。

use std::cell::Cell;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::time::{Duration, Instant};
use ushiamy_engine::typo::Typo;
use ushiamy_shared::{AI, ai_dir, ai_pipe};
use windows::Win32::Foundation::*;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows_core::{HSTRING, PCWSTR, PWSTR, Result};

/// 啟動失敗時不要一直重試
const RETRY: Duration = Duration::from_secs(60);

pub fn is_installed() -> bool {
    ai_dir().is_some_and(|d| d.join(AI).exists())
}

/// 啟動背景程式；已經在執行時，新的那個會自己結束。
pub fn launch() {
    thread_local! {
        static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    }
    if LAST.get().is_some_and(|t| t.elapsed() < RETRY) || is_app_container() {
        return;
    }
    let Some(dir) = ai_dir().filter(|_| is_installed()) else { return };
    LAST.set(Some(Instant::now()));
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (exe, dir) = (wide(dir.join(AI).as_os_str()), wide(dir.as_os_str()));
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    // 盡量脫離目前程式的工作群組，它關閉時才不會一起被結束；不允許時退而求其次
    for extra in [CREATE_BREAKAWAY_FROM_JOB, PROCESS_CREATION_FLAGS(0)] {
        let flags = CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS | extra;
        let started = unsafe {
            CreateProcessW(PCWSTR(exe.as_ptr()), None::<PWSTR>, None, None, false, flags, None,
                PCWSTR(dir.as_ptr()), &startup, &mut process)
        };
        if started.is_ok() {
            unsafe {
                let _ = CloseHandle(process.hThread);
                let _ = CloseHandle(process.hProcess);
            }
            return;
        }
    }
}

/// 市集 App 受限制，不能啟動背景程式。
fn is_app_container() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let (mut value, mut size) = (0u32, 0);
        let out = Some((&raw mut value).cast::<c_void>());
        let ok = GetTokenInformation(token, TokenIsAppContainer, out, 4, &mut size).is_ok();
        let _ = CloseHandle(token);
        !ok || value != 0
    }
}

/// 進行中的一次詢問
struct Call {
    pipe: HANDLE,
    // 系統會在完成時寫入，位置不能移動
    io: Box<OVERLAPPED>,
    buf: Box<[u8; 4096]>,
    /// 沒有進行中的非同步動作
    done: bool,
}

impl Call {
    fn start(request: &str) -> Result<Call> {
        let name = HSTRING::from(ai_pipe().ok_or(ERROR_PATH_NOT_FOUND)?);
        unsafe {
            // 只讓對方知道是誰，不讓它以這個程式的身分做事
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
            let access = (GENERIC_READ | GENERIC_WRITE).0;
            let pipe = CreateFileW(&name, access, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None)?;
            let mut call = Call { pipe, io: Box::default(), buf: Box::new([0; 4096]), done: true };
            if !ushiamy_shared::is_mine(pipe) {
                return Err(ERROR_ACCESS_DENIED.into());
            }
            call.io.hEvent = CreateEventW(None, true, false, None)?;
            SetNamedPipeHandleState(pipe, Some(&PIPE_READMODE_MESSAGE), None, None)?;
            let mut n = 0;
            let started = TransactNamedPipe(pipe, Some(request.as_ptr().cast()), request.len() as u32,
                Some(call.buf.as_mut_ptr().cast()), call.buf.len() as u32, &mut n, Some(&mut *call.io));
            match started {
                Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(e),
                _ => call.done = false,
            }
            Ok(call)
        }
    }

    /// 還沒完成時回傳 None
    fn poll(&mut self) -> Option<Result<String>> {
        let mut n = 0;
        let result = unsafe { GetOverlappedResult(self.pipe, &*self.io, &mut n, false) };
        if let Err(e) = &result
            && e.code() == ERROR_IO_INCOMPLETE.to_hresult()
        {
            return None;
        }
        self.done = true;
        Some(result.map(|()| String::from_utf8_lossy(&self.buf[..n as usize]).into_owned()))
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        unsafe {
            if !self.done {
                let _ = CancelIoEx(self.pipe, Some(&*self.io));
                let _ = GetOverlappedResult(self.pipe, &*self.io, &mut 0, true);
            }
            if !self.io.hEvent.is_invalid() {
                let _ = CloseHandle(self.io.hEvent);
            }
            let _ = CloseHandle(self.pipe);
        }
    }
}

/// 對一段文字的詢問，直到有答案為止
pub struct Question {
    pub text: String,
    fresh: usize,
    asked: Instant,
    call: Option<Call>,
    answer: Option<Vec<Typo>>,
}

/// 載入模型要幾秒，超過這個時間就不等了
const GIVE_UP: Duration = Duration::from_secs(10);

impl Question {
    pub fn new(text: String, fresh: usize) -> Self {
        let mut out = Question { text, fresh, asked: Instant::now(), call: None, answer: None };
        out.connect();
        out
    }

    /// 之前問的範圍有沒有涵蓋這次要的
    pub fn covers(&self, text: &str, fresh: usize) -> bool {
        self.text == text && self.fresh >= fresh
    }

    fn connect(&mut self) {
        match Call::start(&format!("{}\n{}", self.fresh, self.text)) {
            Ok(call) => self.call = Some(call),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => launch(),
            // 正在處理別的要求，下次再試
            Err(_) => {}
        }
    }

    /// 要改的地方，依位置排序；還沒有答案時回傳 None。
    pub fn poll(&mut self) -> Option<&[Typo]> {
        if self.answer.is_none() {
            match self.call.as_mut().map(Call::poll) {
                None => self.connect(),
                Some(None) => {}
                Some(Some(reply)) => {
                    self.call = None;
                    self.answer = Some(reply.map(|r| r.lines().filter_map(parse).collect()).unwrap_or_default());
                }
            }
            if self.answer.is_none() && self.asked.elapsed() > GIVE_UP {
                self.call = None;
                self.answer = Some(vec![]);
            }
        }
        self.answer.as_deref()
    }
}

fn parse(line: &str) -> Option<Typo> {
    let mut parts = line.split('\t');
    let typo = Typo { back: parts.next()?.parse().ok()?, wrong: parts.next()?.into(), right: parts.next()?.into() };
    let len = |s: &str| s.encode_utf16().count();
    (parts.next().is_none() && !typo.wrong.is_empty() && len(&typo.wrong) == len(&typo.right)).then_some(typo)
}
