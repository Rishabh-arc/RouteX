use routex_types::apppath::{Rules, app_key, normalize, same_app_path};
use routex_types::same_app_path as reexported_same_app_path;

#[test]
fn windows_paths_match_go_golden_values() {
    let cases = [
        (
            r"C:\Users\Ayoub\AppData\Local\Discord\app-1.0.9164\Discord.exe",
            r"c:\users\ayoub\appdata\local\discord\app-*\discord.exe",
        ),
        (
            r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe",
            r"c:\program files\windowsapps\microsoft.windowsterminal_*_x64__8wekyb3d8bbwe\windowsterminal.exe",
        ),
        (
            r"C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\devenv.exe",
            r"c:\program files\microsoft visual studio\2022\community\common7\ide\devenv.exe",
        ),
        (r"C:\Tools\v1.2\tool.exe", r"c:\tools\v*\tool.exe"),
        (r"C:\Tools\app-1\tool.exe", r"c:\tools\app-1\tool.exe"),
        (r"C:\Tools\1.2-beta\tool.exe", r"c:\tools\1.2-beta\tool.exe"),
        (r"C:\Tools\1.2", r"c:\tools\1.2"),
        (r"C:\a (x86)\b+c.exe", r"c:\a (x86)\b+c.exe"),
    ];
    for (input, expected) in cases {
        assert_eq!(app_key(input), expected, "input {input}");
    }
}

#[test]
fn non_ascii_paths_fold_case_and_keep_version_folders() {
    assert_eq!(
        app_key(r"C:\Users\Ähmed\AppData\Local\Discord\app-1.0.9164\Discord.exe"),
        r"c:\users\ähmed\appdata\local\discord\app-*\discord.exe"
    );
}

#[test]
fn long_paths_over_260_characters_are_not_truncated() {
    let folder = "VeryLongFolderName\\".repeat(20);
    let input = format!(r"C:\Users\Ayoub\{folder}Discord\app-1.0.9164\Discord.exe");
    assert!(input.len() > 260);
    let expected = format!(
        r"c:\users\ayoub\{}discord\app-*\discord.exe",
        "verylongfoldername\\".repeat(20)
    );
    assert_eq!(app_key(&input), expected);
    assert!(normalize(&input, Rules::Windows).len() > 260);
}

#[test]
fn same_app_path_is_case_insensitive_and_normalizes_versions() {
    let lower = r"C:\Users\Ayoub\AppData\Local\Discord\app-1.0.9164\Discord.exe";
    let upper = r"C:\USERS\AYOUB\APPDATA\LOCAL\DISCORD\APP-1.0.9165\DISCORD.EXE";
    assert!(same_app_path(lower, upper));
    assert!(reexported_same_app_path(lower, upper));
    assert!(!same_app_path(
        lower,
        r"D:\Users\Ayoub\AppData\Local\Discord\app-1.0.9164\Discord.exe"
    ));
    assert!(!same_app_path(
        lower,
        r"C:\Users\Ayoub\AppData\Local\Discord\app-1.0.9164\Update.exe"
    ));
}

#[test]
fn same_app_path_treats_case_only_difference_as_equal() {
    assert!(same_app_path(r"C:\Tools\Tool.exe", r"c:\tools\tool.exe"));
}

#[test]
fn linux_paths_are_case_sensitive() {
    assert_eq!(
        normalize("/opt/Example/1.2.3/App", Rules::Linux),
        "/opt/Example/*/App"
    );
    assert_ne!(
        normalize("/opt/Example/App", Rules::Linux),
        normalize("/opt/example/app", Rules::Linux)
    );
    assert_eq!(
        normalize("/opt/App/1.2.3/App", Rules::Linux),
        "/opt/App/*/App"
    );
}
