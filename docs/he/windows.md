# מה Windows צריכה

> תרגום לעיון. המקור הוא [windows.md](../windows.md) באנגלית; אם יש הבדל, המקור קובע.

התוכנית והסדר שלה, והשלבים המשותפים עם Linux, נמצאים ב-[systems.md](systems.md).
זו הטבלה של Windows. **שום דבר כאן לא נבנה**; שורות שמסומנות *check* הן הנחות שיש לאמת
קודם על מכונת Windows, ו-*seen* פירושו שנבדק בעין על מכונה וירטואלית Windows 11 ARM64.

הלוגיקה של git, כללי הסיווג, הדף, פרוטוקול ה-MCP, קובץ הסריקה והלוג עוברים כמו שהם.
מה שלא עובר הוא כל מה ששואל את מערכת ההפעלה משהו.

## זו שמכריעה את הבטיחות: מי עובד בתוך תיקייה

ב-macOS, `lsof -d cwd` מציג את תיקיית העבודה של כל תהליך, וכשהוא לא יכול לרוץ, שום דבר
לא ניתן להסרה. ל-Windows אין פקודה כזו ואין API מתועד לתיקיית העבודה של תהליך אחר.

| אפשרות | טוב | רע |
|---|---|---|
| לקרוא אותה מהזיכרון של כל תהליך (`NtQueryInformationProcess`, ואז `ReadProcessMemory`) | אותה תשובה כמו `lsof`, עם שם התהליך | מבנה לא מתועד; לא יכול לקרוא תהליכים מורמים (elevated) |
| לשאול את Windows על התיקייה: לפתוח או לשנות את שמה בצורה שנכשלת כל עוד מישהו מחזיק משהו בתוכה | תופס כל מחזיק, גם מורמים, וגם קבצים פתוחים | אומר *שהיא* מוחזקת, לא על ידי מי; בדיקה בשינוי שם נוגעת בתיקייה של המשתמש |
| Restart Manager (`RmGetList`) | מתועד; נוקב בשמות התהליכים | עובד על קבצים, לא על תיקיות או תיקיות עבודה |

הצעה: הראשונה לסריקה (היא נוקבת בשם התהליך), השנייה כבדיקה החוזרת ממש לפני ההסרה.
תהליך שאי אפשר לקרוא חייב להיות מדווח, והכלל נשאר: אם הבדיקה לא יכולה לרוץ, שום דבר
לא ניתן להסרה.

זה חשוב יותר מאשר ב-macOS: Windows מסרבת למחוק קובץ פתוח, ולכן `git worktree remove`
על תיקייה שבשימוש יכול לעצור באמצע, כשחלק ממנה כבר נמחק.

## קריאות מערכת ופקודות בליבה

| היום | איפה | ב-Windows |
|---|---|---|
| `MetadataExt::blocks()` × 512, גודל מוקצה | `size.rs` | `GetCompressedFileSizeW`, או `FileStandardInfo.AllocationSize` מ-handle פתוח. איטי יותר: פתיחה אחת לכל קובץ |
| `dev()`, `ino()`, `nlink()`: כרך אחד, hard links פעם אחת | `size.rs` | `GetFileInformationByHandle`: המספר הסידורי של הכרך, אינדקס הקובץ, מספר הקישורים |
| לא עוקבים אחרי קישורים סימבוליים | `size.rs`, `saved.rs`, `discover.rs` | אותו דבר, וגם **junctions**: pnpm משתמש בהם ב-`node_modules`. אף פעם לא נכנסים לשום דבר עם reparse point (*check* מה `is_symlink` של Rust אומר על junctions; גם placeholders של OneDrive הם reparse points) |
| `std::os::unix::fs::symlink`, העתקת קישור | `saved.rs` | `symlink_file` / `symlink_dir`, שצריכים Developer Mode או הרשאות מנהל. אם אי אפשר להעתיק קישור, ה-worktree נשמר, לפי הכלל הקיים |
| `statfs`, מקום פנוי | `util.rs` | `GetDiskFreeSpaceExW` |
| `kill(pid, 0)`, האם הוא חי | `util.rs` | `OpenProcess` ו-`GetExitCodeProcess`; "access denied" פירושו חי |
| `ps -axww`, שורות פקודה מלאות (אמולטורים שרצים) | `util.rs` | WMI `Win32_Process.CommandLine`, או אותה קריאת זיכרון כמו למעלה |
| `lsof` | `hosts.rs` | ראו למעלה |
| `sqlite3`, ה-threads של Codex | `hosts.rs` | נענה לכל מערכת: SQLite מקושר פנימה (`sqlite.rs`) |
| `plutil`, הפרויקט של DerivedData | `caches.rs` | לא נחוץ: אין Xcode |
| `xcrun simctl` | `items.rs`, `config.rs` | לא נחוץ: כבר כבוי מחוץ ל-macOS. הדף צריך לומר "לא במערכת הזו", לא "לא הצלחתי לקרוא" |
| העברה אל `~/.Trash` עם `rename` | `items.rs`, `restore.rs` | סל המיחזור, דרך `IFileOperation` עם `FOFX_RECYCLEONDELETE`. הוא **מוחק לצמיתות** מה שגדול מדי בשביל הסל, או כשהסל כבוי, אלא אם אומרים לו להיכשל: חייבים לומר לו להיכשל. החזרה צריכה את הזהות של הפריט בסל, ולכן הלוג צריך לשמור אותה ולא נתיב |
| `File::try_lock`, הנעילה | `state.rs` | עובד כמו שהוא |
| `rename` מעל `last-scan.json` | `state.rs` | עובד, אבל נכשל כל עוד תהליך אחר מחזיק את הקובץ פתוח: לנסות שוב |
| `LC_ALL=C git …` | `git.rs` | עובד עם Git for Windows. כל תהליך בן צריך `CREATE_NO_WINDOW`, אחרת האפליקציה מהבהבת חלון קונסול בכל קריאה |

