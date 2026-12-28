//! 命令列參數。只在這裡解析一次，其他地方都用這裡的型別。不依賴 Windows，可在任何平台測試。

use std::path::{Path, PathBuf};

const SILENT: [&str; 4] = ["--silent", "--quiet", "/S", "/quiet"];
// 以下三個只供重新啟動提權的自己時使用
const ELEVATED: &str = "--elevated";
const DICT: &str = "--dict";
/// 這次安裝不匯入字根表
const NO_TABLES: &str = "--no-tables";

/// 已經決定的字根表來源
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// 已安裝的官方嘸蝦米
    Official,
    Tab(PathBuf),
    Cin(PathBuf),
}

impl Source {
    /// 由選項名稱與路徑建立；不是指定檔案的選項時回傳 None。
    pub fn from_option(name: &str, path: &Path) -> Option<Source> {
        match name {
            "--tab" => Some(Source::Tab(path.into())),
            "--cin" => Some(Source::Cin(path.into())),
            "--from" => Some(Source::Tab(path.join("liu-uni.tab"))),
            _ => None,
        }
    }

    /// 對應的選項名稱與路徑；官方版不必指定，回傳 None。
    pub fn option(&self) -> Option<(&'static str, &Path)> {
        match self {
            Source::Official => None,
            Source::Tab(path) => Some(("--tab", path)),
            Source::Cin(path) => Some(("--cin", path)),
        }
    }
}

/// 使用者要求的字根表來源
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// 一律跳出視窗選檔
    Pick,
    /// 和上次匯入時相同
    Last,
    Given(Source),
}

/// 會改動系統、需要系統管理員權限的工作。沒有指定字根表時是 None。
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Install(Option<Choice>),
    Import(Option<Choice>),
    Uninstall,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Run(Job),
    Check(Option<Choice>),
    Edit,
    Learned,
    Exclude,
    Forget,
    Set { name: String, value: String },
    Status,
    Help,
}

impl Command {
    /// 沒有加 `--silent` 時以視窗顯示結果
    pub fn has_window(&self) -> bool {
        matches!(self, Command::Run(_) | Command::Edit | Command::Learned | Command::Exclude | Command::Forget)
    }
}

/// 準備好、可以交給系統管理員執行的工作
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// None 表示不匯入字根表
    Install(Option<Source>),
    Import(Source),
    Uninstall,
}

impl Plan {
    pub fn source(&self) -> Option<&Source> {
        match self {
            Plan::Install(source) => source.as_ref(),
            Plan::Import(source) => Some(source),
            Plan::Uninstall => None,
        }
    }

    /// 重新啟動提權的自己時用的命令列，`parse` 會還原成 `Request::Elevated`。
    pub fn command_line(&self, dict: &Path) -> String {
        let name = match self {
            Plan::Install(_) => "install",
            Plan::Import(_) => "import",
            Plan::Uninstall => "uninstall",
        };
        let mut out = vec![name.to_string(), ELEVATED.into(), DICT.into(), dict.to_string_lossy().into_owned()];
        if *self == Plan::Install(None) {
            out.push(NO_TABLES.into());
        }
        if let Some((option, path)) = self.source().and_then(Source::option) {
            out.extend([option.into(), path.to_string_lossy().into_owned()]);
        }
        out.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
    }
}

/// Windows 的檔名不會有引號，只要處理結尾的反斜線：不重複一次的話，會把後面的引號當成文字。
fn quote(arg: &str) -> String {
    let slashes = arg.len() - arg.trim_end_matches('\\').len();
    format!("\"{arg}{}\"", "\\".repeat(slashes))
}

#[derive(Debug, PartialEq)]
pub enum Request {
    User { command: Command, silent: bool },
    /// 由 `Plan::command_line` 重新啟動的
    Elevated(Plan),
}

#[derive(Debug, PartialEq)]
pub struct Cli {
    pub request: Request,
    /// 自訂詞的位置。提權後可能是另一個帳號，所以要由原本的程式告知
    pub dict: Option<PathBuf>,
}

pub fn is_silent(arg: &str) -> bool {
    SILENT.iter().any(|s| arg.eq_ignore_ascii_case(s))
}

