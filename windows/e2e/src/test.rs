use ushiamy_engine::{Lang, Table};
use ushiamy_shared::{CLSID_SERVICE, SETUP, Settings, Switch, write};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{GUID, HRESULT, HSTRING, Interface, Result, implement, s, w};

/// 見 tip 的 FLAG_DIRECT_KEYS
const DIRECT_KEYS: u32 = 1 << 31;

#[implement(ITfEditSession)]
struct Read(ITfContext, Rc<RefCell<String>>);

#[implement(ITfEditSession)]
struct Erase(ITfContext);

impl ITfEditSession_Impl for Erase_Impl {
    fn DoEditSession(&self, ec: u32) -> windows_core::Result<()> {
        unsafe {
            let range = self.0.GetEnd(ec)?;
            range.ShiftStart(ec, -1, &mut 0, std::ptr::null())?;
            range.SetText(ec, 0, &[])
        }
    }
}

impl ITfEditSession_Impl for Read_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        unsafe {
            let range = self.0.GetStart(ec)?;
            range.ShiftEndToRange(ec, &self.0.GetEnd(ec)?, TF_ANCHOR_END)?;
            let (mut buf, mut n) = ([0u16; 4096], 0);
            range.GetText(ec, 0, &mut buf, &mut n)?;
            self.1.replace(String::from_utf16_lossy(&buf[..n as usize]));
        }
        Ok(())
    }
}

struct Harness {
    keys: ITfKeyEventSink,
    context: ITfContext,
    thread: ITfThreadMgrEx,
    client: u32,
    failed: usize,
    done: usize,
}

impl Harness {
    fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// 回傳按鍵是否被輸入法吃掉
    fn press(&self, vk: VIRTUAL_KEY, shift: bool) -> bool {
        unsafe {
            let mut state = [0u8; 256];
            state[VK_SHIFT.0 as usize] = if shift { 0x80 } else { 0 };
            SetKeyboardState(&state).unwrap();
            let wp = WPARAM(vk.0 as usize);
            let down = LPARAM(1 | (MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as isize) << 16);
            let up = LPARAM(down.0 | 0xc000_0000u32 as i32 as isize);
            let ate = self.keys.OnTestKeyDown(&self.context, wp, down).unwrap().as_bool()
                && self.keys.OnKeyDown(&self.context, wp, down).unwrap().as_bool();
            if self.keys.OnTestKeyUp(&self.context, wp, up).unwrap().as_bool() {
                let _ = self.keys.OnKeyUp(&self.context, wp, up).unwrap();
            }
            self.pump();
            ate
        }
    }

    fn type_keys(&self, text: &str) {
        for c in text.chars() {
            let scan = unsafe { VkKeyScanW(c as u16) };
            self.press(VIRTUAL_KEY(scan as u16 & 0xff), scan & 0x100 != 0);
        }
    }

    fn text(&self) -> String {
        let out = Rc::new(RefCell::new(String::new()));
        let session: ITfEditSession = Read(self.context.clone(), out.clone()).into();
        unsafe {
            self.context.RequestEditSession(self.client, &session, TF_ES_SYNC | TF_ES_READ).unwrap().unwrap();
        }
        out.borrow().clone()
    }

    /// 扮演應用程式處理倒退鍵：刪掉最後一個字
    fn erase(&self) {
        let session: ITfEditSession = Erase(self.context.clone()).into();
        unsafe {
            self.context.RequestEditSession(self.client, &session, TF_ES_SYNC | TF_ES_READWRITE).unwrap().unwrap();
        }
        self.pump();
    }

    fn is_open(&self) -> bool {
        unsafe {
            let c = self.thread.cast::<ITfCompartmentMgr>().unwrap()
                .GetCompartment(&GUID_COMPARTMENT_KEYBOARD_OPENCLOSE).unwrap();
            i32::try_from(&c.GetValue().unwrap()).unwrap_or(0) != 0
        }
    }

    fn check<T: PartialEq + std::fmt::Debug>(&mut self, name: &str, got: T, want: T) {
        self.done += 1;
        if got == want {
            println!("ok    {name}");
        } else {
            self.failed += 1;
            println!("FAIL  {name}：得到 {got:?}，預期 {want:?}");
        }
    }