## נתיבים

| היום | ב-Windows |
|---|---|
| `HOME` | `USERPROFILE`. בלעדיו `home()` הוא `/`: זה חייב להפוך לשגיאה, לא לברירת מחדל |
| מצב ב-`~/Library/Application Support/sparekit` | `%LOCALAPPDATA%\sparekit` |
| Claude desktop, `~/Library/Application Support/Claude` | `%APPDATA%\Claude` (*check*: התקנה בסגנון Store שומרת אותו תחת `%LOCALAPPDATA%\Packages\…`) |
| `~/.claude/sessions`, `~/.codex`, `~/.cursor/worktrees` | אותו דבר תחת `%USERPROFILE%` (*check*) |
| Android SDK, `~/Library/Android/sdk` | `%LOCALAPPDATA%\Android\Sdk`; אמולטורים ב-`%USERPROFILE%\.android\avd` כמו היום |
| `~/Library/Caches/…` לכל כלי חבילות | npm `%LOCALAPPDATA%\npm-cache`, pip `%LOCALAPPDATA%\pip\Cache`, uv `%LOCALAPPDATA%\uv\cache`, Yarn `%LOCALAPPDATA%\Yarn\Cache`, pnpm `%LOCALAPPDATA%\pnpm\store`; Go, Gradle ו-Cargo תחת `%USERPROFILE%`; NuGet (`%USERPROFILE%\.nuget\packages`) חדש; Homebrew ו-CocoaPods יורדים (*check* כל אחד) |
| מכונות וירטואליות: Colima, Lima, Docker, OrbStack, Podman | דיסקים של WSL 2 (`ext4.vhdx`, אחד לכל הפצה), ביניהם של Docker Desktop ושל Podman. מוצג בלבד, כמו היום |
| תיקיות ברירת המחדל `~/Developer`, `~/Projects`, `~/code`, `~/src` | להוסיף את `%USERPROFILE%\source\repos`, ברירת המחדל של Visual Studio |
| `"/.claude/worktrees/"` שמחפשים כטקסט | `discover.rs`: להשוות רכיבי נתיב, לא טקסט |
| השוואת נתיבים עם `starts_with` | `canonicalize` נותן `\\?\C:\…`, git מדפיס `C:/…`, ואותיות גדולות וקטנות לא משנות. כל נתיב צריך להיות מובא לצורה אחת לפני שמשווים אותו. **התאמה שהוחמצה כאן פירושה ש-worktree שבשימוש נראה פנוי**, ולכן זה צריך בדיקות משלו |
| מגבלת 260 התווים | `node_modules` עובר אותה. להשתמש בנתיבי `\\?\`, וב-`core.longpaths` עבור git |

## הממשקים

| היום | איפה | ב-Windows |
|---|---|---|
| דיאלוג `osascript`, כשהלקוח לא יכול לשאול | `sparekit-mcp` | `TaskDialogIndirect`, עם Cancel ככפתור ברירת המחדל וסגירה שפירושה לא. היום הוא מסרב שם, וזה נכון עד שזה קיים |
| `open <url>` | `sparekit` | `ShellExecuteW` |
| הרחבת `~/` | `sparekit-mcp` | `USERPROFILE`, וגם `~\` |
| פריט בשורת התפריטים עם סך הכול ככותרת | האפליקציה | אזור ההודעות מציג אייקון בלבד: סך הכול נכנס ל-tooltip ולתפריט |
| חבילת אפליקציה עם השרתים בפנים | האפליקציה | המתקין של Tauri (NSIS) עם שני קובצי ה-`.exe`. סוכנים מחזיקים את `sparekit-mcp.exe` רץ, ואי אפשר להחליף `.exe` שרץ, ולכן עדכון צריך להתמודד עם זה |
| Developer ID ו-notarization | האפליקציה | תעודת חתימת קוד, אחרת SmartScreen מזהיר |
| טקסטים שאומרים Trash, Finder, Xcode | `page.html`, `items.rs` | ניסוח לפי מערכת, משדה בסריקה |

## בדיקות

הבדיקות משתמשות ב-`sleep`, `touch`, `/bin/sh` ובהרשאות קבצים של Unix כדי לבנות את המקרים
שלהן. כל אחד צריך צורת Windows, וחבילת הבדיקות צריכה לרוץ על מכונת Windows: בריפו
הציבורי הזה, ה-runners של Windows ב-GitHub חינמיים.

## מה הקומפיילר מציג

`cargo check -p sparekit-core --target aarch64-pc-windows-msvc` נכשל על אלה, ורק על
אלה: התשובות שיש ל-`platform` עבור macOS ואין עבור Windows.

| תשובה | ב-Windows |
|---|---|
| `meta` | `GetFileInformationByHandle`: המספר הסידורי של הכרך, אינדקס הקובץ, מספר הקישורים; בייטים מוקצים מ-`GetCompressedFileSizeW`. `owner` ו-`others_write` הופכים לשאלה אחת, "האם זה קובץ של המנהלים, שאף אחד אחר לא רשאי לכתוב בו", שנענית מהבעלים ומרשימת הגישה |
| `list_in_full` | `FindFirstFileExW` עם `FindExInfoBasic` נותן שמות, גדלים וזמנים במעבר אחד; אינדקס הקובץ והקישורים עדיין צריכים handle לכל אחד, ולכן: אין בהתחלה |
| `private_bytes` | אין: NTFS לא משתף בלוקים בין קבצים. clones של ReFS (Dev Drive) כן משתפים (*check*) |
| `disk_bytes` | `GetDiskFreeSpaceExW` |
| `processes`, `open_files` | ראו "מי עובד בתוך תיקייה" למעלה; הרשימה עצמה מ-`CreateToolhelp32Snapshot` |
| `sockets` | `GetExtendedTcpTable` |
| `services` | תהליך שמנהל השירותים הפעיל: `EnumServicesStatusExW` נותן את ה-pids שלהם |
| `pid_alive` | `OpenProcess` ו-`GetExitCodeProcess`; "access denied" פירושו חי |
| `ask_to_end` | אין: ראו את ההחלטה ב-[systems.md](systems.md) |
| `memory(pid)` | `GetProcessMemoryInfo`: working set, ו-private bytes פחות אותו |
| `memory_now` | `GlobalMemoryStatusEx` ו-`GetPerformanceInfo` |
| `uid`, `ADMIN` | ה-SID של המשתמש, ושל קבוצת Administrators |
| `computer` | `MachineGuid` ב-registry |
| `os_version` | `RtlGetVersion` |
| `symlink` | `symlink_file` / `symlink_dir`; Developer Mode כבוי כברירת מחדל (*seen*), ואז זה נכשל: ה-worktree נשמר |
| `private`, `only_mine` | אין מה לעשות כשתיקיית המצב נמצאת תחת `%LOCALAPPDATA%`, שרק המשתמש קורא (*check*) |
| `path_of` | כתובת `file:///C:/…`, ב-UTF-8 |
| `state_dir` | `%LOCALAPPDATA%\sparekit` |
| `plist`, `local_snapshots` | לא נשאלים |
| `alert`, `show` | `TaskDialogIndirect`; `explorer` |