pub fn parse(args: &[String]) -> Result<Cli, String> {
    let (mut silent, mut elevated, mut no_tables) = (false, false, false);
    let (mut dict, mut choice) = (None, None);
    let mut words: Vec<&str> = vec![];
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        let mut path = || match rest.next() {
            Some(p) if !p.is_empty() && !p.starts_with("--") && !is_silent(p) => Ok(Path::new(p)),
            _ => Err(format!("{arg} 後面要接路徑")),
        };
        let chosen = match arg {
            _ if is_silent(arg) => {
                silent = true;
                continue;
            }
            ELEVATED => {
                elevated = true;
                continue;
            }
            NO_TABLES => {
                no_tables = true;
                continue;
            }
            DICT => {
                dict = Some(path()?.to_path_buf());
                continue;
            }
            "--help" | "-h" | "/?" => {
                words = vec!["help"];
                choice = None;
                break;
            }
            "--pick" => Choice::Pick,
            "--last" => Choice::Last,
            "--from" | "--tab" | "--cin" => {
                Choice::Given(Source::from_option(arg, path()?).ok_or_else(|| unknown(arg))?)
            }
            _ if arg.starts_with("--") => return Err(unknown(arg)),
            _ => {
                words.push(arg);
                continue;
            }
        };
        if choice.replace(chosen).is_some() {
            return Err("字根表只能指定一種來源".into());
        }
    }

    let command = match words[..] {
        [] | ["install"] => Command::Run(Job::Install(choice.take())), // 直接雙擊等同安裝
        ["import"] => Command::Run(Job::Import(choice.take())),
        ["uninstall"] => Command::Run(Job::Uninstall),
        ["check"] => Command::Check(choice.take()),
        ["edit"] => Command::Edit,
        ["learned"] => Command::Learned,
        ["exclude"] => Command::Exclude,
        ["forget"] => Command::Forget,
        ["set", name, value] => Command::Set { name: name.into(), value: value.into() },
        ["set", ..] => return Err("用法：set <設定> <on|off>，或 set FontSize <12-48>".into()),
        ["status"] => Command::Status,
        ["help"] => Command::Help,
        [
            "install" | "import" | "uninstall" | "check" | "edit" | "learned" | "exclude" | "forget" | "status" | "help",
            extra,
            ..,
        ] => return Err(unknown(extra)),
        [other, ..] => return Err(unknown(other)),
    };
    if choice.is_some() {
        return Err(format!("{} 不能指定字根表", words[0]));
    }
    let request = if elevated {
        Request::Elevated(plan(command, no_tables)?)
    } else if no_tables {
        return Err(unknown(NO_TABLES));
    } else {
        Request::User { command, silent }
    };
    Ok(Cli { request, dict })
}

fn plan(command: Command, no_tables: bool) -> Result<Plan, String> {
    let source = |choice| match choice {
        None => Ok(Source::Official),
        Some(Choice::Given(source)) => Ok(source),
        Some(Choice::Pick | Choice::Last) => Err("提權前就要決定字根表"),
    };
    Ok(match command {
        Command::Run(Job::Install(None)) if no_tables => Plan::Install(None),
        _ if no_tables => return Err(unknown(NO_TABLES)),
        Command::Run(Job::Install(choice)) => Plan::Install(Some(source(choice)?)),
        Command::Run(Job::Import(choice)) => Plan::Import(source(choice)?),
        Command::Run(Job::Uninstall) => Plan::Uninstall,
        _ => return Err(unknown(ELEVATED)),
    })
}

