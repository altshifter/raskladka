//! The settings window. It runs as a process of its own, so that nothing of it
//! stays in memory, and writes the same `config.ini` a person could edit. The
//! controls are the system's, drawn anew: keyboard and screen readers work.

use super::{apps, ffi::*, key_name, paint::*, service_window, window_class, RELOAD};
use crate::{
    config::{self, Action, AppMode, Config, ACTIONS},
    hotkey::Hotkey,
    storage, words,
};
use raskladka_core::{Engine, Memory};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    ptr::{null, null_mut},
    rc::Rc,
};

const WIDTH: i32 = 940;
const HEIGHT: i32 = 620;
const NAV: i32 = 204;
const LEFT: i32 = NAV + 24;
const INNER: i32 = WIDTH - LEFT - 24;
const NOTE_Y: i32 = 520;
const FOOTER: i32 = 548;

const PROGRESS: u32 = 0x8000 + 10;
const DOWNLOADED: u32 = 0x8000 + 11;
const SHOW_PAGE: u32 = 0x8000 + 12;

const ID_NAV: usize = 10;
const ID_PROBE: usize = 11;
const ID_ANSWER: usize = 12;
const ID_NOTE: usize = 13;
const FIRST_ID: usize = 100;

/// Name for the command line, title, glyph of the system icon font.
const PAGES: [(&str, &str, &str); 9] = [
    ("general", "Основное", "\u{E713}"),
    ("typos", "Опечатки", "\u{E70F}"),
    ("apps", "Программы", "\u{E71D}"),
    ("words", "Словарь", "\u{E82D}"),
    ("keys", "Горячие клавиши", "\u{E765}"),
    ("peek", "Чужой текст", "\u{E8BD}"),
    ("profiles", "Профили", "\u{E77B}"),
    ("help", "Справка", "\u{E897}"),
    ("about", "О программе", "\u{E946}"),
];

const GENERAL: [(&str, &str, &str); 8] = [
    ("auto", "Исправлять автоматически", "Слово проверяется после пробела. Если выключить, останутся горячие клавиши."),
    ("layout", "Неправильная раскладка", "ghbdtn → привет, руддщ → hello"),
    ("translit", "Транслит", "privet, kak dela → привет, как дела"),
    ("lookalike", "Похожие символы", "npuBeT → привет"),
    ("digits", "Цифры вместо букв", "4e, 6bl → че, бы. Работает вместе с транслитом и похожими символами."),
    ("retro", "Возвращаться к предыдущим словам", "Когда по следующему слову стало ясно, что в предыдущем была ошибка."),
    (
        "skip_quoted",
        "Не трогать текст в кавычках",
        "\"ghbdtn\", «прткол» и `ghbdtn` останутся как есть. По горячей клавише исправятся.",
    ),
    ("learning", "Запоминать мои решения", "Отменили исправление или выбрали вариант клавишей — в следующий раз будет так же."),
];

const PAIRS: [(char, char); 12] = [
    ('и', 'т'),
    ('б', 'ю'),
    ('х', 'ъ'),
    ('ж', 'э'),
    ('т', 'ь'),
    ('ь', 'б'),
    ('м', 'и'),
    ('с', 'м'),
    ('ч', 'с'),
    ('з', 'х'),
    ('д', 'ж'),
    ('ш', 'щ'),
];

const MODES: [(&str, &str); 4] = [
    ("По умолчанию", "Как задумано в программе: терминалы и редакторы кода — только клавиши, хранилища паролей — не работать, остальное — исправлять само."),
    ("Исправлять само", "Исправляет слова после пробела, горячие клавиши тоже работают."),
    ("Только клавиши", "Само ничего не меняется, исправление — по горячей клавише."),
    ("Не работать", "Набранное в этой программе не просматривается вовсе."),
];

const KEYS: [(&str, &str); 5] = [
    ("Последнее слово", "Нажимайте ещё, чтобы перебрать варианты и вернуть исходное слово."),
    ("Вся фраза", "Всё, что набрано с последнего перемещения курсора."),
    ("Выделенный текст: исправить", "Заменяет выделенное в поле ввода."),
    ("Выделенный текст: показать", "Показывает, как он читается, и ничего не меняет."),
    ("Включить или выключить исправление", "То же, что щелчок в меню значка."),
];

const HELP: &str = "\
КАК ЭТО РАБОТАЕТ\n\
Просто печатайте. После пробела программа сравнивает возможные чтения слова и всей фразы и исправляет его, только если почти уверена в ошибке. \
Если набрано не в той раскладке, она заодно переключит раскладку.\n\n\
ИСПРАВИЛА ЗРЯ\n\
Нажмите Pause (или Ctrl+Alt+Z): вернётся то, что вы набрали. Или сотрите слово и наберите снова — второй раз оно не изменится. Программа запомнит ваше решение.\n\n\
НЕ ИСПРАВИЛА\n\
Нажмите Pause. Ещё нажатие — следующий вариант. Для всей фразы — Shift+Pause, для выделенного текста — Alt+Pause.\n\n\
ОПЕЧАТКИ СОСЕДНИХ КЛАВИШ\n\
Если на клавиатуре нет русских букв, легко перепутать и/т, б/ю, х/ъ, ж/э. На странице «Опечатки» отметьте пары, которые путаете вы. Исправляются только слова, \
которых нет в словаре или которые не подходят к фразе. Там же исправляются знаки, набранные по-английски: списокЖ → список:\n\n\
ЕСЛИ НУЖНО НАПИСАТЬ КАК ЕСТЬ\n\
Возьмите текст в кавычки: \"ghbdtn\", «прткол» или `ghbdtn`. Внутри кавычек ничего не исправляется само.\n\n\
ВАМ ПРИСЛАЛИ «GHBDTN RFR LTKF»\n\
Выделите текст и щёлкните правой кнопкой: над курсором появится, как он читается, а щелчок по подсказке скопирует его. Некоторые программы \
не сообщают о выделении: там скопируйте текст как обычно, и подсказка появится после этого. Ещё есть клавиша Ctrl+Alt+V.\n\n\
ГДЕ НЕ РАБОТАЕТ САМО\n\
В полях паролей, адресах, путях, командах и коде. В терминалах и редакторах кода по умолчанию работают только клавиши. Поменять это можно на странице «Программы».\n\n\
ПРОФИЛИ\n\
Профиль — полный набор настроек. Например, «Работа» без транслита и «Чаты» со всеми исправлениями. Переключаются в меню значка возле часов. Словарь и выученное общие.\n\n\
ПРИВАТНОСТЬ\n\
Программа не подключается к сети и ничего не отправляет. На диск попадают настройки, ваши слова и решения, которые вы приняли сами. Единственное исключение — \
кнопка «Скачать сленг»: она запускает curl из состава Windows, и только когда вы её нажмёте.";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Flag(&'static str),
    Autostart,
    Pair(char, char),
    Pairs,
    Apps,
    Mode(usize),
    ModeNote,
    AppName,
    AddApp,
    Words,
    SaveWords,
    Download,
    Forget,
    Key(usize, usize),
    Profiles,
    ProfileName,
    CreateProfile,
    DeleteProfile,
    Folder,
    File,
    Label,
    Dim,
    Title,
    Field,
}