    /// 等一段時間，期間照常處理計時器等訊息
    fn wait(&self, ms: u64) {
        let begin = std::time::Instant::now();
        while begin.elapsed().as_millis() < ms.into() {
            self.pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// 打字後比對「新增的」文字
    fn types(&mut self, keys: &str, want: &str) {
        let before = self.text();
        self.type_keys(keys);
        let after = self.text();
        let added = after.strip_prefix(&before).unwrap_or(&after).to_string();
        self.check(&format!("打 {keys:?}"), added, want.to_string());
    }
}

fn candidates() -> Option<HWND> {
    own_window(w!("UshiamyCandidates"))
}

/// 錯字修正的氣泡
fn bubble() -> Option<HWND> {
    own_window(w!("UshiamyBubble"))
}

fn own_window(class: windows_core::PCWSTR) -> Option<HWND> {
    unsafe {
        // 使用者可能正在用已安裝的版本打字，只能找本測試程式自己的視窗
        let mut last = None;
        while let Ok(hwnd) = FindWindowExW(None, last, class, None) {
            let mut process = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == GetCurrentProcessId() && IsWindowVisible(hwnd).as_bool() {
                return Some(hwnd);
            }
            last = Some(hwnd);
        }
        None
    }
}

static MOVES: AtomicUsize = AtomicUsize::new(0);

/// 計算候選窗移動或改變大小的次數
unsafe extern "system" fn count_moves(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && candidates() == Some(hwnd) {
        MOVES.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe fn save(path: &Path, w: i32, h: i32, draw: impl FnOnce(HDC)) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let header = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, bitmap.into());
        draw(dc);
        let _ = GdiFlush();
        let size = (w * h * 4) as usize;
        let mut file = b"BM".to_vec();
        file.extend((54 + size as u32).to_le_bytes());
        file.extend([0; 4]);
        file.extend(54u32.to_le_bytes());
        file.extend(std::slice::from_raw_parts((&raw const header).cast::<u8>(), 40));
        file.extend(std::slice::from_raw_parts(bits.cast::<u8>(), size));
        std::fs::write(path, file).unwrap();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

fn capture(out: &Path) {
    let Some(hwnd) = candidates() else { return };
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).unwrap();
        // PW_RENDERFULLCONTENT：才抓得到 Direct2D 內容
        save(out, r.right - r.left, r.bottom - r.top, |dc| {
            let _ = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(2));
        });
    }
}

/// 只寫進測試用的暫用機碼
fn system_light_theme(on: u32) {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = Some((&raw const on).cast());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, w!("SystemUsesLightTheme"), REG_DWORD.0, value, 4).ok().unwrap() };
}

/// 截圖的平均亮度（0–255）
fn brightness(path: &Path) -> u64 {
    let data = std::fs::read(path).unwrap();
    let pixels = data[54..].as_chunks::<4>().0.iter();
    let count = pixels.len() as u64;
    pixels.map(|p| u64::from(p[1])).sum::<u64>() / count // 綠色就足以分辨灰階的明暗
}

/// 等選單出現、讀出各項文字，再逐一送出按鍵
fn drive_menu(thread: u32, keys: &[VIRTUAL_KEY], shot: Option<&Path>) -> Vec<String> {
    let pause = || std::thread::sleep(std::time::Duration::from_millis(120));
    unsafe {
        let find = || {
            let mut found: Option<HWND> = None;
            let mut next = None;
            while let Ok(hwnd) = FindWindowExW(None, next, w!("#32768"), None) {
                if GetWindowThreadProcessId(hwnd, None) == thread && IsWindowVisible(hwnd).as_bool() {
                    found = Some(found.unwrap_or(hwnd));
                }
                next = Some(hwnd);
            }
            found
        };
        let mut hwnd = None;
        for _ in 0..25 {
            pause();
            hwnd = find();
            if hwnd.is_some() {
                break;
            }
        }
        let Some(hwnd) = hwnd else { return vec![] };
        let menu = HMENU(SendMessageW(hwnd, 0x01e1, None, None).0 as *mut c_void); // MN_GETHMENU
        let labels = (0..GetMenuItemCount(Some(menu)))
            .map(|i| {
                let mut buf = [0u16; 64];
                let n = GetMenuStringW(menu, i as u32, Some(&mut buf), MF_BYPOSITION);
                String::from_utf16_lossy(&buf[..n as usize])
            })
            .collect();
        let (last, first) = keys.split_last().unwrap();
        for k in first {
            PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(1)).unwrap();
            pause();
        }
        if let Some(path) = shot {
            // 只截選單（含子選單）所在的範圍
            let (mut r, mut next) = (RECT::default(), None);
            while let Ok(m) = FindWindowExW(None, next, w!("#32768"), None) {
                if GetWindowThreadProcessId(m, None) == thread && IsWindowVisible(m).as_bool() {
                    let (mut one, old) = (RECT::default(), r);
                    GetWindowRect(m, &mut one).unwrap();
                    let _ = UnionRect(&mut r, &old, &one);
                }
                next = Some(m);
            }
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let screen = GetDC(None);
            save(path, w, h, |dc| {
                let _ = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY);
            });
            ReleaseDC(None, screen);
        }
        PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(last.0 as usize), LPARAM(1)).unwrap();
        labels
    }
}