fn unknown(arg: &str) -> String {
    format!("不認得「{arg}」，請用 help 查看用法")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(line: &[&str]) -> Result<Cli, String> {
        parse(&line.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    /// 一般執行時的 (指令, 是否無聲)
    fn user(line: &[&str]) -> (Command, bool) {
        match cli(line).unwrap().request {
            Request::User { command, silent } => (command, silent),
            other => panic!("{other:?}"),
        }
    }

    fn install(choice: Option<Choice>) -> Command {
        Command::Run(Job::Install(choice))
    }

    fn tab(path: &str) -> Source {
        Source::Tab(path.into())
    }

    #[test]
    fn commands() {
        assert_eq!(user(&[]), (install(None), false));
        assert_eq!(user(&["install"]), (install(None), false));
        for flag in ["--silent", "--quiet", "/S", "/s", "/quiet", "/QUIET"] {
            assert_eq!(user(&[flag]), (install(None), true));
            assert_eq!(user(&["uninstall", flag]), (Command::Run(Job::Uninstall), true));
            assert_eq!(user(&[flag, "uninstall"]), (Command::Run(Job::Uninstall), true));
        }
        // 輸入法選單用到的
        assert_eq!(user(&["import", "--last"]).0, Command::Run(Job::Import(Some(Choice::Last))));
        assert_eq!(user(&["import", "--pick"]).0, Command::Run(Job::Import(Some(Choice::Pick))));
        assert_eq!(user(&["edit"]).0, Command::Edit);
        assert_eq!(user(&["learned"]).0, Command::Learned);
        assert_eq!(user(&["exclude"]).0, Command::Exclude);
        assert_eq!(user(&["forget"]).0, Command::Forget);
        let set = Command::Set { name: "FontSize".into(), value: "22".into() };
        assert_eq!(user(&["set", "FontSize", "22"]).0, set);
        for help in ["help", "--help", "-h", "/?"] {
            assert_eq!(user(&[help]).0, Command::Help);
        }
        assert_eq!(user(&["install", "--help"]).0, Command::Help);
    }

    #[test]
    fn only_interactive_commands_open_windows() {
        for name in ["install", "import", "uninstall", "edit", "learned", "exclude", "forget"] {
            assert!(user(&[name]).0.has_window(), "{name}");
        }
        for line in [&["check"][..], &["status"], &["help"], &["set", "FontSize", "22"]] {
            assert!(!user(line).0.has_window(), "{line:?}");
        }
    }

    #[test]
    fn sources() {
        let given = |source| install(Some(Choice::Given(source)));
        assert_eq!(user(&["install", "--silent", "--tab", "a.tab"]), (given(tab("a.tab")), true));
        assert_eq!(user(&["install", "--cin", "a.cin"]).0, given(Source::Cin("a.cin".into())));
        let inside = Source::Tab(Path::new("dir").join("liu-uni.tab"));
        assert_eq!(user(&["install", "--from", "dir"]).0, given(inside));
        assert_eq!(user(&["check"]).0, Command::Check(None));
        assert_eq!(user(&["check", "--tab", "a.tab"]).0, Command::Check(Some(Choice::Given(tab("a.tab")))));
    }

    #[test]
    fn mistakes_are_reported() {
        for line in [
            // 漏寫路徑時不可默默改用官方版
            &["install", "--tab"][..],
            &["install", "--tab", "--silent"],
            &["install", "--tab", "/S"],
            &["install", "--tab", ""],
            &["install", "--cin", "--last"],
            &["check", "--from"],
            // 打錯的不可忽略
            &["install", "--slient"],
            &["install", "liu-uni.tab"],
            &["instal"],
            &["status", "x"],
            &["install", "--tab", "a", "--cin", "b"],
            &["edit", "--tab", "a"],
            &["set", "FontSize"],
            &["set"],
            // 只供內部使用
            &["install", "--no-tables"],
            &["install", "--elevated", "--last"],
            &["import", "--elevated", "--no-tables"],
            &["edit", "--elevated"],
        ] {
            assert!(cli(line).is_err(), "{line:?}");
        }
    }

    /// Windows 拆解命令列的規則，只實作 `quote` 用得到的部分
    fn split(line: &str) -> Vec<String> {
        let (mut out, mut arg, mut quoted, mut slashes) = (vec![], String::new(), false, 0);
        for c in line.chars() {
            match c {
                '\\' => {
                    slashes += 1;
                    continue;
                }
                '"' => {
                    arg.push_str(&"\\".repeat(slashes / 2));
                    if slashes % 2 == 1 { arg.push('"') } else { quoted = !quoted }
                }
                ' ' if !quoted => {
                    arg.push_str(&"\\".repeat(slashes));
                    out.push(std::mem::take(&mut arg));
                }
                c => {
                    arg.push_str(&"\\".repeat(slashes));
                    arg.push(c);
                }
            }
            slashes = 0;
        }
        out.push(arg);
        out
    }

    #[test]
    fn elevated_command_line_round_trips() {
        let dict = Path::new(r"C:\Users\王 小明\AppData\Roaming\Ushiamy\user.txt");
        for plan in [
            Plan::Install(None),
            Plan::Install(Some(Source::Official)),
            Plan::Install(Some(tab(r"\\?\UNC\server\my share\liu-uni.tab"))),
            Plan::Import(Source::Official),
            Plan::Import(Source::Cin(r"D:\字根 表\a.cin".into())),
            Plan::Import(tab(r"D:\")),
            Plan::Uninstall,
        ] {
            let args = split(&plan.command_line(dict));
            assert_eq!(parse(&args), Ok(Cli { request: Request::Elevated(plan), dict: Some(dict.into()) }));
        }
    }
}