#[derive(Clone)]
struct Item {
    window: Handle,
    act: Act,
    title: String,
    note: String,
}

struct AppRow {
    app: apps::App,
    own: Option<AppMode>,
    mode: AppMode,
}

thread_local! {
    static LOOK: RefCell<Option<Rc<Look>>> = const { RefCell::new(None) };
    static CONFIG: RefCell<Option<Rc<Config>>> = const { RefCell::new(None) };
    static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(vec![]) };
    /// Rounded frames painted behind edits and lists.
    static FRAMES: RefCell<Vec<Rect>> = const { RefCell::new(vec![]) };
    static APPS: RefCell<Vec<AppRow>> = const { RefCell::new(vec![]) };
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static STAMP: Cell<[Option<std::time::SystemTime>; 4]> = const { Cell::new([None; 4]) };
    static MAIN: Cell<Handle> = const { Cell::new(null_mut()) };
    static PAGE: Cell<usize> = const { Cell::new(0) };
    /// Control waiting for a key combination.
    static CAPTURE: Cell<usize> = const { Cell::new(0) };
    static NOTE_BAD: Cell<bool> = const { Cell::new(false) };
    static ICONS: Cell<Handle> = const { Cell::new(null_mut()) };
    static DOWNLOADING: Cell<bool> = const { Cell::new(false) };
}

fn look() -> Rc<Look> {
    LOOK.with(|l| l.borrow().clone()).expect("the window exists")
}

fn config() -> Rc<Config> {
    CONFIG.with(|c| c.borrow().clone()).unwrap_or_else(|| {
        let c = Rc::new(storage::load_config());
        CONFIG.with(|x| *x.borrow_mut() = Some(c.clone()));
        c
    })
}

fn item(id: usize) -> Option<Item> {
    ITEMS.with(|i| i.borrow().get(id.checked_sub(FIRST_ID)?).cloned())
}

fn item_of(window: Handle) -> Option<Item> {
    ITEMS.with(|i| i.borrow().iter().find(|x| x.window == window).cloned())
}

fn find(act: Act) -> Option<Handle> {
    ITEMS.with(|i| i.borrow().iter().find(|x| x.act == act).map(|x| x.window))
}

fn child(id: usize) -> Handle {
    unsafe { GetDlgItem(MAIN.get(), id as i32) }
}

fn text_of(h: Handle) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), n as i32 + 1).max(0) as usize;
        String::from_utf16_lossy(&buf[..got])
    }
}

fn set_text(h: Handle, s: &str) {
    unsafe { SetWindowTextW(h, wide(s).as_ptr()) };
}

fn note(s: &str, bad: bool) {
    NOTE_BAD.set(bad);
    set_text(child(ID_NOTE), s);
}

/// Forget cached settings, tell the running program.
fn changed() {
    CONFIG.with(|c| *c.borrow_mut() = None);
    STAMP.set(storage::stamp());
    ENGINE.with(|e| {
        if let Some(e) = e.borrow_mut().as_mut() {
            e.settings = config().engine.clone();
            e.set_words(words::load());
        }
    });
    unsafe {
        let service = service_window();
        if !service.is_null() {
            PostMessageW(service, RELOAD, 0, 0);
        }
    }
    answer();
}

fn save(section: &str, key: &str, value: &str) {
    match storage::set(section, key, value) {
        Ok(()) => note("Сохранено", false),
        Err(e) => note(&format!("Не удалось сохранить: {e}"), true),
    }
    changed();
}

/// Live example at the bottom: what would become of this text?
fn answer() {
    let typed = text_of(child(ID_PROBE));
    let out = if typed.trim().is_empty() {
        "Здесь появится результат".to_string()
    } else {
        let fixed = ENGINE.with(|e| {
            let mut e = e.borrow_mut();
            let e = e.get_or_insert_with(|| {
                let c = config();
                let mut e = Engine::new(c.engine.clone(), if c.learning { storage::load_memory() } else { Memory::default() });
                e.set_words(words::load());
                e
            });
            e.fix_text(&typed)
        });
        if fixed == typed {
            "Останется как есть".into()
        } else {
            format!("→ {fixed}")
        }
    };
    set_text(child(ID_ANSWER), &out);
}

// ---------------------------------------------------------------- building

/// Places controls of a page from top to bottom, in units of 96 dpi.
struct Page {
    look: Rc<Look>,
    y: i32,
}

const TABSTOP: u32 = 0x1_0000;
const GROUP: u32 = 0x2_0000;
const VSCROLL: u32 = 0x20_0000;
const CHECKBOX: u32 = 3;
const RADIO: u32 = 9;
const LIST: u32 = TABSTOP | VSCROLL | 0x1 | 0x10 | 0x40 | 0x100;
const MULTILINE: u32 = 0x4 | 0x40 | VSCROLL | 0x1000;
const READONLY: u32 = 0x800;
const AUTO_HSCROLL: u32 = 0x80;

fn make(class: &str, text: &str, style: u32, r: Rect, id: usize, font: Handle) -> Handle {
    const CHILD: u32 = 0x5000_0000;
    let l = look();
    let (x, y, w, h) = (l.px(r.left), l.px(r.top), l.px(r.w()), l.px(r.h()));
    unsafe {
        let (class, text) = (wide(class), wide(text));
        let parent = MAIN.get();
        let module = GetModuleHandleW(null());
        let c =
            CreateWindowExW(0, class.as_ptr(), text.as_ptr(), CHILD | style, x, y, w, h, parent, id as Handle, module, null());
        const WM_SETFONT: u32 = 0x30;
        SendMessageW(c, WM_SETFONT, font as usize, 1);
        if l.theme.dark {
            SetWindowTheme(c, wide("DarkMode_Explorer").as_ptr(), null());
        }
        c
    }
}

impl Page {
    fn put(&mut self, class: &str, style: u32, r: Rect, act: Act, title: &str, note: &str) -> Handle {
        let font = match act {
            Act::Title => self.look.title,
            Act::Dim | Act::ModeNote => self.look.small,
            _ => self.look.body,
        };
        let id = FIRST_ID + ITEMS.with(|i| i.borrow().len());
        let window = make(class, title, style, r, id, font);
        ITEMS.with(|i| i.borrow_mut().push(Item { window, act, title: title.into(), note: note.into() }));
        window
    }

    fn title(&mut self, s: &str) {
        self.put("STATIC", 0x80, Rect::new(LEFT, 16, INNER, 38), Act::Title, s, "");
        self.y = 60;
    }

    fn text(&mut self, act: Act, s: &str) -> Handle {
        let font = if act == Act::Label { self.look.body } else { self.look.small };
        let h = measure(s, font, self.look.px(INNER)).1 * 96 / self.look.dpi as i32 + 2;
        let window = self.put("STATIC", 0x80, Rect::new(LEFT, self.y, INNER, h), act, s, "");
        self.y += h + 8;
        window
    }

    fn toggle(&mut self, act: Act, title: &str, note: &str, on: bool) {
        let r = Rect::new(LEFT, self.y, INNER, 47);
        let c = self.put("BUTTON", TABSTOP | CHECKBOX, r, act, title, note);
        check(c, on);
        self.y += 50;
    }

    fn button(&mut self, act: Act, title: &str, x: i32, w: i32) -> Handle {
        self.put("BUTTON", TABSTOP, Rect::new(LEFT + x, self.y, w, 32), act, title, "")
    }