/// 扮演 AI 背景程式：把「嘸睛」改成「嘸精」。收到 stop 時結束，回傳收過的要求。
fn fake_ai() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
    use windows::Win32::System::Pipes::*;
    let mut seen = vec![];
    unsafe {
        let mode = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE;
        let pipe = CreateNamedPipeW(&HSTRING::from(ushiamy_shared::ai_pipe().unwrap()), PIPE_ACCESS_DUPLEX, mode, 1, 4096, 4096, 0, None);
        assert!(!pipe.is_invalid());
        loop {
            let _ = ConnectNamedPipe(pipe, None);
            let (mut buf, mut n) = ([0u8; 4096], 0);
            if ReadFile(pipe, Some(&mut buf), Some(&mut n), None).is_ok() {
                let request = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
                if request == "stop" {
                    let _ = CloseHandle(pipe);
                    return seen;
                }
                std::thread::sleep(std::time::Duration::from_millis(200)); // 真的模型也要算一下
                let reply = request.rfind("嘸睛").filter(|&i| !request[i..].contains('，')).map_or(String::new(), |i| {
                    format!("{}\t嘸睛\t嘸精\n", request[i..].encode_utf16().count())
                });
                let _ = WriteFile(pipe, Some(reply.as_bytes()), Some(&mut n), None);
                let _ = ReadFile(pipe, Some(&mut buf), Some(&mut n), None);
                seen.push(request);
            }
            let _ = DisconnectNamedPipe(pipe);
        }
    }
}

/// 依字根表打出每個字
fn write_with(h: &Harness, table: &Table, text: &str) {
    for c in text.chars().map(String::from) {
        if c == "，" {
            h.type_keys(", ");
            continue;
        }
        let code = table.shortest_code(&c).unwrap();
        let n = table.exact(&code).iter().position(|t| *t == c).unwrap();
        h.type_keys(&code);
        h.type_keys(&if n == 0 { " ".to_string() } else { n.to_string() });
    }
}

/// 在真的編輯元件裡打好幾行
unsafe fn rich(h: &mut Harness, owner: HWND, tables: &Path) {
    unsafe {
        LoadLibraryW(w!("msftedit.dll")).unwrap();
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
        let edit = CreateWindowExW(Default::default(), w!("RICHEDIT50W"), None, style, 0, 0, 480, 250, Some(owner), None, None, None).unwrap();
        // EM_SETEDITSTYLE、SES_USECTF：使用 TSF
        SendMessageW(edit, WM_USER + 204, Some(WPARAM(0x10000)), Some(LPARAM(0x10000)));
        let old = h.context.clone();
        let _ = SetForegroundWindow(owner);
        let _ = SetFocus(Some(edit));
        h.wait(300);
        let focus = h.thread.GetFocus().and_then(|d| d.GetTop());
        h.context = focus.unwrap();
        h.check("焦點在編輯元件", h.context != old, true);
        // 其他功能都打開，確認不會互相影響
        for name in ["Proofread", "ShowHints", "ShowPhonetics", "ShiftToggle", "ShiftLowercase"] {
            write(name, 1).unwrap();
        }
        h.keys.OnSetFocus(true).unwrap();
        let table = Table::load(tables, Lang::Traditional);
        for (line, text) in ["我己經到家了", "他因該不會來了", "我己經到家了"].into_iter().enumerate() {
            write_with(h, &table, text);
            h.wait(700);
            h.check(&format!("編輯元件第 {} 行會提示", line + 1), bubble().is_some(), true);
            h.press(VK_RETURN, false);
            // EM_REPLACESEL：換行
            SendMessageW(edit, 0xc2, Some(WPARAM(1)), Some(LPARAM(w!("\r\n").as_ptr() as isize)));
            h.pump();
        }
        write_with(h, &table, "我己經很煩腦");
        h.press(VK_RETURN, false);
        SendMessageW(edit, 0xc2, Some(WPARAM(1)), Some(LPARAM(w!("\r\n").as_ptr() as isize)));
        for _ in 0..2 {
            h.wait(700);
            h.press(VK_SPACE, false);
        }
        h.check("還沒停頓就換行，仍依序修正上一行", h.text().contains("我已經很煩惱"), true);
        h.keys.OnSetFocus(true).unwrap();
        // EM_SETSEL、EM_GETSEL
        let go = |h: &Harness, at: usize| {
            SendMessageW(edit, 0xb1, Some(WPARAM(at)), Some(LPARAM(at as isize)));
            h.press(VK_LEFT, false);
        };
        let caret = || SendMessageW(edit, 0xb0, None, None).0 & 0xffff;
        SendMessageW(edit, WM_SETTEXT, None, Some(LPARAM(w!("").as_ptr() as isize)));
        write_with(h, &table, "我己經很煩腦");
        go(h, 1);
        for _ in 0..2 {
            h.wait(700);
            h.press(VK_SPACE, false);
        }
        h.check("移動游標後仍依序修正", h.text().trim_end().to_string(), "我已經很煩惱".to_string());
        h.check("游標留在移過去的地方", caret(), 1);
        SendMessageW(edit, WM_SETTEXT, None, Some(LPARAM(w!("").as_ptr() as isize)));
        h.keys.OnSetFocus(true).unwrap();
        write_with(h, &table, "好，我己經來");
        go(h, 0);
        write_with(h, &table, "很煩腦，");
        for _ in 0..2 {
            h.wait(700);
            h.press(VK_SPACE, false);
        }
        h.check("兩個地方打的都會檢查", h.text().trim_end().to_string(), "很煩惱，好，我已經來".to_string());
    }
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn main() {
    let args: Vec<String> = std::env::args().collect();
    // test.sh 把本程式另存成設定程式：選單執行它時只記下參數
    let exe = std::env::current_exe().unwrap();
    if exe.ends_with(SETUP) {
        return std::fs::write(exe.with_extension("args"), args[1..].join(" ")).unwrap();
    }
    let (dll, out) = (HSTRING::from(&args[1]), Path::new(&args[2]));
    // 把本程式的 HKCU 導向暫用機碼，測試改設定時不會動到使用者正在用的設定
    let sandbox = w!("Software\\Ushiamy-e2e");
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, sandbox, &mut key).ok().unwrap();
        RegOverridePredefKey(HKEY_CURRENT_USER, Some(key)).ok().unwrap();
    }
    let failed = std::panic::catch_unwind(|| unsafe { run(&dll, out, args.get(3).map_or("full", String::as_str)) }).unwrap_or(true);
    unsafe {
        let _ = RegOverridePredefKey(HKEY_CURRENT_USER, None);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, sandbox);
    }
    std::process::exit(i32::from(failed));
}

