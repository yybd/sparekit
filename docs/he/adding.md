# הוספת ספק משאבים או מחזיק משאבים

> תרגום לעיון. המקור הוא [adding.md](../adding.md) באנגלית; אם יש הבדל, המקור קובע.

צעד אחר צעד, עם דוגמה שלמה לכל אחד. מה הם החלקים ואיך הם משתלבים נמצא
ב-[architecture.md](architecture.md); כל שדה נמצא ב-[providers.md](providers.md); כללי
הבטיחות נמצאים ב-[design.md](design.md#כללי-בטיחות--כל-מודול-שומר-עליהם).

## מה אתה צריך

| אתה רוצה ש-sparekit… | הוסף |
|---|---|
| ימצא משהו חדש שתופס דיסק או זיכרון: cache, תיקיית מודל, סוג של VM | **ספק משאבים** (resource provider) |
| ידע שתוכנה משתמשת במשאבים: סוכן קוד חדש, IDE, כלי שלך | **מחזיק משאבים** (resource holder) |
| ישמור על תיקייה בזמן שהכלי שלך עובד בה, בלי קוד ב-sparekit | **הצהרה** (claim): קובץ, ראה [providers.md](providers.md#הצהרה-claim) |

**ספק משאבים** מוצא משאבים ואומר מה לבדוק בכל אחד. **מחזיק משאבים** אומר מי משתמש בהם.
אף אחד מהם לא מחליט: הליבה מחליטה אם משאב רשאי ללכת, ורק הליבה מסירה אותו.

## ספק משאבים

### 1. הקובץ

קובץ אחד ב-`crates/sparekit-core/src/`, כאן `pip_cache.rs`, עם הספק ומה שהוא מוצא. הספק
הזה מוצא את ה-cache של ההורדות של pip:

```rust
//! pip's download cache: wheels and source archives pip fetched. pip downloads again what
//! it needs, so nothing is lost; it takes the next install longer.

use crate::model::{Fact, Method, Resource, Source};
use crate::provider::{trash, Found, Look, Provider};
use crate::util::id_for;

pub const KIND: &str = "pip-cache";

/// For each question its kind asks, every fact that may answer it.
pub const ANSWERS: &[(&str, &[&str])] = &[("recent", &["recent", "age_unknown"])];

/// Its facts in English. `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[("pip_downloads", "packages pip downloaded; it fetches them again when needed")];

pub const PROVIDER: Provider = Provider {
    id: "pip-cache",
    // Starts as show: moving it to trash is a change of its own, with the owner's word.
    kinds: &[crate::provider::show(KIND, "pip cache")],
    words: WORDS,
    answers: ANSWERS,
    needs: &[],
    on: |cfg| cfg.caches,
    discover,
    find: |_, old| one(old.path.as_deref()?),
};

fn discover(look: &mut Look) -> Found {
    // A real provider takes its folder from `Config`, so its tests point it at a temp dir.
    let dir = crate::config::home().join("Library/Caches/pip");
    let state = if dir.is_dir() { "read" } else { "not on this machine" };
    look.sources.push(Source::new("pip-cache", KIND, "s_pipCache", &[], format!("pip's cache: {state}")));
    one(&dir).map(|it| (it, Some(dir))).into_iter().collect()
}

/// The resource as it is now; None when it is gone.
fn one(dir: &std::path::Path) -> Option<Resource> {
    let m = std::fs::metadata(dir).ok()?;
    let key = dir.to_string_lossy().into_owned();
    Some(Resource {
        id: id_for(std::path::Path::new(&format!("{KIND}:{key}"))),
        kind: KIND.into(),
        name: "pip cache".into(),
        key,
        fingerprint: format!("{:?}", m.modified().ok()),
        path: Some(dir.to_path_buf()),
        method: Method::Trash,
        facts: vec![Fact::new("pip_downloads", &[])],
        ..Default::default()
    })
}
```

(ההערות בקוד, בתרגום: ה-cache של ההורדות של pip – wheels וארכיוני מקור ש-pip הביא. pip
מוריד שוב את מה שהוא צריך, כך ששום דבר לא אובד; ההתקנה הבאה לוקחת יותר זמן. / לכל שאלה
שהסוג שלו שואל, כל עובדה שעשויה לענות עליה. / העובדות שלו באנגלית. `{name}` הוא הערך של
העובדה בשם הזה. / מתחיל כ-show: העברתו ל-trash היא שינוי בפני עצמו, באישור מפורש של
הבעלים. / ספק אמיתי לוקח את התיקייה שלו מ-`Config`, כך שהבדיקות שלו מפנות אותו לתיקייה
זמנית. / המשאב כפי שהוא עכשיו; None כשהוא כבר לא קיים.)

מה כל חלק אומר:

- **`kinds`**: כל סוג שהוא עשוי למצוא, כל אחד עם **הפעולה** שלו. `show` מוצג ולעולם לא
  מוסר; `trash`, `vendor` ו-`stop` יכולים להיות מוצעים להסרה או לעצירה. סוג שאפשר להסיר
  מונה את **השאלות** שהוא שואל (`recent`, `use`, `made_by`, `needed`, `work`), מעבר
  לארבע שהליבה שואלת על הכול.
- **`answers`**: לכל שאלה, כל עובדה שעשויה לענות עליה. עובדה שלא מופיעה כאן עוצרת build
  של בדיקות.
- **`words`**: כל עובדה באנגלית. עשר השפות של הדף נמצאות ב-`lang/*.json`.
- **`discover`**: מה שהוא מוצא, כל אחד עם התיקייה שיש למדוד, ו**מקור** (source) לכל מקום
  שבו הסתכל. **`find`**: משאב אחד כפי שהוא עכשיו, למבט החוזר ממש לפני ההסרה.
- **`key`** נוקב בשם המשאב לצמיתות (כאן הנתיב שלו), **`id`** הוא hash של הסוג והמפתח
  שלו, ו-**`fingerprint`** הוא מה שחייב להישאר ללא שינוי כשמסתכלים עליו שוב.

### 2. לרשום אותו

- `lib.rs`: `mod pip_cache;`
- `provider.rs`: שורה ב-`ALL`. הסדר חשוב רק לספק ש-`needs` ספק אחר.

### 3. המילים בעשר שפות

בכל `crates/sparekit-core/src/lang/*.json`: `kind_pip-cache` (יחיד), `kinds_pip-cache`
(הקבוצה), `f_pip_downloads` עבור העובדה, ו-`s_pipCache` עבור המקור. הבדיקה `contract.rs`
נוקבת בשם של כל אחד שחסר, בכל שפה.

### 4. משהו שימצא בבדיקה

- הבדיקות שלו עצמו, בתיקייה זמנית: מה הוא מוצא, ומה שומר עליו.
- שורה ב-`tests/providers.rs`, המכונה המומצאת שכל הספקים רצים עליה יחד: שים שם משהו
  שימצא, והוסף את הסוג שלו לרשימה של מה שחייב להימצא. הבדיקה הזו בודקת מה כל משאב חייב
  לשאת, מי שלא יהיה שמצא אותו.

### 5. להריץ

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

ו-`sparekit scan` אמיתי, לעולם לא `remove`, על המכונה שלך.

### 6. כדי להסיר, לא רק להציג

שנה את `show(KIND, …)` ל-`trash(KIND, …, &["recent", …])`: שורה אחת, שהבעלים בודק. בבדיקה
הזו מוחלט אם הוא שואל מספיק; ובראש ובראשונה – שימוש אחרון.

## מחזיק משאבים

### 1. הקובץ

קובץ אחד ב-`crates/sparekit-core/src/holders/`. מחזיק ש-sparekit מכיר רק לפי התוכנה שבה
הוא רץ הוא שורה אחת. ב-`holders/others.rs`:

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent",
    name: "My Agent",
    programs: &["myagent"],
    packages: &["@example/myagent"],
    ..Holder::NONE
};
```

זה מספיק כדי ש-sparekit יאמר "My Agent is working here" (My Agent עובד כאן) כשהתוכנה רצה
בתיקייה, וישמור על התיקייה כל עוד היא רצה.

מחזיק ששומר רשימה של השיחות שלו אומר איפה, ואיך לקרוא אותה, בקובץ משלו (`holders/codex.rs`
הוא דוגמה שלמה):

| חלק | מה הוא אומר ל-sparekit |
|---|---|
| `programs`, `packages`, `apps`, `is` | איך לזהות אותו בין התוכנות הרצות |
| `worktrees` | איפה הוא יוצר worktrees, מתחת לתיקיית הבית |
| `chats` | רשימת השיחות שלו, והתיקייה שבה כל שיחה פתוחה עובדת |
| `data` | מה שהוא שומר בדיסק, עבור רשימת הנתונים של הסוכנים |
| `registry` | אילו worktrees הסשנים שלו מחזיקים |
| `running` | הסשנים שלו שרצים עכשיו |
| `scratch` | התיקייה שבה הסשנים שלו יוצרים תיקיות טיוטה (scratch) |
| `idle` | הסשנים שלו שלא הועברו לארכיון, רצים או לא |

כל חלק מלבד `id` ו-`name` הוא אופציונלי.

**מחזיק אומר מה הוא מצא, לעולם לא מה זה אומר.** רשימת שיחות היא `Absent` (אין כאן),
`Unreadable` (יש ולא נקראה) או `Read`. הכללים הם של הליבה, זהים לכל מחזיק: שיחה פתוחה
שומרת על התיקייה שבה היא עובדת, ורשימה שאי אפשר היה לקרוא שומרת על הכול.

### 2. לרשום אותו

שורה ב-`holders::ALL` (`holders/mod.rs`). שום טקסט בשום שפה לא נוקב בשם של מחזיק:
הטקסטים מקבלים את ה-`name` שלו.

### 3. בדיקה

מחזיק עם רשימה עובר את
`a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable`: הוסף אותו שם.
אחר כך `cargo test --workspace`, ו-`sparekit scan` אמיתי.

## הוצאה של אחד

- **בלי קוד**: `skip` בהגדרות משאיר חלקים של הסריקה בחוץ (`devices`, `caches`, `ai`,
  `processes`), וכך גם הדגלים `--no-…` של `scan`.
- **בקוד**: מחק את השורה שלו מ-`provider::ALL` או מ-`holders::ALL`. הקובץ עומד בפני עצמו,
  והבדיקות אומרות מה עוד נוקב בשמו.

שום דבר לא נטען בזמן ש-sparekit רץ: ספק או מחזיק מקומפלים פנימה. קוד מבחוץ, בתוכנה שמוחקת
קבצים, הוא סיכון ש-sparekit לא לוקח. הדרך האחת להיכנס בלי קוד היא הצהרה.

## רשימת בדיקה

| | ספק משאבים | מחזיק משאבים |
|---|---|---|
| קובץ | `src/<name>.rs` | `src/holders/<name>.rs`, או שורה ב-`others.rs` |
| רישום | `provider::ALL`, `mod` ב-`lib.rs` | `holders::ALL` |
| מילים | `kind_`, `kinds_`, `f_`, `s_` בעשר שפות | אין |
| בדיקות | שלו עצמו, ושורה ב-`tests/providers.rs` | בדיקת הרשימה, כשיש לו רשימה |
| מסיר משהו? | מתחיל כ-show; הבעלים מעביר אותו | לעולם לא |