    fn frame(&mut self, r: Rect) {
        let l = &self.look;
        FRAMES.with(|f| f.borrow_mut().push(Rect::new(l.px(r.left), l.px(r.top), l.px(r.w()), l.px(r.h()))));
    }

    fn edit(&mut self, act: Act, text: &str, x: i32, w: i32, h: i32, style: u32) -> Handle {
        let r = Rect::new(LEFT + x, self.y, w, h);
        self.frame(r);
        let pad = if h > 40 { 8 } else { 6 };
        let inner = Rect::new(r.left + 10, r.top + pad, w - if h > 40 { 14 } else { 20 }, h - 2 * pad);
        self.put("EDIT", TABSTOP | style, inner, act, text, "")
    }

    fn list(&mut self, act: Act, h: i32, row: i32) -> Handle {
        let r = Rect::new(LEFT, self.y, INNER, h);
        self.frame(r);
        let inner = Rect::new(r.left + 6, r.top + 6, INNER - 12, h - 12);
        let c = self.put("LISTBOX", LIST, inner, act, "", "");
        const LB_SETITEMHEIGHT: u32 = 0x1A0;
        unsafe { SendMessageW(c, LB_SETITEMHEIGHT, 0, self.look.px(row) as isize) };
        c
    }
}

const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const LB_ADDSTRING: u32 = 0x180;
const LB_RESETCONTENT: u32 = 0x184;
const LB_SETCURSEL: u32 = 0x186;
const LB_GETCURSEL: u32 = 0x188;
const EM_GETMODIFY: u32 = 0xB8;
const EM_SETMODIFY: u32 = 0xB9;

fn check(h: Handle, on: bool) {
    unsafe { SendMessageW(h, BM_SETCHECK, on as usize, 0) };
}

fn is_checked(h: Handle) -> bool {
    unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) == 1 }
}

fn selected(h: Handle) -> Option<usize> {
    let i = unsafe { SendMessageW(h, LB_GETCURSEL, 0, 0) };
    usize::try_from(i).ok()
}

fn fill(list: Handle, rows: &[String], select: usize) {
    unsafe {
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for r in rows {
            SendMessageW(list, LB_ADDSTRING, 0, wide(r).as_ptr() as isize);
        }
        SendMessageW(list, LB_SETCURSEL, select, 0);
    }
}

fn leave_page() {
    CAPTURE.set(0);
    save_words(false);
    let old: Vec<Item> = ITEMS.with(|i| std::mem::take(&mut *i.borrow_mut()));
    for i in old {
        unsafe { DestroyWindow(i.window) };
    }
    FRAMES.with(|f| f.borrow_mut().clear());
    free_icons();
}

fn free_icons() {
    let rows = APPS.with(|a| std::mem::take(&mut *a.borrow_mut()));
    for r in rows {
        unsafe { DestroyIcon(r.app.icon) };
    }
}

fn show_page(n: usize) {
    leave_page();
    PAGE.set(n);
    note("", false);
    let c = config();
    let e = &c.engine;
    let mut p = Page { look: look(), y: 0 };
    p.title(PAGES[n].1);
    match PAGES[n].0 {
        "general" => {
            for (key, title, note) in GENERAL {
                p.toggle(Act::Flag(key), title, note, flag(&c, key));
            }
            p.toggle(
                Act::Autostart,
                "Запускать вместе с Windows",
                "Значок появится возле часов после входа в систему.",
                autostart(),
            );
            if !c.problems.is_empty() {
                note(&format!("В файле настроек есть ошибка: {}", c.problems[0]), true);
            }
        }
        "typos" => {
            let about = "Для слепого набора, когда пальцы попадают на соседнюю клавишу: прткол → прикол, жто → это.";
            p.toggle(Act::Flag("typos"), "Исправлять перепутанные соседние клавиши", about, e.typos);
            let about = "Знаки, набранные как в английской раскладке: списокЖ → список:   даю → да.   нетб → нет,";
            p.toggle(Act::Flag("typo_marks"), "Исправлять знаки препинания", about, e.typo_marks);
            p.y += 10;
            p.text(Act::Label, "Какие буквы вы путаете");
            for (i, (a, b)) in PAIRS.into_iter().enumerate() {
                let (col, row) = (i as i32 % 6, i as i32 / 6);
                let w = (INNER - 5 * 8) / 6;
                let r = Rect::new(LEFT + col * (w + 8), p.y + row * 42, w, 34);
                let c = p.put("BUTTON", TABSTOP | CHECKBOX, r, Act::Pair(a, b), &format!("{a}  ↔  {b}"), "");
                check(c, has_pair(&e.typo_pairs, a, b));
            }
            p.y += 92;
            p.text(Act::Label, "Другие пары, через пробел");
            let others: Vec<String> =
                e.typo_pairs.iter().filter(|x| !PAIRS.iter().any(|y| same(**x, *y))).map(pair_text).collect();
            p.edit(Act::Pairs, &others.join(" "), 0, 300, 32, AUTO_HSCROLL);
            p.y += 42;
            p.text(Act::Dim, "Например: па ол. Чем меньше пар, тем реже ложные исправления, поэтому отмечайте только то, что действительно путаете.");
        }
        "apps" => {
            p.text(Act::Dim, "Сверху запущенные программы, ниже остальные, для которых вы задали правило. Выберите программу и укажите, как с ней быть.");
            p.list(Act::Apps, 292, 44);
            p.y += 302;
            let w = (INNER - 3 * 8) / 4;
            for (i, (title, _)) in MODES.iter().enumerate() {
                let first = if i == 0 { GROUP | TABSTOP } else { 0 };
                let r = Rect::new(LEFT + i as i32 * (w + 8), p.y, w, 32);
                p.put("BUTTON", first | RADIO, r, Act::Mode(i), title, "");
            }
            p.y += 38;
            p.put("STATIC", 0x80, Rect::new(LEFT, p.y, INNER, 36), Act::ModeNote, "", "");
            p.y += 38;
            p.edit(Act::AppName, "", 0, 300, 32, AUTO_HSCROLL | GROUP);
            cue(Act::AppName, "Нет в списке? Имя, например skype");
            p.button(Act::AddApp, "Добавить", 308, 120);
            list_apps(None);
        }
        "words" => {
            p.text(
                Act::Dim,
                "Ваши слова, по одному в строке. Формы добавятся сами: из «могнуть» получатся «могнул», «могнут» и другие.",
            );
            let own = words::ensure_own().ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            let h = p.edit(Act::Words, &own.replace("\r\n", "\n").replace('\n', "\r\n"), 0, INNER, 176, MULTILINE);
            const EM_SETLIMITTEXT: u32 = 0xC5;
            unsafe { SendMessageW(h, EM_SETLIMITTEXT, 0, 0) };
            p.y += 184;
            p.button(Act::SaveWords, "Сохранить слова", 0, 170);
            p.button(Act::Download, "Скачать сленг", 178, 170);
            p.button(Act::Forget, "Забыть выученное…", 356, 190);
            p.y += 42;
            p.text(Act::Dim, &downloaded());
            p.toggle(
                Act::Flag("autolearn"),
                "Запоминать частые незнакомые слова",
                "Слово, набранное четыре раза, сохранится на диск. Поэтому по умолчанию выключено.",
                c.autolearn,
            );
        }
        "keys" => {
            p.text(Act::Dim, "Щёлкните по кнопке и нажмите новое сочетание. Esc — отмена, Delete — убрать. Для каждого действия можно задать два.");
            for (i, (title, about)) in KEYS.iter().enumerate() {
                let r = |x, y, w, h| Rect::new(LEFT + x, p.y + y, w, h);
                let (a, b) = (r(0, 0, 380, 22), r(0, 23, 380, 34));
                let slots = [r(392, 4, 146, 34), r(546, 4, 146 - 24 + INNER - 668, 34)];
                p.put("STATIC", 0x80, a, Act::Label, title, "");
                p.put("STATIC", 0x80, b, Act::Dim, about, "");
                for (slot, r) in slots.into_iter().enumerate() {
                    p.put("BUTTON", TABSTOP, r, Act::Key(i, slot), &key_text(&c, i, slot), "");
                }
                p.y += 70;
            }
        }
        "peek" => {
            p.text(Act::Label, "Вам прислали «ghbdtn rfr ltkf» — программа покажет, что это «привет как дела».");
            let about = "Выделите текст и щёлкните правой кнопкой: подсказка появится рядом с обычным меню.";
            p.toggle(Act::Flag("peek"), "Показывать по правому щелчку", about, c.peek);
            let about = "Выручает в программах, которые не сообщают о выделении: бывает в мессенджерах.";
            p.toggle(Act::Flag("peek_copied"), "Показывать, когда текст скопирован", about, c.peek_copied);
            p.y += 8;
            let key = [key_text(&c, 3, 0), key_text(&c, 3, 1)].into_iter().find(|k| *k != NO_KEY);
            let key = key.map_or(String::new(), |k| format!("Ещё можно выделить текст и нажать {k}.\n"));
            p.text(
                Act::Dim,
                &format!(
                    "{key}Щелчок по подсказке копирует прочитанную фразу. Сам текст в чужом окне не меняется. \
                     Подсказка появляется, только если большая часть текста набрана не в той раскладке, транслитом или похожими символами.\n\n\
                     Выделенный и скопированный текст проверяется в памяти этого компьютера и никуда не записывается. \
                     То, что хранилища паролей помечают как секретное, не читается."
                ),
            );
        }
        "profiles" => {
            p.text(Act::Dim, "Профиль — полный набор настроек. Выберите его здесь или в меню значка. Словарь и выученное у всех профилей общие.");
            p.list(Act::Profiles, 250, 40);
            list_profiles();
            p.y += 262;
            p.text(Act::Label, "Новый профиль, копия текущего");
            p.edit(Act::ProfileName, "", 0, 300, 32, AUTO_HSCROLL);
            cue(Act::ProfileName, "Например, Работа");
            p.button(Act::CreateProfile, "Создать", 308, 120);
            p.button(Act::DeleteProfile, "Удалить выбранный", INNER - 190, 190);
        }
        "help" => {
            p.edit(Act::Field, &HELP.replace('\n', "\r\n"), 0, INNER, 446, MULTILINE | READONLY);
        }
        _ => {
            p.text(Act::Label, concat!("Raskladka ", env!("CARGO_PKG_VERSION")));
            p.text(
                Act::Dim,
                "Исправляет неправильную раскладку, транслит, похожие символы и опечатки соседних клавиш.\n\
                 Открытый код, лицензии MIT и Apache 2.0. Словарная модель: CC BY-SA 4.0, по данным FrequencyWords и Tatoeba.",
            );
            p.y += 6;
            p.text(
                Act::Label,
                "Работает полностью на этом компьютере: без телеметрии, без обновлений в фоне, без подключения к сети. \
                 Сленг скачивается, только если нажать кнопку на странице «Словарь».",
            );
            p.y += 6;
            p.text(Act::Label, "Настройки, слова и выученное лежат здесь:");
            p.text(Act::Dim, &storage::dir().display().to_string());
            p.button(Act::Folder, "Открыть папку", 0, 160);
            p.button(Act::File, "Файл настроек", 168, 160);
        }
    }
    unsafe {
        SendMessageW(child(ID_NAV), LB_SETCURSEL, n, 0);
        InvalidateRect(MAIN.get(), null(), 1);
    }
}