/// `mode`：open 只確認能載入、打字、開候選窗；rich 在 RichEdit（記事本等用的編輯元件）裡測錯字修正；其他測全部
unsafe fn run(dll: &HSTRING, out: &Path, mode: &str) -> bool {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
        // 設定也導到測試用的位置，不碰使用者自己的
        let home = Path::new(&dll.to_string()).with_extension("home");
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("APPDATA", home.join("AppData"));
        // 舊版位置的自訂詞，啟用時就要讀得到
        let old_words = home.join("AppData").join("Ushiamy").join("user.txt");
        std::fs::create_dir_all(old_words.parent().unwrap()).unwrap();
        std::fs::write(&old_words, "zzzzz 舊位置\r\n").unwrap();
        for s in Switch::ALL {
            write(s.name(), Settings::default().get(s).into()).unwrap();
        }
        write("FontSize", Settings::default().font_size).unwrap();
        let module = LoadLibraryW(dll).expect("載入 DLL");
        type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
        let get: GetClass = std::mem::transmute(GetProcAddress(module, s!("DllGetClassObject")).unwrap());
        let mut raw = std::ptr::null_mut();
        get(&CLSID_SERVICE, &IClassFactory::IID, &mut raw).unwrap();
        let factory = IClassFactory::from_raw(raw);
        let tip: ITfTextInputProcessorEx = factory.CreateInstance(None).unwrap();

        let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("UshiamyE2E"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, class.lpszClassName, w!("Ushiamy E2E"), WS_OVERLAPPEDWINDOW,
            200, 200, 500, 300, None, None, None, None).unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let thread: ITfThreadMgrEx = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).unwrap();
        let mut client = 0;
        thread.ActivateEx(&mut client, TF_TMAE_NOACTIVATETIP).unwrap();
        let document = thread.CreateDocumentMgr().unwrap();
        let (mut context, mut cookie) = (None, 0);
        document.CreateContext(client, 0, None, &mut context, &mut cookie).unwrap();
        let context = context.unwrap();
        document.Push(&context).unwrap();
        let _ = thread.AssociateFocus(hwnd, &document);
        thread.SetFocus(&document).unwrap();

        tip.ActivateEx(&thread.cast::<ITfThreadMgr>().unwrap(), client, DIRECT_KEYS).expect("ActivateEx");
        let mut h = Harness { keys: tip.cast().unwrap(), context, thread, client, failed: 0, done: 0 };
        h.pump();

        h.check("預設為中文", h.is_open(), true);
        h.types("oek ", "嘸");
        if mode == "rich" {
            rich(&mut h, hwnd, &Path::new(&dll.to_string()).parent().unwrap().parent().unwrap().join("tables"));
            tip.Deactivate().unwrap();
            h.pump();
            println!("{} 項，{} 項失敗", h.done, h.failed);
            return h.failed > 0;
        }
        if mode == "open" {
            h.type_keys("yneu");
            h.check("候選窗出現", candidates().is_some(), true);
            h.type_keys("\x1b");
            tip.Deactivate().unwrap();
            h.pump();
            println!("{} 項，{} 項失敗", h.done, h.failed);
            return h.failed > 0;
        }
        h.types("mhu1", "睛");
        h.types("mhu, ", "精，");
        h.types("hello\n", "hello");
        h.types("cofu\x1b", "");
        h.types(",,ctcofu ", "虾");
        h.types(",,jfqo ", "畑");
        h.types(",,t", "");

        let tables = Path::new(&dll.to_string()).parent().unwrap().parent().unwrap().join("tables");
        let (table, hidden) = (tables.join("japanese.ushiamy"), tables.join("hidden"));
        std::fs::rename(&table, &hidden).unwrap();
        h.types(",,joek ", "嘸"); // 沒有日文字根表：留在繁體
        std::fs::rename(&hidden, &table).unwrap();

        // 自訂詞：各使用者自己的檔案，存檔後切換視窗就生效
        for lang in [Lang::Traditional, Lang::Japanese] {
            assert!(Table::load(&tables, lang).exact("zzzzz").is_empty(), "要用官方沒有的字碼");
        }
        h.types("zzzzz ", "舊位置");
        let words = ushiamy_shared::prepare_words().unwrap();
        assert!(words.starts_with(&home));
        h.check("舊的自訂詞搬到新位置", std::fs::read(&words).unwrap() == std::fs::read(&old_words).unwrap(), true);
        std::fs::write(&words, "zzzzz 新的自訂詞\r\noek 嘸\r\n").unwrap();
        h.types("zzzzz ", "舊位置");
        h.keys.OnSetFocus(true).unwrap();
        h.types("zzzzz ", "新的自訂詞");
        h.types(",,jzzzzz ", "新的自訂詞");
        h.types(",,t", "");
        std::fs::write(&words, "").unwrap();
        h.keys.OnSetFocus(true).unwrap();
        h.type_keys("zzzzz ");
        h.check("刪掉的自訂詞不再出現", h.text().ends_with("新的自訂詞"), true);
        h.type_keys("\x1b");
        h.types("oek ", "嘸");

        h.types("'mnfo\x1b", "");
        h.types("';vu8\n", "ㄒㄧㄚ");
        write("ShowPhonetics", 1).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        for (keys, shot) in [("'mnfo ", "homophones.bmp"), ("';vu8 ", "phonetic.bmp")] {
            h.type_keys(keys);
            std::thread::sleep(std::time::Duration::from_millis(200));
            h.pump();
            h.check("列出同音字", candidates().is_some(), true);
            capture(&out.join(shot));
            let before = h.text();
            h.type_keys(" ");
            h.check("送出一個同音字", h.text() != before && candidates().is_none(), true);
        }
        write("ShowPhonetics", 0).unwrap();
        h.keys.OnSetFocus(true).unwrap();

        h.type_keys("yneu");
        h.check("候選窗出現", candidates().is_some(), true);
        std::thread::sleep(std::time::Duration::from_millis(200));
        h.pump();
        capture(&out.join("candidates.bmp"));
        let hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None,
            Some(count_moves), GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
        h.check("監看候選窗位置", hook.is_invalid(), false);
        for key in [VK_DOWN, VK_DOWN, VK_UP] {
            h.press(key, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        h.pump();
        h.check("上下移動選取時候選窗不動", MOVES.load(Ordering::Relaxed), 0);
        capture(&out.join("moved.bmp"));
        let _ = UnhookWinEvent(hook);
        h.type_keys("\x1b");
        h.check("候選窗消失", candidates().is_none(), true);
        h.type_keys("feba");
        std::thread::sleep(std::time::Duration::from_millis(200));
        h.pump();
        capture(&out.join("hint.bmp"));
        if let Some(w) = candidates() {
            let before = h.text();
            SendMessageW(w, WM_LBUTTONUP, None, Some(LPARAM(12 << 16 | 12)));
            h.pump();
            let after = h.text();
            h.check("滑鼠點選", after.ends_with('對') && after.len() < before.len() + 3, true);
        }

        let table = Table::load(&tables, Lang::Traditional);
        // 還沒有設定檔時，沿用登錄檔的舊設定
        let settings = home.join(".ushiamy").join("settings.txt");
        let saved = std::fs::read(&settings).unwrap();
        std::fs::remove_file(&settings).unwrap();
        let on = 1u32;
        RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\Ushiamy"), w!("ShowPhonetics"), REG_DWORD.0, Some((&raw const on).cast()), 4).ok().unwrap();
        h.check("沿用登錄檔的舊設定", Settings::load().show_phonetics, true);
        write("FontSize", 30).unwrap();
        let s = Settings::load();
        h.check("舊設定搬進共用的檔案", (s.show_phonetics, s.font_size), (true, 30));
        // 舊版自動完成累計的資料，更新時由設定程式清掉
        let learned = home.join(".ushiamy").join("learn");
        std::fs::create_dir_all(&learned).unwrap();
        std::fs::write(learned.join("learned.txt"), "舊的詞\t3\t1\r\n").unwrap();
        std::fs::write(&settings, "Learn=1\r\nFontSize=30\r\n").unwrap();
        ushiamy_shared::clear_learned().unwrap();
        h.check("清掉舊版累計的資料，保留其他設定",
            (learned.exists(), std::fs::read_to_string(&settings).unwrap().as_str()), (false, "FontSize=30\r\nLearn=0\r\n"));
        std::fs::write(&settings, saved).unwrap();
        h.keys.OnSetFocus(true).unwrap();

        // 錯字修正：停頓才跳出，按空白鍵套用
        let write_text = |h: &Harness, text: &str| write_with(h, &table, text);
        write_text(&h, "我己經");
        h.wait(700);
        h.check("預設沒有錯字修正", (bubble().is_none(), h.text().ends_with("我己經")), (true, true));
        h.keys.OnSetFocus(true).unwrap();
        write("Proofread", 1).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，我己經");
        h.wait(250);
        h.check("還沒停夠久不提示", bubble().is_none(), true);
        while bubble().is_none() {
            h.wait(10);
        }
        // 一跳出就按，也要能套用
        h.check("空白鍵有被攔截", h.press(VK_SPACE, false), true);
        h.check("空白鍵套用", (h.text().ends_with("，我已經"), bubble().is_none()), (true, true));
        h.types("oek ", "嘸");
        write_text(&h, "，自已嘸");
        h.wait(1000);
        h.press(VK_SPACE, false);
        h.types("oek ", "嘸");
        h.check("套用後游標留在原位", h.text().ends_with("，自己嘸嘸"), true);
        write_text(&h, "，己經，自已");
        for _ in 0..2 {
            h.wait(1000);
            h.press(VK_SPACE, false);
        }
        h.check("連打的各段依序提示", h.text().ends_with("，已經，自己"), true);
        h.wait(700);
        h.check("沒有錯字不提示", bubble().is_none(), true);
        write_text(&h, "，我己經很煩腦因該走");
        for _ in 0..3 {
            h.wait(700);
            h.press(VK_SPACE, false);
        }
        h.check("同一句的多個錯字依序套用", h.text().ends_with("，我已經很煩惱應該走"), true);
        h.wait(700);
        write_text(&h, "，我己經很煩腦");
        h.wait(700);
        write_text(&h, "嘸");
        h.wait(700);
        h.press(VK_SPACE, false);
        h.check("略過前一個，接著提示同一句的下一個", h.text().ends_with("，我己經很煩惱嘸"), true);
        h.wait(700);
        h.check("回頭提示略過的", bubble().is_some(), true);
        h.press(VK_SPACE, false);
        h.check("略過的也能套用", h.text().ends_with("，我已經很煩惱嘸"), true);
        write_text(&h, "，我己經很煩腦，好嘸");
        h.press(VK_BACK, false);
        h.erase();
        for _ in 0..2 {
            write_text(&h, "嘸");
            h.wait(700);
            h.press(VK_SPACE, false);
        }
        h.check("按過倒退鍵仍檢查前面各段", h.text().ends_with("，我已經很煩惱，好嘸嘸"), true);
        h.wait(700);
        write_text(&h, "，煩腦");
        h.wait(700);
        SendMessageW(bubble().unwrap(), WM_LBUTTONUP, None, None);
        h.pump();
        h.check("點氣泡套用", (h.text().ends_with("，煩惱"), bubble().is_none()), (true, true));
        h.wait(700);
        h.check("沒有提示時空白鍵交給應用程式", h.press(VK_SPACE, false), false);
        write_text(&h, "，因該");
        h.wait(700);
        let mut r = RECT::default();
        GetWindowRect(bubble().unwrap(), &mut r).unwrap();
        let (wide, high, screen) = (r.right - r.left + 80, r.bottom - r.top + 80, GetDC(None));
        // 直接截畫面，才看得出邊角與箭頭旁是透明的
        save(&out.join("typo.bmp"), wide, high, |dc| {
            let _ = BitBlt(dc, 0, 0, wide, high, Some(screen), r.left - 40, r.top - 40, SRCCOPY);
        });
        ReleaseDC(None, screen);
        h.type_keys("o\x1b");
        h.check("繼續打字就收起提示", (h.text().ends_with("因該"), bubble().is_none()), (true, true));
        for want in [true, true, false] {
            write_text(&h, "嘸");
            h.wait(700);
            h.check("一直不理會時，同一處最多提示三次", bubble().is_some(), want);
        }
        write_text(&h, "，因該");
        h.wait(700);
        h.check("別處再打同一個錯詞仍會提示", bubble().is_some(), true);
        for _ in 0..2 {
            h.press(VK_BACK, false);
            h.erase();
        }
        write_text(&h, "因該");
        h.wait(700);
        h.check("刪掉重打會再提示", bubble().is_some(), true);
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，辨法");
        h.wait(700);
        h.check("Esc 有被攔截", h.press(VK_ESCAPE, false), true);
        h.check("Esc 收起提示", (h.text().ends_with("辨法"), bubble().is_none()), (true, true));
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，辨法己經");
        h.wait(700);
        h.press(VK_SPACE, false);
        h.check("Esc 後不再提示這個詞，但不擋同一句的其他錯字", h.text().ends_with("，辨法已經"), true);
        h.keys.OnSetFocus(true).unwrap();
        h.wait(700);
        // AI：由測試扮演背景程式，只認得「嘸睛」
        write("ProofreadAi", 1).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，嘸睛嘸");
        h.wait(700);
        h.check("沒有背景程式時不影響打字", (h.text().ends_with("，嘸睛嘸"), bubble().is_none()), (true, true));
        h.keys.OnSetFocus(true).unwrap();
        let ai = std::thread::spawn(fake_ai);
        std::thread::sleep(std::time::Duration::from_millis(200));
        write_text(&h, "，我嘸睛嘸");
        h.wait(1200);
        h.press(VK_SPACE, false);
        h.pump();
        h.check("套用 AI 的修改", (h.text().ends_with("，我嘸精嘸"), bubble().is_none()), (true, true));
        h.wait(1200);
        h.check("AI 沒找到就不提示", bubble().is_none(), true);
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，嘸睛我己經嘸睛");
        for _ in 0..3 {
            h.wait(1200);
            h.press(VK_SPACE, false);
        }
        h.check("同一句有字庫與 AI 找到的錯字", h.text().ends_with("，嘸精我已經嘸精"), true);
        h.keys.OnSetFocus(true).unwrap();
        write("ProofreadAi", 0).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        write_text(&h, "，嘸睛");
        h.wait(900);
        h.check("關閉 AI 後不再詢問", bubble().is_none(), true);
        h.keys.OnSetFocus(true).unwrap();
        let mut pipe = std::fs::OpenOptions::new().read(true).write(true).open(ushiamy_shared::ai_pipe().unwrap()).unwrap();
        std::io::Write::write_all(&mut pipe, b"stop").unwrap();
        h.check("詢問的內容", ai.join().unwrap().iter().any(|r| r.ends_with("，我嘸睛嘸")), true);
        // 有指定模型資料夾時，也試真的背景程式：由輸入法自己啟動
        if let Some(from) = std::env::var_os("USHIAMY_AI_DIR") {
            let dir = ushiamy_shared::ai_dir().unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            for f in std::fs::read_dir(from).unwrap().flatten().filter(|f| f.path().is_file()) {
                std::fs::hard_link(f.path(), dir.join(f.file_name())).unwrap();
            }
            write("ProofreadAi", 1).unwrap();
            h.keys.OnSetFocus(true).unwrap();
            write_text(&h, "，這件事情真的很另人難過");
            let begin = std::time::Instant::now();
            while bubble().is_none() && begin.elapsed().as_secs() < 12 {
                h.wait(50);
            }
            println!("      從啟動模型到跳出 {:?}", begin.elapsed());
            h.press(VK_SPACE, false);
            h.pump();
            h.check("真的 AI 改正", h.text().ends_with("，這件事情真的很令人難過"), true);
            write_text(&h, "，我們在次感謝大家");
            let begin = std::time::Instant::now();
            while bubble().is_none() && begin.elapsed().as_secs() < 5 {
                h.wait(10);
            }
            println!("      停手後到跳出 {:?}", begin.elapsed());
            h.press(VK_SPACE, false);
            h.pump();
            h.check("真的 AI 再改一個", h.text().ends_with("，我們再次感謝大家"), true);
            write("ProofreadAi", 0).unwrap();
        }
        write("Proofread", 0).unwrap();
        h.keys.OnSetFocus(true).unwrap();

        h.check("預設切換鍵為 Caps Lock", h.press(VK_CAPITAL, false) && !h.is_open(), true);
        h.press(VK_SHIFT, true);
        h.check("預設不用 Shift 切換", h.is_open(), false);
        write("CapsToggle", 0).unwrap();
        h.keys.OnSetFocus(true).unwrap();

        h.press(VK_SHIFT, true);
        h.check("改選 Shift 後可切換", h.is_open(), true);
        h.press(VK_SHIFT, true);
        h.check("Shift 切到英文", h.is_open(), false);
        h.check("英文模式不吃鍵", h.press(VK_A, false), false);
        h.press(VK_SHIFT, true);
        h.check("Shift 切回中文", h.is_open(), true);

        h.check("選 Shift 時不攔截 Caps", h.press(VK_CAPITAL, false), false);
        write("CapsToggle", 1).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        h.check("選 Caps 後被攔截", h.press(VK_CAPITAL, false), true);
        h.check("Caps 切到英文", h.is_open(), false);
        std::thread::sleep(std::time::Duration::from_millis(80));
        h.press(VK_CAPITAL, false);
        h.check("Caps 切回中文", h.is_open(), true);
        h.press(VK_SHIFT, true);
        h.check("選 Caps 時 Shift 不切換", h.is_open(), true);
        h.type_keys("ab");
        std::thread::sleep(std::time::Duration::from_millis(80));
        let before = h.text();
        h.press(VK_CAPITAL, false);
        h.check("組字中切英文保留字母", h.text(), before);
        h.check("候選窗已關閉", candidates().is_none(), true);

        // 工作列圖示
        if let Ok(item) = h.thread.cast::<ITfLangBarItemMgr>().and_then(|m| m.GetItem(&GUID_LBI_INPUTMODE)) {
            let button: ITfLangBarItemButton = item.cast().unwrap();
            for open in [false, true] {
                if h.is_open() != open {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    h.press(VK_CAPITAL, false);
                }
                let icon = button.GetIcon().unwrap();
                let mut info = ICONINFO::default();
                GetIconInfo(icon, &mut info).unwrap();
                let mut b = BITMAP::default();
                GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
                println!("圖示 {}x{}", b.bmWidth, b.bmHeight);
                save(&out.join(format!("icon-{open}.bmp")), b.bmWidth, b.bmHeight, |dc| {
                    let area = RECT { left: 0, top: 0, right: b.bmWidth, bottom: b.bmHeight };
                    FillRect(dc, &area, CreateSolidBrush(COLORREF(0x707070)));
                    DrawIconEx(dc, 0, 0, icon, b.bmWidth, b.bmHeight, 0, None, DI_NORMAL).unwrap();
                });
            }
        } else {
            println!("skip  取不到語言列按鈕");
        }

        // 右鍵選單：另一個執行緒負責截圖並用鍵盤操作
        if let Ok(item) = h.thread.cast::<ITfLangBarItemMgr>().and_then(|m| m.GetItem(&GUID_LBI_INPUTMODE)) {
            let button: ITfLangBarItemButton = item.cast().unwrap();
            let menu = |keys: Vec<VIRTUAL_KEY>, shot: Option<std::path::PathBuf>| {
                let main = GetCurrentThreadId();
                let robot = std::thread::spawn(move || drive_menu(main, &keys, shot.as_deref()));
                let area = RECT::default();
                // 選單開在滑鼠的另一側，否則滑過選單的游標會搶走鍵盤選取
                let mut mouse = POINT::default();
                let _ = GetCursorPos(&mut mouse);
                let half = GetSystemMetrics(SM_CXSCREEN) / 2;
                let x = if mouse.x < half { half + 100 } else { 40 };
                button.OnClick(TF_LBI_CLK_RIGHT, POINT { x, y: 900 }, &area).unwrap();
                robot.join().unwrap()
            };
            let (down, right, enter) = (VK_DOWN, VK_RIGHT, VK_RETURN);
            // 開一次選單很慢，每種動作只選一項；其他項目走同一段程式，不逐一點
            // 切換模式：第 4 項 → 日文
            let labels = menu(vec![down, down, down, down, enter], None);
            println!("選單：{labels:?}");
            h.check("選單有開啟", labels.len(), 18);
            h.check("最下方是版本", labels.last().map(String::as_str), Some(concat!("版本 ", env!("CARGO_PKG_VERSION"))));
            h.types("fqo ", "畑");
            h.types(",,t", "");
            h.types("oek ", "嘸");
            // 子選單：第 6 項中英文切換鍵 → Shift。順便確認選單跟隨系統的深色，不受宿主程式影響
            system_light_theme(0);
            let shot = out.join("menu.bmp");
            menu([vec![down; 6], vec![right, down, enter]].concat(), Some(shot.clone()));
            h.check("選單改用 Shift 切換", Settings::load().caps_toggle, false);
            h.check("選單跟隨系統深色", brightness(&shot) < 128, true);
            // 設定程式：第 13 項匯入字根表
            let record = Path::new(&dll.to_string()).with_file_name(SETUP).with_extension("args");
            let _ = std::fs::remove_file(&record);
            menu([vec![down; 13], vec![enter]].concat(), None);
            let ran = (0..50).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                std::fs::read_to_string(&record).ok().filter(|s| !s.is_empty())
            });
            h.check("選單執行設定程式", ran.as_deref(), Some("import --pick"));
        }

        h.check("Shift+字母預設放行（大寫）", h.press(VK_A, true), false);
        h.types("cofuA", "蝦A");
        write("ShiftLowercase", 1).unwrap();
        h.keys.OnSetFocus(true).unwrap();
        h.types("AB", "ab");
        h.types("cofuA", "蝦a");

        write("DefaultChinese", 0).unwrap();
        tip.Deactivate().unwrap();
        tip.ActivateEx(&h.thread.cast::<ITfThreadMgr>().unwrap(), client, DIRECT_KEYS).unwrap();
        h.check("可設定預設英文", h.is_open(), false);
        tip.Deactivate().unwrap();
        h.pump();
        println!("{} 項，{} 項失敗", h.done, h.failed);
        h.failed > 0
    }
}