## מה נראה על מכונת הבדיקה

- נתיבים ארוכים כבויים (`LongPathsEnabled` הוא 0): נתיבי `\\?\` נחוצים מההתחלה.
- אין כלי build של C++: היעד של Rust ל-Windows צריך את Build Tools של Visual Studio
  כדי לקשר. בדיקה שהקוד מתקמפל עובדת מ-Mac, עם היעד מוסף; הרצת הבדיקות לא.
- `winget` קיים; `sqlite3` ו-Git לא.
- התיקייה של Claude Code היא `%USERPROFILE%\.claude`, כמו ב-macOS.

## סדר

שלב 1 של הגרסה הראשונה של הדף הזה, מודול `platform` אחד, בוצע. השאר:

1. השלבים המשותפים S1 עד S3 ב-[systems.md](systems.md): בוצעו ב-macOS.
2. נתיבים לצורה אחת: `one_form` ו-`inside` עבור Windows, עם בדיקות על Windows.
3. מי עובד בתוך תיקייה, עם בדיקות. **עד שזה עובר, `remove` מסרב ב-Windows**
   ורק `scan` משוחרר.
4. התשובות בטבלה למעלה.
5. קודם worktrees של סוכנים, אחר כך תיקיות build וסל המיחזור, אחר כך Android, caches
   ודיסקים של WSL.
6. המתקין של האפליקציה והאייקון שלה באזור ההודעות.

WSL היא שאלה נפרדת: סוכנים שרצים בתוכה שומרים את ה-worktrees שלהם בדיסק של Linux, שבו
רץ ה-build של הליבה ל-Linux ([linux.md](linux.md)).