fn flag(c: &Config, key: &str) -> bool {
    let e = &c.engine;
    match key {
        "auto" => c.auto,
        "learning" => c.learning,
        "autolearn" => c.autolearn,
        "peek" => c.peek,
        "peek_copied" => c.peek_copied,
        "layout" => e.layout,
        "translit" => e.translit,
        "lookalike" => e.lookalike,
        "digits" => e.digits,
        "retro" => e.retro,
        "typos" => e.typos,
        "typo_marks" => e.typo_marks,
        "skip_quoted" => e.skip_quoted,
        _ => unreachable!("{key}"),
    }
}

fn same(a: (char, char), b: (char, char)) -> bool {
    a == b || a == (b.1, b.0)
}

fn has_pair(all: &[(char, char)], a: char, b: char) -> bool {
    all.iter().any(|p| same(*p, (a, b)))
}

fn pair_text(p: &(char, char)) -> String {
    format!("{}{}", p.0, p.1)
}

fn save_pairs() {
    let mut all: Vec<String> = ITEMS.with(|i| {
        i.borrow()
            .iter()
            .filter_map(|x| match x.act {
                Act::Pair(a, b) if is_checked(x.window) => Some(pair_text(&(a, b))),
                _ => None,
            })
            .collect()
    });
    let own = find(Act::Pairs).map(text_of).unwrap_or_default();
    if raskladka_core::parse_pairs(&own).is_none() {
        return note("Пара — это две разные русские буквы подряд, например: па ол", true);
    }
    all.extend(own.split([' ', ',']).filter(|p| !p.is_empty()).map(str::to_lowercase));
    save("typos", "pairs", &all.join(" "));
}

fn cue(act: Act, s: &str) {
    const EM_SETCUEBANNER: u32 = 0x1501;
    if let Some(h) = find(act) {
        unsafe { SendMessageW(h, EM_SETCUEBANNER, 1, wide(s).as_ptr() as isize) };
    }
}

fn downloaded() -> String {
    let n = std::fs::read_to_string(words::online_path()).map_or(0, |t| t.lines().filter(|l| !l.starts_with('#')).count());
    if DOWNLOADING.get() {
        "Сленг загружается, это займёт около двух минут. Можно закрыть страницу, но не окно.".into()
    } else if n == 0 {
        "Сленг ещё не скачан. Кнопка возьмёт около 5700 слов из Викисловаря (нужен интернет, около двух минут).".into()
    } else {
        format!("Скачано слов сленга: {n}. Кнопка обновит список из Викисловаря.")
    }
}

/// `force` also reports; otherwise only unsaved text is written.
fn save_words(force: bool) {
    let Some(h) = find(Act::Words) else { return };
    if !force && unsafe { SendMessageW(h, EM_GETMODIFY, 0, 0) } == 0 {
        return;
    }
    let text = text_of(h).replace("\r\n", "\n");
    match storage::write_private(&words::own_path(), &text) {
        Ok(()) => {
            unsafe { SendMessageW(h, EM_SETMODIFY, 0, 0) };
            note("Слова сохранены и уже работают", false);
        }
        Err(e) => note(&format!("Не удалось сохранить слова: {e}"), true),
    }
    changed();
}

