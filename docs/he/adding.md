# הוספה, הוצאה, תחזוקה ובדיקה של מודול

> תרגום לעיון. המקור הוא [adding.md](../adding.md) באנגלית; אם יש הבדל, המקור קובע.

מודול הוא סוג, ספק, בדיקה או מחזיק; מערכת חדשה היא פלטפורמה, חלק מהליבה שמוסיפים באותה
דרך. לכל אחד: איך מוסיפים אותו, מוציאים אותו, שומרים שיעבוד, בודקים אותו ומתעדים אותו, עם
דוגמה קצרה ושלמה. הדף הזה הולך לפי
[model.md](model.md#9-מודולים-הוספה-הוצאה-תחזוקה-בדיקה). איך החלקים משתלבים נמצא
ב-[architecture.md](architecture.md); כל שדה, ב-[providers.md](providers.md); כללי
הבטיחות, ב-[design.md](design.md#כללי-בטיחות--כל-מודול-שומר-עליהם).

הדוגמאות הן המחשות בפורמטים של המודל, לא קוד שקיים. איפה שהקוד עוד לא תואם אותן רשום
ב-[gaps.md](gaps.md).

## מה מהם צריך

| רוצים ש-sparekit… | מוסיפים |
|---|---|
| ימצא משפחה חדשה של משאבים ממקור שספק כבר קורא | **סוג** באותו ספק |
| ימצא משאבים שרק מקור חדש אומר שהם קיימים | **ספק**, עם הסוגים שלו |
| ישמור משאב מסיבה שאף בדיקה עוד לא מסתכלת עליה | **בדיקה** |
| יזהה את התהליכים של תוכנה, או יקרא את הרשומות שלה | **מחזיק** |
| ישמור תיקייה בזמן שהכלי שלכם עובד בה, בלי קוד ב-sparekit | **הצהרה (claim)**: קובץ, ראו [providers.md](providers.md#הצהרה-claim) |
| ירוץ על מערכת שהוא עוד לא רץ עליה | **פלטפורמה**: [למטה](#פלטפורמה) |

**הוספה שומרת יותר; הורדה צריכה את הבעלים** ([model.md](model.md#8-כללים)). הוספת בדיקה,
מחזיק או סוג שרק מציג לא צריכה אישור של אף אחד. הסרה או החלשה של בדיקה, או מתן אפשרות לסוג
לפעול, צריכות את אישור הבעלים. אף אחד מהם לא מחליט ולא פועל: הליבה עושה זאת.

## סוג

**הוספה:** שורה בספק של המקור שלו: הפעולה שלו, הבדיקות שהוא בוחר, המילים שלו. סוג חדש רק
מציג עד אישור הבעלים.

הדוגמה: התיקיות של ה-daemon של Gradle, `~/.gradle/daemon/<version>`. הן יושבות ליד
ההפצות של Gradle שספק המטמונים כבר מוצא, ולכן זה סוג חדש שם, לא ספק חדש. ב-`caches.rs`:

```rust
Kind {
    id: "gradle-daemon",
    name: "Gradle daemon folder",
    action: Action::Show,                 // רק מציג, עד אישור הבעלים
    checks: &[
        Check::Recent { days: Rule::ToolDays, paths: &["."] },
        Check::ProcessInside,             // daemon שרץ מתוכה
    ],
    loses: "gradle_daemon",               // היומנים והרישום של ה-daemon לגרסה הזו
    comes_back: "cb_gradle_daemon",       // ה-build הבא בגרסה הזו יוצר אותה שוב
}
```

ב-`discover` של הספק: משאב אחד לכל תיקייה מתחת ל-`daemon/`, שהמפתח שלו הוא הנתיב שלה והשם
שלו הוא הגרסה שלה, עם מקור לתיקייה שהוא קרא. ה-`find` שלו כבר מוצא תיקייה שוב לפי הנתיב
שלה. התיקייה באה מ-`Config`, כך שבדיקות מכוונות אותה לתיקייה זמנית.

**מילים בעשר שפות:** בכל `crates/sparekit-core/src/lang/*.json` (ar, de, en, es, fr, he,
ja, pt, ru, zh): `kind_gradle-daemon` (אחד), `kinds_gradle-daemon` (הקבוצה),
`f_gradle_daemon`, `f_cb_gradle_daemon`, ו-`s_` למקור חדש. הבדיקות ב-`contract.rs` נוקבות
בכל אחת שחסרה, בכל שפה.

**לתת לו לפעול:** שורה אחת, מ-`action: Action::Show` ל-`Action::Trash` (או `Vendor`,
`Stop`), באישור הבעלים. בבחינה הזו נשפט אם הבדיקות שלו מספיקות: שימוש אחרון מעל הכול.
הבדיקות שלו מראות שכל אחת מהן שומרת על המשאבים שלו.

**הוצאה:** המשתמש מכבה אותו במתג שלו בדף, או במזהה שלו ב-`skip_kinds`
([providers.md](providers.md#כיבוי-של-סוג-skip_kinds)). בקוד, מוחקים את השורה שלו;
הבדיקות אומרות מה עוד נוקב בו. המזהה שלו עובר לרשימת המזהים שפרשו של הליבה, שהגדרות רשאיות
עדיין לנקוב בהם בלי שגיאה: הגדרה שכיבתה אותו נשארת תקפה.

**תחזוקה:** המילים שלו קיימות בכל עשר השפות, וכל בדיקה שהוא בוחר קיימת. הבדיקות של הליבה
נכשלות על כל אחד מהשניים.

**בדיקה:** בבדיקות של הספק שלו, בתיקייה זמנית שהן יצרו: תיקיית daemon נמצאת, ואחת שנעשה בה
שימוש היום נשמרת. מוסיפים תיקיית daemon למכונה המדומה ב-`tests/providers.rs`, ואת
`gradle-daemon` לסוגים שחייבים להימצא שם.

## ספק

**הוספה:** רק למקור חדש: הסוגים שלו, המילים שלו, `discover` ו-`find`. סוג שנמצא ממקור
שספק כבר קורא הוא סוג חדש שם, לא ספק חדש.

הדוגמה: הסביבות של conda. רק הרשימה של conda עצמו, `~/.conda/environments.txt`, אומרת איפה
הן, ואף ספק לא קורא אותה. `crates/sparekit-core/src/conda.rs`:

```rust
//! הסביבות של conda, מהרשימה של conda עצמו. הוא מוצא; הוא לא מחליט ולא פועל על כלום.

pub const PROVIDER: Provider = Provider {
    id: "conda",
    kinds: &[Kind {
        id: "conda-env",
        name: "conda environment",
        action: Action::Show,
        checks: &[
            Check::Recent { days: Rule::ToolDays, paths: &["conda-meta"] },
            Check::ProcessInside,
        ],
        loses: "conda_env",
        comes_back: "cb_conda_env",
    }],
    words: &[
        ("conda_env", "the packages installed in this environment"),
        ("cb_conda_env", "`conda env create` from its environment file, if you kept one (a download)"),
    ],
    needs: &[],
    discover,
    // הרשימה של conda אומרת אילו סביבות יש: אחת שכבר לא בה איננה, גם
    // כשהתיקייה שלה עדיין שם.
    find: |look, old| listed(look).ok()?.iter().any(|l| l == &old.key).then(|| one(Path::new(&old.key)))?,
};

fn discover(look: &mut Look) -> Found {
    let lines = match listed(look) {
        Ok(l) => l,
        Err(e) => {
            // לא שם: לא משתמשים כאן ב-conda. שם ואי אפשר לקרוא: נאמר, ושום דבר לא נמצא.
            let state = if e.kind() == std::io::ErrorKind::NotFound { "not on this machine" } else { "couldn't be read" };
            look.sources.push(Source::new("conda", "conda-env", "s_conda", &[], format!("conda's list: {state}")));
            return vec![];
        }
    };
    look.sources.push(Source::new("conda", "conda-env", "s_conda", &[], "conda's list: read".into()));
    lines.iter().filter_map(|l| one(Path::new(l))).map(|r| { let d = r.path.clone(); (r, d) }).collect()
}

/// רשימת הסביבות של conda עצמו, נתיב אחד בכל שורה.
fn listed(look: &Look) -> std::io::Result<Vec<String>> {
    let text = std::fs::read_to_string(&look.cfg.conda_list)?;
    Ok(text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// סביבה אחת כפי שהיא עכשיו, לפי המפתח שלה; None כשהיא איננה.
fn one(dir: &Path) -> Option<Resource> {
    // `conda-meta` אומר שזו סביבה; הזהות היא התיקייה של הסביבה עצמה.
    std::fs::metadata(dir.join("conda-meta")).ok()?;
    let m = crate::platform::meta(&std::fs::symlink_metadata(dir).ok()?);
    let key = dir.to_string_lossy().into_owned();
    Some(Resource {
        id: id_for(Path::new(&format!("conda-env:{key}"))),
        kind: "conda-env".into(),
        name: dir.file_name()?.to_string_lossy().into_owned(),
        // התיקייה עצמה (ה-device וה-inode שלה, מהפלטפורמה) ומתי היא השתנתה
        // לאחרונה: תיקייה שנוצרה מחדש באותו נתיב היא משאב אחר.
        fingerprint: format!("{}:{}|{:?}", m.dev, m.ino, m.modified),
        path: Some(dir.to_path_buf()),
        method: Method::None,          // לסוג שרק מציג אין שיטה
        key,
        ..Default::default()
    })
}
```

רושמים אותו: `mod conda;` ב-`lib.rs`, ושורה ב-`provider::ALL` ב-`provider.rs`. הסדר חשוב רק
לספק שצריך ספק אחר (`needs`). `conda_list` הוא שדה חדש ב-`Config`, כך שבדיקות מכוונות אותו
לתיקייה זמנית. מילים כמו לסוג: `kind_conda-env`, `kinds_conda-env`, `f_conda_env`,
`f_cb_conda_env` ו-`s_conda` בעשר השפות.

**הוצאה:** מוחקים את הקובץ שלו, את השורה שלו ב-`provider::ALL` ואת הסוגים שלו.

**תחזוקה:** מקור שמשתנה לא מוצא כלום עד שמתקנים את הספק, והסריקה אומרת שאי אפשר היה לקרוא
את המקור. הוא אף פעם לא מנחש.

**בדיקה:** קבצים אמיתיים בתיקייה זמנית: רשימה ושתי סביבות נמצאות; רשימה חסרה לא מוצאת כלום
ואומרת זאת; `find` נותן None לסביבה שאיננה. אף פעם לא worktree אמיתי. מוסיפים סביבה ואת
הרשימה שלה למכונה המדומה ב-`tests/providers.rs`.

## בדיקה

**הוספה:** חופשי, כי היא רק שומרת יותר. היא נכתבת פעם אחת, איפה שהרבה סוגים צריכים אותה.

הדוגמה: מאגר git משלה בתוך תיקייה (עבודה של פרויקט אחר). גם תיקיות build וגם תיקיות build
של worktrees צריכות אותה.

```rust
pub const REPO_INSIDE: CheckDecl = CheckDecl {
    id: "repo_inside",
    applies: Applies::Chosen,                    // הסוגים שרושמים את Check::RepoInside
    finds: &[("nested_repo", Type::Value)],      // כל החזקה שהיא יכולה למצוא
    look,
};

/// `.git` בכל מקום מתחת לתיקייה של המשאב: עבודה של פרויקט אחר.
fn look(r: &Resource, _: &Params, _: &Facts) -> Looked {
    // הכלל שלה: למשאב בלי מקום בדיסק אין תיקייה שיכולה להכיל מאגר.
    let Some(dir) = &r.path else { return Looked::NotApplicable };
    match has_git_inside(dir) {
        Ok(true) => Looked::Found(&["nested_repo"]),
        Ok(false) => Looked::Found(&[]),
        // תיקייה שאי אפשר לקרוא את כולה אולי מכילה אחד: אף פעם לא "לא נמצא".
        Err(_) => Looked::CouldntLook,
    }
}
```

- **רושמים אותה** ברשימת הבדיקות, כמו שספק רשום ב-`provider::ALL`.
- **המילים שלה:** `f_nested_repo` בעשר השפות, ו-`ev_q_` עם המזהה שלה.
- **הסוגים שצריכים אותה** מוסיפים את `Check::RepoInside` ל-`checks` שלהם. הבדיקות שלהם
  נשארות מה שהיו, או גדלות.

בדיקה שרק סוג אחד צריך יכולה לשבת עם הספק שלו; היא עדיין בדיקה, והליבה שואלת אותה כמו כל
בדיקה אחרת. כשסוג שני צריך אותה, היא יוצאת משם ונכתבת פעם אחת. בדיקה שחלה על כל משאב
מתווספת באותה דרך, ואף סוג לא יכול לסרב לה.

**הוצאה:** רק באישור הבעלים. הסרה או החלשה של בדיקה נותנות ליותר ללכת, בכל סוג שבחר בה.

**תחזוקה:** כל כישלון אומר "לא הצלחתי להסתכל". גם בדיקה שלא נשאלה, שנקטעה או שכבויה היא
לא ידוע.

**בדיקה:** פעם אחת, לידה: היא מוצאת את ההחזקה (תיקייה עם `.git` בתוכה), לא מוצאת אף אחת
איפה שאין, וכישלון (תיקייה שאי אפשר לקרוא) הוא לא ידוע.

## מחזיק

**הוספה:** קובץ אחד לתוכנה, ב-`crates/sparekit-core/src/holders/`, ושורה ב-`holders::ALL`
(`holders/mod.rs`).

תוכנה ש-sparekit מכיר רק לפי התהליכים שלה היא כמה שורות, ב-`holders/others.rs`:

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent", name: "My Agent",
    programs: &["myagent"], packages: &["@example/myagent"],
    ..Holder::NONE
};
```

מה שהיא מחזיקה נמצא אז על ידי בדיקות שקוראות את המערכת. תוכנה ששומרת רשומות אומרת איפה,
ואיך לקרוא אותן. הדוגמה: My Agent שומר קובץ אחד לכל שיחה ב-`~/.myagent/threads/`, עם
התיקייה שהוא עובד בה.

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent", name: "My Agent",
    programs: &["myagent"], packages: &["@example/myagent"],
    makes: Makes {
        worktrees: Some(".myagent/worktrees"),
        scratch: None,
        data: &[("My Agent", ".myagent/threads", "chats")],
    },
    records: &[Records { place: ".myagent/threads", read: read_threads }],
    child: None,
    ..Holder::NONE
};

/// שיחה אחת לכל קובץ: `{ "cwd": "/abs/path", "archived": false }`.
/// מצבים בלבד: מה ששיחה פתוחה מחזיקה נאמר על ידי הבדיקה, לא כאן.
fn read_threads(dir: &Path, running: bool) -> Read<Vec<State>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        // לא שם, ואף אחד לא רץ: היא לא רצה על המכונה הזו.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !running => return Read::Absent,
        // לא שם בזמן שאחד רץ: אולי היא שומרת אותן במקום אחר.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Unreadable { place: dir.into(), how: "elsewhere" },
        // שם ואי אפשר לפתוח.
        Err(_) => return Read::Unreadable { place: dir.into(), how: "closed" },
    };
    let mut states = Vec::new();
    for e in rd {
        // רשומה שאי אפשר למנות יכולה להיות כל סשן: הרשומות לא נקראו.
        let Ok(e) = e else { return Read::Unreadable { place: dir.into(), how: "closed" } };
        if !e.path().extension().is_some_and(|x| x == "json") {
            continue;
        }
        let v: Option<serde_json::Value> = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
        // קובץ אחד שאי אפשר לקרוא יכול לנקוב בכל תיקייה: הרשומות לא נקראו.
        // הוא חייב לנקוב בנתיב מלא: נתיב ריק או יחסי לא נוקב באף תיקייה.
        let Some(cwd) = v.as_ref().and_then(|v| v["cwd"].as_str()).filter(|c| Path::new(c).is_absolute()) else {
            return Read::Unreadable { place: e.path(), how: "broken" };
        };
        // ערך ריק או לא מוכר לא אומר שהיא בארכיון.
        if v.as_ref().and_then(|v| v["archived"].as_bool()) == Some(true) {
            continue;
        }
        states.push(State::Conversation { works_in: canon(Path::new(cwd)) });
    }
    Read::Read(states)
}
```

מחזיק לא מוצא אף החזקה, לא מחליט כלום ולא בוחר משאבים
([model.md](model.md#12-דוגמה-מחזיק)). הוא לא צריך מילים: הטקסטים לוקחים את ה-`name`
שלו.

**הוצאה:** מוחקים את הקובץ שלו ואת השורה שלו, באישור הבעלים: מה שרק הרשומות שלו החזיקו
עלול עכשיו להיות מוצע. מריצים את אותה סביבת בדיקה לפני ואחרי, ומשווים מה מוצע; כל משאב
שמוצע אחרי ולא לפני נזכר בשמו בשינוי.

**תחזוקה:** פורמט רשומות שהשתנה נקרא כלא ידוע (`broken` או `version`) עד שהמחזיק מתעדכן,
אף פעם לא כרשימה ריקה.

**בדיקה:** רשומות לדוגמה בתיקייה זמנית, לכל אחד מאלה: נקראות (שיחה פתוחה מדווחת, שיחה
בארכיון לא), שבורות, חסרות, ובמקום אחר (לא שם בזמן שהתוכנה רצה). כל מחזיק עם רשומות עובר את
`a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable`: מוסיפים אותו שם.

## פלטפורמה

**הוספה:** קובץ אחד ב-`platform/` שנותן כל עובדה ואומר, לכל שיטה, אם הוא יכול לבצע אותה
שם; הקומפיילר מונה את מה שהוא עוד לא ענה עליו ([providers.md](providers.md#הפלטפורמה)).
אחר כך המערכת נפתחת בסדר הקבוע של [systems.md](systems.md#פתיחת-מערכת-שלב-אחרי-שלב),
כל שלב על מכונה אמיתית, וכל סוג רק מציג שם עד אישור הבעלים.

**הוצאה:** הסוגים שלה חוזרים להיות מוצגים בלבד שם.

**תחזוקה:** עובדה שנכשלת היא לא ידוע; שיטה שהיא לא יכולה לבצע היא "לבדיקה".

**בדיקה:** המקרים המשותפים של [model.md](model.md#13-מקרים-שהמודל-חייב-לעמוד-בהם) על אותה
מערכת, בקונטיינר ובמכונה אמיתית, ובדיקות משלה.

## תיעוד של מודול

כל מודול אומר מה הוא בצורה קבועה אחת, **בקוד שלו, ליד ההצהרה שלו**. לאף מודול אין דף משלו
ב-`docs/`: דף שנפרד מהקוד מפגר אחריו.

**מתעדים את מה שההצהרה לא יכולה לומר; עובדה אחת אף פעם לא נשמרת בשני מקומות.** המזהה של
סוג, הפעולה שלו, הבדיקות שלו, והמילים למה שהוא מאבד ולאיך שזה חוזר נמצאים בהצהרה שלו, והדף
מציג אותם; הסוגים של ספק נמצאים ב-`kinds` שלו. ההערה אומרת את השאר, תחת אותן כותרות לכל
מודול מאותו סוג. כותרת שאין לה מה לומר אומרת "none". כל הערה מסתיימת ב-**Tested by**: הקובץ
והשם של כל בדיקה, ובדיקת התיעוד נכשלת כשבדיקה שנזכרת בשמה לא קיימת.

**איפה ההערה נכתבת**, כך שהקומפיילר שומר עליה:

| המודול הוא | ההערה |
|---|---|
| קובץ משלו (ספק, פלטפורמה) | `//!` בראש הקובץ |
| פריט עם שם (פונקציה, const, בדיקה, מחזיק: כמה חולקים קובץ) | `///` מעליו |
| שורה ברשימה (סוג ב-`kinds` של הספק שלו) | `//` מעל השורה: `///` שם הוא אזהרה (`unused_doc_comments`) ולא מגיע לשום תיעוד |

**מה שסוג מאבד נאמר בשלושה חלקים**, במילים שהוא מצהיר עליהן, לא בהערה: מה הולך לאיבוד, מה
חוזר ואיך, ו**מה לא יכול לחזור**. ה-DerivedData של Xcode מאבד תוצרי build, את האינדקס ואת
יומני ה-build; ה-build הבא יוצר שוב תוצרים ואינדקס, עם אינדוקס מלא; יומני ה-build הישנים
לא חוזרים לעולם.

**סוג**

```rust
// Found from: ~/Library/Developer/Xcode/DerivedData, תיקייה אחת לכל פרויקט.
// The owner's word: רשאי לעבור לפח (תאריך).
// Tested by: tests/caches.rs derived_data_used_recently_is_kept_and_an_old_one_is_removable
Kind { id: "xcode-derived", .. },
```

**ספק**

```rust
//! Source: מה הוא קורא כדי לדעת שהמשאבים קיימים (git, simctl, תיקייה של כלי).
//! Source absent: מה הוא מוצא אז (כלום), ומה הסריקה אומרת.
//! Source unreadable: מה הוא מוצא אז (כלום), ומה הסריקה אומרת.
//! Doesn't see: מה הוא לא יכול למצוא, ולמה.
//! Tested by: tests/<file>.rs <שם הבדיקה>, שורה לכל אחת.
```

**בדיקה**

```rust
/// Reads: על מה היא מסתכלת (הקבצים הפתוחים במכונה, ה-reflog של git, התאריכים של תיקייה).
/// Applies to: כל משאב, או הסוגים שבוחרים בה; מתי היא לא חלה, ולמה.
/// Finds: ההחזקות, כל אחת עם הסוג שלה (שימוש, ערך, לא ידוע, לבדיקה).
/// Couldn't look: מה נחשב כזה, כולל תשובה חלקית.
/// Tested by: החזקה שנמצאה, אף אחת לא נמצאה, וכישלון שהוא לא ידוע, כל אחת בשמה.
```

**מחזיק**

```rust
/// Program: השם שלה, ואיך מזהים את התהליכים שלה (שמות תוכנה, חבילות).
/// Records: אילו (הסשנים שלה, ה-worktrees שלה), הפורמט שלהן, והגרסאות שהוא
///   מכיר. איפה הן בכל מערכת זה של הפלטפורמה, לא נכתב כאן.
/// Not read: מה נקרא כבלתי קריא (closed, broken, גרסה שהוא לא מכיר, elsewhere).
/// Processes under a session: מה Own, מה Asked; השאר Unknown.
/// Tested by: רשומות לדוגמה, נקראות, שבורות, חסרות ובמקום אחר, כל אחת בשמה.
```

למה הוא קורא את הרשומות שלו, ואיפה התוכנה יוצרת worktrees ותיקיות טיוטה, נמצאים בקוד שלו
(`states`, `makes`): לא חוזרים על זה כאן.

**פלטפורמה**

```rust
//! System: איזו, והשלב שלה בסדר שבו מערכת נפתחת.
//! Facts it gives: ואלה שהיא לא יכולה, שהן לא ידוע; איפה כל תוכנה שומרת את
//!   הרשומות שלה במערכת הזו.
//! Methods it carries out: ואלה שהיא לא יכולה, שהן "לבדיקה".
//! Tested by: המקרים המשותפים על המערכת הזו, והבדיקות שלה, בשמן.
```

**עד שמודול נכתב בצורה הזו, הסעיף שלו ב-[design.md](design.md) הוא המפרט שלו.** כשהוא
נכתב, מה שההצהרה וההערה שלו אומרות עכשיו יוצא מהדף ההוא, ונשארת שורה שנוקבת במודול:
design.md שומר את מה שלא שייך לאף מודול אחד (העיקרון, כללי הבטיחות, הבדיקות על כל משאב,
הליבה, דרכי הכניסה).

**בדיקה שומרת על הצורה**, כמו שבדיקה שומרת על המילים בעשר שפות: מודול שבהערה שלו חסרה
כותרת, או שהיא נוקבת בבדיקה שלא קיימת, נכשל בה.

## הרצה

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

ו-`sparekit scan` אמיתי על המכונה שלכם: אף פעם לא `remove`.

## על מה הבדיקות של הליבה שומרות לכל מודול

הבדיקות של כל סוג קיימות; כל החזקה שמודול יכול למצוא מוצהרת ויש לה מילים בכל שפה; בדיקה
שלא נענתה היא לא ידוע; שום דבר לא פועל בלי השורה שלו ביומן.

שום דבר לא נטען בזמן ש-sparekit רץ: כל סוג, ספק, בדיקה ומחזיק מקומפלים פנימה. קוד מבחוץ,
בתוכנה שמוחקת קבצים, הוא סיכון ש-sparekit לא לוקח. דרך הכניסה היחידה בלי קוד היא הצהרה
(claim), והצהרה רק שומרת.

## רשימת תיוג

| | סוג | ספק | בדיקה | מחזיק |
|---|---|---|---|---|
| הוספה | שורה ב-`kinds` של הספק שלו | `src/<name>.rs`, `provider::ALL`, `mod` ב-`lib.rs` | פעם אחת, איפה שהרבה סוגים צריכים אותה; רשומה ב-`checks` של כל סוג, או חלה על כל משאב | `src/holders/<name>.rs` או שורה ב-`others.rs`; `holders::ALL` |
| מילים | `kind_`, `kinds_`, `f_`, `s_` בעשר שפות | אותו דבר, לכל סוג | `f_` לכל החזקה, `ev_q_` בעשר שפות | אין |
| הוצאה | המתג של המשתמש (`skip_kinds`); בקוד, מחיקת השורה והוספת המזהה שלו למזהים שפרשו | מחיקה שלו ושל הסוגים שלו, והמזהים שלהם פורשים | אישור הבעלים | אישור הבעלים; אותה סביבת בדיקה לפני ואחרי, וכל משאב שמוצע מחדש נזכר בשמו |
| תחזוקה | המילים שלו; הבדיקות שהוא בוחר קיימות | מקור שהשתנה לא מוצא כלום עד שמתקנים | כל כישלון אומר "לא הצלחתי להסתכל" | פורמט שהשתנה נקרא כלא ידוע |
| בדיקה | של הספק שלו, בתיקייה זמנית; `tests/providers.rs` | קבצים אמיתיים בתיקייה זמנית; `tests/providers.rs` | מוצאת את ההחזקה; כישלון הוא לא ידוע | נקראות, שבורות, חסרות, במקום אחר |
| תיעוד | `//` מעל השורה שלו: Found from, The owner's word, Tested by; המילים שלו אומרות מה אבד, מה חוזר, מה לא יכול לחזור | `//!`: Source, Source absent, Source unreadable, Doesn't see, Tested by | `///`: Reads, Applies to, Finds, Couldn't look, Tested by | `//!`: Program, Records והפורמט, Not read, Processes under a session, Tested by |
| אישור הבעלים | כדי לתת לו לפעול | כדי לתת לסוגים שלו לפעול | כדי להוציא או להחליש | לא נדרש לקריאת רשומות; `child` שנותן לעצור יותר צריך אותו |