// ---------------------------------------------------------------- applications

/// Fill the list; `select` is the program to stay on.
fn list_apps(select: Option<&str>) {
    let Some(list) = find(Act::Apps) else { return };
    free_icons();
    let c = config();
    let own = Config::own_apps(&std::fs::read_to_string(storage::config_path()).unwrap_or_default());
    let mut rows: Vec<AppRow> =
        apps::running(look().px(24)).into_iter().map(|app| AppRow { app, own: None, mode: AppMode::Auto }).collect();
    let mut seen: BTreeSet<String> = rows.iter().map(|r| r.app.name.clone()).collect();
    for (name, _) in &own {
        if seen.insert(name.clone()) {
            let title = if name == "*" { "Все остальные программы".into() } else { name.clone() };
            rows.push(AppRow {
                app: apps::App { name: name.clone(), title, icon: null_mut(), running: false },
                own: None,
                mode: AppMode::Auto,
            });
        }
    }
    for r in &mut rows {
        r.own = own.iter().find(|o| o.0 == r.app.name).map(|o| o.1);
        r.mode = r.own.unwrap_or_else(|| c.app_mode(&r.app.name));
    }
    let at = select.and_then(|s| rows.iter().position(|r| r.app.name == s)).unwrap_or(0);
    let names: Vec<String> = rows.iter().map(|r| format!("{} — {}", r.app.title, mode_text(r.mode))).collect();
    APPS.with(|a| *a.borrow_mut() = rows);
    fill(list, &names, at);
    show_mode();
}

fn mode_text(m: AppMode) -> &'static str {
    match m {
        AppMode::Auto => "исправлять само",
        AppMode::Manual => "только клавиши",
        AppMode::Off => "не работать",
    }
}

fn show_mode() {
    let Some(at) = find(Act::Apps).and_then(selected) else { return };
    let Some(own) = APPS.with(|a| a.borrow().get(at).map(|r| r.own)) else { return };
    let mode = own.map_or(0, |m| m as usize + 1);
    for i in 0..MODES.len() {
        if let Some(h) = find(Act::Mode(i)) {
            check(h, i == mode);
        }
    }
    if let Some(h) = find(Act::ModeNote) {
        set_text(h, MODES[mode].1);
    }
}

fn set_mode(mode: usize) {
    let Some(at) = find(Act::Apps).and_then(selected) else { return };
    let Some(name) = APPS.with(|a| a.borrow().get(at).map(|r| r.app.name.clone())) else { return };
    if mode == 0 {
        match storage::unset("apps", &name) {
            Ok(()) => note("Сохранено", false),
            Err(e) => note(&format!("Не удалось сохранить: {e}"), true),
        }
        changed();
    } else {
        save("apps", &name, ["auto", "manual", "off"][mode - 1]);
    }
    list_apps(Some(&name));
}

fn add_app() {
    let Some(h) = find(Act::AppName) else { return };
    let name = config::app_name(&text_of(h));
    if name.is_empty() || name.contains(['=', '#', ',', '[']) {
        return note("Введите имя программы, как в диспетчере задач, например skype", true);
    }
    set_text(h, "");
    save("apps", &name, "manual");
    list_apps(Some(&name));
    note(&format!("Добавлено: {name}. Теперь выберите режим."), false);
}

// ---------------------------------------------------------------- profiles

fn list_profiles() {
    let Some(list) = find(Act::Profiles) else { return };
    let all = storage::profiles();
    let now = storage::profile();
    let at = all.iter().position(|p| *p == now).unwrap_or(0);
    fill(list, &all, at);
}

fn profile_result(r: Result<(), String>, done: &str) {
    match r {
        Ok(()) => note(done, false),
        Err(e) => note(&e, true),
    }
    changed();
    list_profiles();
    unsafe { InvalidateRect(MAIN.get(), null(), 0) };
}

fn create_profile() {
    let Some(h) = find(Act::ProfileName) else { return };
    let name = text_of(h).trim().to_string();
    let made = storage::new_profile(&name);
    if made.is_ok() {
        set_text(h, "");
    }
    profile_result(made, &format!("Профиль «{name}» создан и выбран. Меняйте настройки, остальные профили не изменятся."));
}

fn delete_profile() {
    let name = storage::profile();
    if name == storage::MAIN_PROFILE {
        return note("Основной профиль удалить нельзя", true);
    }
    if ask(&format!("Удалить профиль «{name}» со всеми его настройками?")) {
        profile_result(storage::delete_profile(&name), &format!("Профиль «{name}» удалён"));
    }
}

fn ask(s: &str) -> bool {
    const YES_NO_WARNING_DEFAULT_NO: u32 = 0x4 | 0x30 | 0x100;
    unsafe { MessageBoxW(MAIN.get(), wide(s).as_ptr(), wide("Raskladka").as_ptr(), YES_NO_WARNING_DEFAULT_NO) == 6 }
}

// ---------------------------------------------------------------- hotkeys

const NO_KEY: &str = "—";

fn keys_of(c: &Config, action: Action) -> Vec<String> {
    c.hotkeys.iter().filter(|h| h.0 == action).map(|h| h.1.to_string()).collect()
}

fn key_text(c: &Config, action: usize, slot: usize) -> String {
    keys_of(c, ACTIONS[action].1).get(slot).cloned().unwrap_or(NO_KEY.into())
}

fn capture(id: usize) {
    let old = CAPTURE.replace(id);
    for id in [old, id] {
        if let Some(Item { act: Act::Key(action, slot), window, .. }) = item(id) {
            let waiting = CAPTURE.get() == id;
            set_text(window, &if waiting { "Нажмите…".into() } else { key_text(&config(), action, slot) });
        }
    }
}

/// A key came while a combination is awaited.
fn captured(vk: u32) {
    const ESC: u32 = 0x1B;
    const DELETE: u32 = 0x2E;
    let id = CAPTURE.get();
    let Some(Item { act: Act::Key(action, slot), .. }) = item(id) else { return CAPTURE.set(0) };
    if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
        return; // wait for the key itself
    }
    let down = |vk: i32| unsafe { GetKeyState(vk) < 0 };
    let (ctrl, alt, shift, meta) = (down(0x11), down(0x12), down(0x10), down(0x5B) || down(0x5C));
    let plain = !(ctrl || alt || shift || meta);
    if plain && vk == ESC {
        return capture(0);
    }
    let c = config();
    let mut keys = keys_of(&c, ACTIONS[action].1);
    if plain && matches!(vk, DELETE | 0x08) {
        if slot < keys.len() {
            keys.remove(slot);
        }
    } else {
        let Some(key) = key_name(vk) else {
            return note("Эта клавиша не подходит, попробуйте другую", true);
        };
        let text = key.len() == 1 || matches!(key.as_str(), "SPACE" | "BACKSPACE" | "TAB" | "HOME" | "END");
        if text && !(ctrl || alt || meta) {
            return note("Эта клавиша нужна для набора: добавьте Ctrl, Alt или Win", true);
        }
        let new = Hotkey { ctrl, shift, alt, meta, key };
        if let Some((other, _)) = c.hotkeys.iter().find(|h| h.1 == new) {
            let n = ACTIONS.iter().position(|a| a.1 == *other).unwrap_or(0);
            if n != action || keys.get(slot) != Some(&new.to_string()) {
                return note(&format!("{new} уже занято: «{}»", KEYS[n].0), true);
            }
        }
        match keys.get_mut(slot) {
            Some(k) => *k = new.to_string(),
            None => keys.push(new.to_string()),
        }
    }
    save("hotkeys", ACTIONS[action].0, &keys.join(", "));
    CAPTURE.set(0);
    let c = config();
    for slot in 0..2 {
        if let Some(h) = find(Act::Key(action, slot)) {
            set_text(h, &key_text(&c, action, slot));
        }
    }
}

// ---------------------------------------------------------------- events

fn open(path: PathBuf, with: Option<&str>) {
    let path = path.display().to_string();
    unsafe {
        match with {
            Some(program) => {
                let arg = format!("\"{path}\"");
                ShellExecuteW(null_mut(), null(), wide(program).as_ptr(), wide(&arg).as_ptr(), null(), 1)
            }
            None => ShellExecuteW(null_mut(), null(), wide(&path).as_ptr(), null(), null(), 1),
        };
    }
}

fn on_command(id: usize, code: usize) {
    const EN_CHANGE: usize = 0x300;
    const EN_KILLFOCUS: usize = 0x200;
    const LBN_SELCHANGE: usize = 1;
    match (id, code) {
        (ID_NAV, LBN_SELCHANGE) => {
            if let Some(n) = selected(child(ID_NAV)).filter(|n| *n != PAGE.get()) {
                show_page(n);
            }
            return;
        }
        (ID_PROBE, EN_CHANGE) => return answer(),
        // Enter in a field
        (1, 0) => {
            let focus = unsafe { GetFocus() };
            match item_of(focus).map(|i| i.act) {
                Some(Act::ProfileName) => create_profile(),
                Some(Act::AppName) => add_app(),
                Some(Act::Pairs) => save_pairs(),
                _ => {}
            }
            return;
        }
        // Esc
        (2, 0) => {
            unsafe { DestroyWindow(MAIN.get()) };
            return;
        }
        _ => {}
    }
    let Some(i) = item(id) else { return };
    if code == EN_KILLFOCUS && i.act == Act::Pairs && unsafe { SendMessageW(i.window, EM_GETMODIFY, 0, 0) } != 0 {
        unsafe { SendMessageW(i.window, EM_SETMODIFY, 0, 0) };
        return save_pairs();
    }
    if code == LBN_SELCHANGE {
        match i.act {
            Act::Apps => show_mode(),
            Act::Profiles => {
                let Some(name) = selected(i.window).and_then(|n| storage::profiles().get(n).cloned()) else { return };
                profile_result(storage::use_profile(&name), &format!("Выбран профиль «{name}»"));
            }
            _ => {}
        }
        return;
    }
    if code != 0 {
        return;
    }
    if CAPTURE.get() != 0 && CAPTURE.get() != id {
        capture(0);
    }
    match i.act {
        Act::Flag(key) => save("general", key, if is_checked(i.window) { "on" } else { "off" }),
        Act::Autostart => {
            let on = is_checked(i.window);
            if set_autostart(on) {
                note("Сохранено", false);
            } else {
                check(i.window, !on);
                note("Windows не дала изменить автозапуск", true);
            }
        }
        Act::Pair(..) => save_pairs(),
        Act::Mode(n) => set_mode(n),
        Act::AddApp => add_app(),
        Act::SaveWords => save_words(true),
        Act::Download => download(),
        Act::Forget => {
            if ask("Забыть все решения и слова, которые программа запомнила сама? Список «Ваши слова» останется.")
            {
                match storage::save_memory(&Memory::default()) {
                    Ok(()) => note("Выученное забыто", false),
                    Err(e) => note(&format!("Не получилось: {e}"), true),
                }
                ENGINE.with(|e| *e.borrow_mut() = None);
                changed();
            }
        }
        Act::Key(..) => capture(if CAPTURE.get() == id { 0 } else { id }),
        Act::CreateProfile => create_profile(),
        Act::DeleteProfile => delete_profile(),
        Act::Folder => {
            let _ = std::fs::create_dir_all(storage::dir());
            open(storage::dir(), None);
        }
        Act::File => {
            if let Ok(p) = storage::ensure_config() {
                open(p, Some("notepad.exe"));
            }
        }
        _ => {}
    }
}

fn download() {
    if DOWNLOADING.replace(true) {
        return;
    }
    note("Загрузка началась…", false);
    let window = MAIN.get() as usize;
    std::thread::spawn(move || {
        let post = |msg, w, l| unsafe { PostMessageW(window as Handle, msg, w, l) };
        let result = words::update(&storage::load_config(), |n| {
            post(PROGRESS, n, 0);
        });
        post(DOWNLOADED, 0, Box::into_raw(Box::new(result)) as isize);
    });
}

// ---------------------------------------------------------------- drawing

fn draw_button(d: &CustomDraw, i: &Item) {
    const FOCUS: u32 = 0x10;
    const HOT: u32 = 0x40;
    const PRESSED: u32 = 0x1;
    const CUES: u32 = 0x200;
    let l = look();
    let t = l.theme;
    let c = Canvas::new(d.dc, d.rect, t.back);
    let area = Rect::new(0, 0, d.rect.w(), d.rect.h());
    let hot = d.state & (HOT | PRESSED) != 0;
    let on = is_checked(i.window);
    let ring = (d.state & (FOCUS | CUES) == FOCUS | CUES).then_some((t.accent, l.px(2) as f32));
    let thin = l.dpi as f32 / 96.0;
    match i.act {
        Act::Flag(_) | Act::Autostart => {
            c.round(area, l.px(8), Some(if hot { t.hover } else { t.card }), ring);
            let (w, h) = (l.px(40), l.px(20));
            let knob = Rect::new(area.w() - w - l.px(16), (area.h() - h) / 2, w, h);
            let text = area.w() - w - l.px(44);
            c.text(&i.title, l.body, t.text, Rect::new(l.px(16), l.px(4), text, l.px(21)), SINGLE | VCENTER | ELLIPSIS);
            c.text(&i.note, l.small, t.dim, Rect::new(l.px(16), l.px(24), text, l.px(19)), SINGLE | VCENTER | ELLIPSIS);
            let gap = l.px(4);
            let size = h - 2 * gap;
            if on {
                c.round(knob, h / 2, Some(t.accent), None);
                c.dot(knob.right - gap - size, knob.top + gap, size, t.on_accent);
            } else {
                c.round(knob, h / 2, None, Some((t.off, 1.5 * thin)));
                c.dot(knob.left + gap, knob.top + gap, size, t.off);
            }
        }
        Act::Pair(..) | Act::Mode(_) => {
            let fill = if on { t.accent } else { [t.card, t.hover][hot as usize] };
            c.round(area, l.px(8), Some(fill), ring.or((!on).then_some((t.line, thin))));
            c.text(&i.title, l.body, if on { t.on_accent } else { t.text }, area, SINGLE | VCENTER | CENTER);
        }
        _ => {
            let waiting =
                matches!(i.act, Act::Key(..)) && CAPTURE.get() != 0 && item(CAPTURE.get()).is_some_and(|x| x.window == i.window);
            let line = if waiting { (t.accent, l.px(2) as f32) } else { (t.line, thin) };
            c.round(area, l.px(8), Some(if hot { t.hover } else { t.card }), ring.or(Some(line)));
            c.text(&text_of(i.window), l.body, if waiting { t.accent } else { t.text }, area, SINGLE | VCENTER | CENTER);
        }
    }
}

fn draw_row(d: &DrawItem) {
    const SELECTED: u32 = 1;
    if d.item == u32::MAX {
        return;
    }
    let l = look();
    let t = l.theme;
    let n = d.item as usize;
    let sel = d.state & SELECTED != 0;
    let nav = d.id as usize == ID_NAV;
    let back = if nav { t.card } else { t.field };
    let c = Canvas::new(d.dc, d.rect, back);
    let area = Rect::new(0, 0, d.rect.w(), d.rect.h());
    if sel {
        let r = Rect::new(l.px(2), l.px(2), area.w() - l.px(4), area.h() - l.px(4));
        c.round(r, l.px(6), Some(t.hover), None);
        c.round(Rect::new(l.px(2), area.h() / 2 - l.px(8), l.px(3), l.px(16)), l.px(1), Some(t.accent), None);
    }
    let left = SINGLE | VCENTER | ELLIPSIS;
    if nav {
        c.text(PAGES[n].2, ICONS.get(), if sel { t.accent } else { t.dim }, Rect::new(l.px(14), 0, l.px(24), area.h()), left);
        let font = if sel { l.bold } else { l.body };
        return c.text(PAGES[n].1, font, t.text, Rect::new(l.px(44), 0, area.w() - l.px(48), area.h()), left);
    }
    match item(d.id as usize).map(|i| i.act) {
        Some(Act::Apps) => APPS.with(|a| {
            let a = a.borrow();
            let Some(r) = a.get(n) else { return };
            let icon = l.px(24);
            let y = (area.h() - icon) / 2;
            if r.app.icon.is_null() {
                c.round(Rect::new(l.px(14), y, icon, icon), l.px(6), None, Some((t.line, l.dpi as f32 / 96.0)));
            } else {
                unsafe { DrawIconEx(c.dc, l.px(14), y, r.app.icon, icon, icon, 0, null_mut(), 3) };
            }
            let w = area.w() - l.px(50 + 170);
            c.text(&r.app.title, l.body, t.text, Rect::new(l.px(50), l.px(3), w, l.px(20)), left);
            let sub =
                if r.app.running { r.app.name.clone() } else { format!("{}, сейчас не запущена", r.app.name) };
            let sub = if r.app.name == "*" { "правило для всех, кого нет в списке" } else { &sub };
            c.text(sub, l.small, t.dim, Rect::new(l.px(50), l.px(21), w, l.px(18)), left);
            let (font, color) = if r.own.is_some() { (l.bold, t.accent) } else { (l.small, t.dim) };
            let right = Rect::new(area.w() - l.px(170), 0, l.px(156), area.h());
            c.text(mode_text(r.mode), font, color, right, SINGLE | VCENTER | RIGHT);
        }),
        Some(Act::Profiles) => {
            let all = storage::profiles();
            let Some(name) = all.get(n) else { return };
            let on = *name == storage::profile();
            let size = l.px(16);
            let (x, y) = (l.px(16), (area.h() - size) / 2);
            c.round(Rect::new(x, y, size, size), size, None, Some((if on { t.accent } else { t.off }, l.dpi as f32 / 64.0)));
            if on {
                c.dot(x + size / 4, y + size / 4, size / 2, t.accent);
            }
            let font = if on { l.bold } else { l.body };
            c.text(name, font, t.text, Rect::new(l.px(44), 0, area.w() - l.px(180), area.h()), left);
            if on {
                c.text(
                    "сейчас",
                    l.small,
                    t.dim,
                    Rect::new(area.w() - l.px(120), 0, l.px(106), area.h()),
                    SINGLE | VCENTER | RIGHT,
                );
            }
        }
        _ => {}
    }
}

fn paint(h: Handle) {
    let mut p: PaintStruct = unsafe { std::mem::zeroed() };
    let dc = unsafe { BeginPaint(h, &mut p) };
    {
        let l = look();
        let t = l.theme;
        let (w, bottom) = (l.px(WIDTH), l.px(HEIGHT));
        let c = Canvas::new(dc, Rect::new(0, 0, w, bottom), t.back);
        c.fill(Rect::new(0, 0, l.px(NAV), bottom), t.card);
        let thin = l.dpi as f32 / 96.0;
        c.text("Raskladka", l.bold, t.text, Rect::new(l.px(20), l.px(14), l.px(NAV - 30), l.px(24)), SINGLE | VCENTER);
        let y = l.px(HEIGHT - 52);
        c.text("Профиль", l.small, t.dim, Rect::new(l.px(20), y, l.px(NAV - 30), l.px(18)), SINGLE | VCENTER);
        let name = storage::profile();
        c.text(&name, l.body, t.text, Rect::new(l.px(20), y + l.px(18), l.px(NAV - 30), l.px(22)), SINGLE | VCENTER | ELLIPSIS);
        c.fill(Rect::new(l.px(LEFT), l.px(FOOTER), l.px(INNER), 1.max(thin as i32)), t.line);
        FRAMES.with(|f| {
            for r in f.borrow().iter().chain([&probe_frame(&l)]) {
                c.round(*r, l.px(8), Some(t.field), Some((t.line, thin)));
            }
        });
    }
    unsafe { EndPaint(h, &p) };
}

fn probe_frame(l: &Look) -> Rect {
    Rect::new(l.px(LEFT), l.px(FOOTER + 16), l.px(300), l.px(36))
}

/// Colours of the system's text controls.
fn color(dc: Handle, control: Handle) -> isize {
    let l = look();
    let t = l.theme;
    let (text, back, brush) = if control == child(ID_NAV) {
        (t.text, t.card, l.card)
    } else if control == child(ID_PROBE) {
        (t.text, t.field, l.field)
    } else if control == child(ID_NOTE) {
        (if NOTE_BAD.get() { t.bad } else { t.dim }, t.back, l.back)
    } else {
        match item_of(control).map(|i| i.act) {
            Some(Act::Dim | Act::ModeNote) => (t.dim, t.back, l.back),
            Some(Act::Label | Act::Title) => (t.text, t.back, l.back),
            Some(_) => (t.text, t.field, l.field),
            None => (t.text, t.back, l.back),
        }
    };
    unsafe {
        SetTextColor(dc, gdi(text));
        SetBkColor(dc, gdi(back));
    }
    brush as isize
}

/// Everything that depends on the theme and the scale.
fn build(h: Handle) {
    let (dpi, page) = (unsafe { GetDpiForWindow(h) }, PAGE.get());
    let typed = text_of(child(ID_PROBE));
    leave_page();
    for id in [ID_NAV, ID_PROBE, ID_ANSWER, ID_NOTE] {
        unsafe { DestroyWindow(child(id)) };
    }
    let l = Rc::new(Look::new(dpi));
    dress(h, l.theme.dark, false);
    LOOK.with(|x| *x.borrow_mut() = Some(l.clone()));
    let font = |face: &str| unsafe { CreateFontW(-l.px(16), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr()) };
    let old = ICONS.replace(font("Segoe MDL2 Assets"));
    unsafe { DeleteObject(old) };
    let nav = make("LISTBOX", "", LIST & !VSCROLL, Rect::new(8, 50, NAV - 16, 9 * 40 + 4), ID_NAV, l.body);
    const LB_SETITEMHEIGHT: u32 = 0x1A0;
    unsafe { SendMessageW(nav, LB_SETITEMHEIGHT, 0, l.px(40) as isize) };
    fill(nav, &PAGES.map(|p| p.1.to_string()), page);
    make("STATIC", "", 0x80, Rect::new(LEFT, NOTE_Y, INNER, 20), ID_NOTE, l.small);
    let probe = make("EDIT", &typed, TABSTOP | AUTO_HSCROLL, Rect::new(LEFT + 10, FOOTER + 24, 280, 22), ID_PROBE, l.body);
    const EM_SETCUEBANNER: u32 = 0x1501;
    unsafe { SendMessageW(probe, EM_SETCUEBANNER, 1, wide("Проверьте: ghbdtn, rfr ltkf?").as_ptr() as isize) };
    make("STATIC", "", 0x80 | 0x4000, Rect::new(LEFT + 312, FOOTER + 24, INNER - 312, 22), ID_ANSWER, l.body);
    show_page(page);
    answer();
}

unsafe extern "system" fn on_message(h: Handle, msg: u32, w: usize, l: isize) -> isize {
    const WM_DESTROY: u32 = 0x02;
    const WM_ACTIVATE: u32 = 0x06;
    const WM_PAINT: u32 = 0x0F;
    const WM_ERASEBKGND: u32 = 0x14;
    const WM_SETTINGCHANGE: u32 = 0x1A;
    const WM_DRAWITEM: u32 = 0x2B;
    const WM_NOTIFY: u32 = 0x4E;
    const WM_COMMAND: u32 = 0x111;
    const WM_DPICHANGED: u32 = 0x2E0;
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_COMMAND => on_command(w & 0xFFFF, w >> 16 & 0xFFFF),
        WM_NOTIFY => {
            const NM_CUSTOMDRAW: i32 = -12;
            const SKIP_DEFAULT: isize = 4;
            let n = &*(l as *const NotifyHeader);
            if n.code == NM_CUSTOMDRAW {
                let d = &*(l as *const CustomDraw);
                if let Some(i) = item(n.id) {
                    // Comes before erasing, and nothing else is needed.
                    draw_button(d, &i);
                    return SKIP_DEFAULT;
                }
            }
        }
        WM_DRAWITEM => draw_row(&*(l as *const DrawItem)),
        // Edit, listbox, static
        0x133 | 0x134 | 0x138 => return color(w as Handle, l as Handle),
        // Somebody changed the settings elsewhere, say, in the tray menu.
        WM_ACTIVATE if w & 0xFFFF != 0 && !MAIN.get().is_null() => {
            if STAMP.replace(storage::stamp()) != storage::stamp() {
                CONFIG.with(|c| *c.borrow_mut() = None);
                ENGINE.with(|e| *e.borrow_mut() = None);
                show_page(PAGE.get());
                answer();
            }
        }
        WM_SETTINGCHANGE if system_theme().dark != look().theme.dark => build(h),
        WM_DPICHANGED => {
            let r = &*(l as *const Rect);
            SetWindowPos(h, null_mut(), r.left, r.top, r.w(), r.h(), 0x14);
            build(h);
        }
        PROGRESS => note(&format!("Загружено слов: {w}…"), false),
        DOWNLOADED => {
            DOWNLOADING.set(false);
            let result = *Box::from_raw(l as *mut Result<usize, String>);
            changed();
            if PAGES[PAGE.get()].0 == "words" {
                show_page(PAGE.get());
            }
            match result {
                Ok(n) => note(&format!("Готово, слов сленга: {n}. Они уже работают."), false),
                Err(e) => note(&format!("Словарь не обновлён: {e}"), true),
            }
        }
        SHOW_PAGE => {
            if w < PAGES.len() {
                show_page(w);
            }
        }
        WM_DESTROY => {
            save_words(false);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

pub fn run(page: &str) -> Result<(), String> {
    const STYLE: u32 = 0x00C0_0000 | 0x0008_0000 | 0x0002_0000 | 0x0200_0000;
    let page = match page {
        "" => 0,
        name => PAGES.iter().position(|p| p.0 == name).ok_or(format!("нет страницы «{name}»"))?,
    };
    unsafe {
        let class = window_class("RaskladkaSettings");
        let open = FindWindowW(class.as_ptr(), null());
        if !open.is_null() {
            const RESTORE: i32 = 9;
            if IsIconic(open) != 0 {
                ShowWindow(open, RESTORE);
            }
            SetForegroundWindow(open);
            PostMessageW(open, SHOW_PAGE, page, 0);
            return Ok(());
        }
        let module = GetModuleHandleW(null());
        let icon = |size| LoadImageW(module, 1, 1, size, size, 0);
        let c = WndClass {
            style: 0,
            proc_: on_message,
            extra: [0; 2],
            instance: module,
            icon: icon(32),
            cursor: LoadCursorW(null_mut(), 32512),
            background: null_mut(),
            menu: null(),
            name: class.as_ptr(),
        };
        RegisterClassW(&c);
        PAGE.set(page);
        STAMP.set(storage::stamp());
        LOOK.with(|l| *l.borrow_mut() = Some(Rc::new(Look::new(GetDpiForSystem()))));

        // In the middle of the monitor with the cursor.
        let mut p = Point::default();
        GetCursorPos(&mut p);
        let mut m: MonitorInfo = std::mem::zeroed();
        m.size = std::mem::size_of::<MonitorInfo>() as u32;
        GetMonitorInfoW(MonitorFromPoint(p, 2), &mut m);
        let title = wide("Raskladka: настройки");
        let h = CreateWindowExW(
            0x1_0000,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            m.work.left,
            m.work.top,
            100,
            100,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if h.is_null() {
            return Err(format!("CreateWindowEx: ошибка {}", GetLastError()));
        }
        let dpi = GetDpiForWindow(h) as i32;
        let mut r = Rect::new(0, 0, WIDTH * dpi / 96, HEIGHT * dpi / 96);
        AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0x1_0000, dpi as u32);
        let x = m.work.left + (m.work.w() - r.w()).max(0) / 2;
        let y = m.work.top + (m.work.h() - r.h()).max(0) / 2;
        SetWindowPos(h, null_mut(), x, y, r.w(), r.h(), 0x14);
        const WM_SETICON: u32 = 0x80;
        SendMessageW(h, WM_SETICON, 0, icon(16 * dpi / 96) as isize);
        SendMessageW(h, WM_SETICON, 1, icon(32 * dpi / 96) as isize);
        MAIN.set(h);
        build(h);
        ShowWindow(h, 5);
        SetForegroundWindow(h);
        SetFocus(child(ID_NAV));
        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if CAPTURE.get() != 0 && matches!(m.message, 0x100 | 0x104) {
                captured(m.wparam as u32);
                continue;
            }
            if IsDialogMessageW(h, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    Ok(())
}
