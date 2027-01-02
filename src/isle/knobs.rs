//! Настройки одним списком. Каждая строка описана один раз в `KNOBS`, и по этому списку рисуются страницы разделов,
//! поиск и «что выбрано сейчас»: новая строка сразу и стоит на своём месте, и находится.
//! Что делают нажатия, написано в `options.rs`.
use super::launch::fits;
use super::pops::lines;
use super::rest::Rest;
use super::ui::{fade, say, Key, Kind, Part, Roller, Skin, NEW, PLAIN};
use super::*;
use crate::field::Field;
use crate::lang::L;
use crate::paint::{mix, r, Align, R, S, TEXT};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_RETURN};

const SMALL: S = TEXT.size(110);
/// Строка с подсказкой и без неё.
const TALL: f32 = 40.0;
const LOW: f32 = 31.0;
/// Раздел: при такой высоте под последним видно «Язык», а не обрезок от него, и понятно, что список едет.
const PART: f32 = 29.0;
/// Просвет, который отделяет общее от разделов, и место под последней строкой.
const GAP: f32 = 11.0;
const FOOT: f32 = 14.0;

/// Поле поиска вместе с просветом под ним.
const FIND: f32 = 42.0;
/// Сколько секунд светится строка, к которой привёл поиск.
const GLOW: f32 = 1.6;
/// Дело на потом: мигнуть кареткой.
pub(super) const BLINK: u8 = 1;

/// Слова и яркие ли они.
type Word = (String, bool);

enum How {
    /// Ведёт на страницу: куда, значок раздела с его цветом и что там выбрано сейчас.
    Go(Tab, &'static str, C, fn(&Isle) -> Word),
    Flip(fn(&Isle) -> bool),
    Pick(&'static [L], fn(&Isle) -> usize),
    /// Цвета точками.
    Dots(fn(&Isle) -> (Vec<C>, usize)),
    /// Кнопка и слова на ней.
    Push(fn(&Isle) -> Word),
    /// Рисует себя сама, известна только высота.
    Own(f32),
}
use How::*;

struct Knob {
    key: &'static str,
    /// На какой странице стоит.
    at: Tab,
    name: L,
    /// Пусто: и так понятно. Меняется по ходу дела: см. `knob_hint`.
    hint: L,
    /// По каким ещё словам искать, через черту. Маленькими буквами, «ё» как «е».
    also: &'static str,
    how: How,
    /// Когда строка к месту.
    seen: fn(&Isle) -> bool,
}

const fn knob(key: &'static str, at: Tab, name: L, hint: L, also: &'static str, how: How) -> Knob {
    Knob { key, at, name, hint, also, how, seen: |_| true }
}

const NONE: L = L("", "");
const BRUSH: &str = "M19.500 4.500 11 13M9.500 13.500a3 3 0 0 1 3 3c0 2.500-2.500 3.500-7.500 3 1.500-1 1.500-1.500 1.500-3a3 3 0 0 1 3-3z";
const PAW: &str = "O7 11 1.600O10.500 7.500 1.600O14.500 7.500 1.600O17.500 11 1.600M12 12c2.500 0 4.500 2.500 4 4.500-.500 2-2.500 1.500-4 1.500-1.500 0-3.500.500-4-1.500-.500-2 1.500-4.500 4-4.500z";
const PIC: &str = "Q4 5 16 14 2.500M4 16l5-5 5 5 2.500-2.500L20 17O15.500 9 1.300";
const PILL: &str = "Q3 8.500 18 8 4M7.500 12.500h.01M12 12.500h.01M16.500 12.500h.01";
const BELL: &str = "M6 10a6 6 0 0 1 12 0c0 5 2 6 2 7H4c0-1 2-2 2-7M10 20.500h4";
const APPS: &str = "Q4 4 6.500 6.500 2Q13.500 4 6.500 6.500 2Q4 13.500 6.500 6.500 2M16.750 14v5.500M14 16.750h5.500";
const FRESH: &str = "M19 12a7 7 0 1 1-2-4.900L19.500 9.500M19.500 5v4.500H15";
pub(super) const NEXT: &str = "M9.500 6l6 6-6 6";

static KNOBS: [Knob; 58] = [
    // первая страница: разделы, а под ними то, что ни к какому разделу не относится
    knob("to", Tab::Settings, L("Вид", "Look"), NONE, "внешний вид|тема|оформление|цвет|appearance|theme|style", Go(Tab::Look, BRUSH, 0x6ea8ffff, |i| {
        let form = if i.look.notch { t!("Вырез", "Notch") } else { t!("Капсула", "Capsule") };
        (if i.resting() == Rest::Full { form.into() } else { format!("{form} · {}", i.rest_name()) }, false)
    })),
    knob("to", Tab::Settings, L("Питомец", "Pet"), NONE, "зверь|кот|лиса|пингвин|призрак|наряд|мяч|гуляет|рабочий стол|cat|fox|penguin|ghost|outfit|ball|walk|desktop", Go(Tab::Pet, PAW, 0xff8fb6ff, |i| {
        (if i.pet_on { pet::who(&i.pet.id).0 } else { t!("Спрятан", "Hidden") }.into(), false)
    })),
    knob("to", Tab::Settings, L("Обои", "Wallpaper"), NONE, "живые обои|фон|заставка|горы|лес|город|созвездия|волны|background|mountains|forest|city|waves|stars", Go(Tab::Wall, PIC, 0xb39bffff, |i| {
        (match i.wall_at() { 0 => "Windows", n => options::WALLS[n].1.t() }.into(), false)
    })),
    knob("to", Tab::Settings, L("Панель внизу", "Bottom bar"), NONE, "док|панель задач|нижняя панель|dock|taskbar", Go(Tab::Dock, PILL, 0x3fcfc0ff, |i| (BARS[i.bar_at()].t().into(), false))),
    knob("to", Tab::Settings, L("Уведомления и события", "Notifications and events"), NONE, "плашки|сообщения|banners|messages|alerts", Go(Tab::Alerts, BELL, 0xffb04dff, |i| {
        let on = [i.flag("notes", true) && i.has("notes"), i.has("events"), i.flag("track", true), i.rain_on()].into_iter().filter(|v| *v).count();
        // про дождь без погоды и строки нет
        let all = 3 + i.sky_on() as usize;
        (if on == 0 { t!("Выключены", "Off").into() } else if on == all { t!("Все", "All").into() } else { f!("{on} из {all}", "{on} of {all}") }, false)
    })),
    knob("to", Tab::Settings, L("Модули", "Modules"), NONE, "части|компоненты|добавить|убрать|отключить лишнее|parts|add|remove|disable", Go(Tab::Mods, APPS, 0x3ddc75ff, |i| {
        let (on, all) = i.mods_count();
        (f!("{on} из {all}", "{on} of {all}"), false)
    })),
    knob("to", Tab::Settings, L("Обновления и отчёты", "Updates and reports"), NONE, "версия|обновиться|ошибка|сбой|version|bug|crash|log", Go(Tab::Report, FRESH, 0x9fb4d8ff, |i| {
        let (t, new) = i.update_label();
        (if new { t } else { crate::update::VERSION.into() }, new)
    })),
    knob("lang", Tab::Settings, L("Язык", "Language"), L("Windows: как в системе", "Windows: same as the system"), "русский|английский|english|russian|перевод|translation", Pick(&[L("Windows", "Windows"), L("Русский", "Русский"), L("English", "English")], |i| {
        options::LANGS.iter().position(|l| i.pref("lang") == *l).unwrap_or(0)
    })),
    knob("auto", Tab::Settings, L("Запускать вместе с Windows", "Start with Windows"), NONE, "автозапуск|автозагрузка|запуск|при включении|startup|autostart|launch", Flip(|i| i.opts.auto)),
    knob("meet", Tab::Settings, L("Знакомство", "Introduction"), L("Что умеет островок и как с ним быть", "What the island does and how to use it"), "что умеет|подсказки|обучение|с чего начать|помощь|help|tour|guide|tutorial|welcome", Push(|_| (t!("Показать", "Show").into(), false))),
    knob("quit", Tab::Settings, L("Выключить островок", "Turn the island off"), NONE, "выход|выйти|закрыть|остановить|quit|exit|close|stop", Push(|_| (t!("Выход", "Quit").into(), false))),
    // «Вид»
    knob("to", Tab::Look, L("Темы", "Themes"), L("Обои, цвета и форма одним нажатием", "Wallpaper, colors and shape in one click"), "тема|темы|готовый вид|профили|наборы|themes|presets|profiles", Go(Tab::Sets, "", 0, |i| {
        (i.looks_worn().map_or(t!("Свой вид", "Your own").into(), |n| i.looks_name(n)), false)
    })),
    knob("rest", Tab::Look, L("В покое", "At rest"), NONE, "скрыть островок|спрятать|капелька|часы|только питомец|невидимый|hide|drop|clock|invisible", Own(82.0)),
    Knob { seen: |i| i.has("words"), ..knob("words.rest", Tab::Look, L("Слова песни в покое", "Lyrics at rest"), L("Строка рядом с часами, пока играет музыка", "A line by the clock while music plays"), "текст песни|караоке|строка|lyrics|karaoke", Flip(|i| i.flag("words.rest", false))) },
    knob("bg", Tab::Look, L("Цвет островка", "Island color"), NONE, "фон|черный|прозрачный|стекло|от обоев|background|black|glass|transparent|colour", Dots(|i| {
        let mut all = BG.to_vec();
        all.push(i.paints().deep);
        (all, Isle::chosen(&i.whole("look"), "bg", AUTO + 1, 0))
    })),
    knob("acc", Tab::Look, L("Цвет кнопок", "Button color"), NONE, "акцент|переключатели|зеленый|синий|accent|switches|green|blue|colour", Dots(|i| {
        let mut all = ACC.to_vec();
        all.push(i.paints().acc);
        (all, Isle::chosen(&i.whole("look"), "acc", AUTO + 1, 0))
    })),
    knob("size", Tab::Look, L("Размер", "Size"), NONE, "крупнее|больше|масштаб|мелко|bigger|scale|zoom|large", Pick(&[L("Обычный", "Normal"), L("Больше", "Bigger"), L("Большой", "Large")], |i| Isle::chosen(&i.whole("look"), "size", 3, 0))),
    knob("open.size", Tab::Look, L("Раскрытая панель", "Open panel"), L("Дом и настройки", "Home and settings"), "размер раскрыть|ширина открытого|высота|open size|expanded panel", Pick(&[L("Авто", "Auto"), L("Шире", "Wide"), L("Большая", "Large")], Isle::open_size_at)),
    knob("rest.width", Tab::Look, L("Ширина в покое", "Idle width"), L("Для режима «Часы»", "For Clock mode"), "расширить|ширина|шире|авто|капсула шире|width|wide|expand|auto width", Pick(&[L("Авто", "Auto"), L("Шире", "Wide"), L("Макс.", "Wider")], Isle::rest_width_at)),
    knob("form", Tab::Look, L("Форма", "Shape"), L("Вырез прирастает к краю экрана", "A notch grows out of the screen edge"), "вырез|капсула|челка|notch|capsule", Pick(&[L("Капсула", "Capsule"), L("Вырез", "Notch")], |i| Isle::chosen(&i.whole("look"), "form", 2, 0))),
    knob("round", Tab::Look, L("Углы", "Corners"), NONE, "скругление|круглые|острые|rounded|sharp", Pick(&[L("Круглые", "Round"), L("Мягкие", "Soft")], |i| Isle::chosen(&i.whole("look"), "round", 2, 0))),
    knob("light", Tab::Look, L("Свет под мышкой", "Glow under cursor"), L("Пятно идёт за курсором", "It follows the cursor"), "блик|подсветка|свечение|курсор|highlight|light", Pick(&[L("Нет", "None"), L("Слабый", "Faint"), L("Яркий", "Bright")], |i| Isle::chosen(&i.whole("look"), "light", 3, 1))),
    knob("move", Tab::Look, L("Движение", "Motion"), L("Насколько всё пружинит", "How springy it feels"), "анимации|пружина|плавность|скорость|animation|spring|smooth|speed", Pick(&[L("Ровное", "Smooth"), L("Живое", "Lively"), L("Упругое", "Springy")], |i| Isle::chosen(&i.whole("look"), "move", 3, 1))),
    knob("to", Tab::Look, L("Кружки", "Rings"), NONE, "кольца|процессор|память|температура|видеокарта|датчики|заряд|обзор|скорость сети|cpu|memory|temperature|gpu|sensors|gauges|battery|overview|network speed", Go(Tab::Rings, "", 0, |i| {
        (i.shown_rings().into_iter().map(|id| ui::gauge_name(id).0).collect::<Vec<_>>().join(", "), false)
    })),
    knob("style", Tab::Look, L("Весь вид одним файлом", "The whole look in one file"), L("Цвета, форма, питомец и обои", "Colors, shape, pet and wallpaper"), "поделиться|отдать другу|экспорт|share|export|friend", Push(|_| (t!("Отдать другу", "Share").into(), false))),
    // «Темы»
    knob("set", Tab::Sets, L("Готовые и свои темы", "Ready and saved themes"), NONE, "сохранить вид|ночной город|туманный лес|закат в горах|глубина|дождливый вечер|северное сияние|млечный путь|нуар|в такт музыке|чистый лист|save look", Own(0.0)),
    knob("dusk", Tab::Sets, L("Вечером другая тема", "Another theme in the evening"), L("Меняется сама после заката и утром", "It changes by itself at sunset and at sunrise"), "закат|ночь|по расписанию|днем и ночью|sunset|night|schedule|auto", Flip(Isle::dusk_on)),
    Knob { seen: Isle::dusk_on, ..knob("dusk.pair", Tab::Sets, NONE, NONE, "", Own(92.0)) },
    // «Обои»
    knob("wall", Tab::Wall, L("Живые обои", "Live wallpaper"), NONE, "фон|заставка|горы|лес|город|созвездия|волны|сияние|глубина|медузы|дождь|неоновый горизонт|ретро|свои|своя картинка|фото|видео|гифка|background|mountains|forest|city|waves|stars|aurora|jellyfish|rain|neon horizon|retro|custom|photo|picture|video|gif", Own(322.0)),
    Knob { seen: |i| i.wall_at() == options::OWN, ..knob("fit", Tab::Wall, L("Кадр", "Fit"), L("Заполняет весь экран", "It fills the whole screen"), "обрезать|растянуть|целиком|на весь экран|размер картинки|crop|stretch|fill|whole", Pick(&[L("Обрезать", "Crop"), L("Целиком", "Whole")], |i| (i.whole("wall")["fit"] == 1) as usize)) },
    Knob { seen: |i| ours(i), ..knob("tone", Tab::Wall, L("Оттенок обоев", "Wallpaper tint"), NONE, "цвет обоев|по часам|закат|ночь|обложка|color|sunset|night|colour|album cover", Dots(|i| {
        // последние две точки: небо по часам и обложка песни
        let mut all = options::TONES.to_vec();
        all.extend([i.sky(), i.hue.unwrap_or(0xe8a0c8ff)]);
        (all, Isle::chosen(&i.whole("wall"), "tone", ALL, 0))
    })) },
    Knob { seen: |i| ours(i) && i.whole("wall")["calm"] != true, ..knob("beat", Tab::Wall, L("Под музыку", "Move to music"), L("Звук не записывается", "Sound is never recorded"), "музыка|эквалайзер|визуализатор|ритм|бас|звук|music|visualizer|equalizer|beat|bass", Flip(|i| i.whole("wall")["beat"] != false)) },
    // картинка, которая стоит целиком, и так не двигается
    Knob { seen: |i| ours(i) || i.wall_at() == options::OWN && (i.own_film() || i.whole("wall")["fit"] != 1), ..knob("calm", Tab::Wall, L("Движение обоев", "Wallpaper motion"), L("Двигаются всегда", "They always move"), "анимация|остановить|тихо|animation|stop|still", Pick(&[L("Тихо", "Calm"), L("Живо", "Lively")], |i| (i.whole("wall")["calm"] != true) as usize)) },
    // «Панель внизу»
    knob("bar", Tab::Dock, L("Что внизу экрана", "At the bottom"), L("Обычная панель задач", "The usual taskbar"), "док|панель задач|убрать панель|dock|taskbar|hide taskbar", Pick(&BARS, |i| i.bar_at())),
    knob("win", Tab::Dock, L("Клавиша Win открывает наш «Пуск»", "Win key opens our Start"), L("Вместо меню «Пуск» Windows", "Instead of the Windows Start menu"), "кнопка пуск|меню пуск|start menu|windows key", Flip(|i| i.flag("win", false))),
    Knob { seen: docked, ..knob("hide", Tab::Dock, L("Прятать док", "Hide the dock"), NONE, "скрывать панель|автоскрытие|место внизу|autohide|hide", Flip(|i| i.whole("dock")["hide"] == true)) },
    Knob { seen: docked, ..knob("pour", Tab::Dock, L("Окна утекают в док", "Windows pour into the dock"), L("Свёрнутое стекает в свой значок", "A minimized one flows into its icon"), "сворачивание|свернуть|анимация|джинн|minimize|genie|animation", Flip(|i| i.whole("dock")["pour"] != false)) },
    Knob { seen: docked, ..knob("tall", Tab::Dock, L("Размер дока", "Dock size"), NONE, "крупные значки|мелкие значки|big icons|small icons|scale", Pick(&[L("Малый", "Small"), L("Средний", "Medium"), L("Большой", "Large")], |i| Isle::chosen(&i.whole("dock"), "size", 3, 1))) },
    Knob { seen: docked, ..knob("grow", Tab::Dock, L("Увеличение", "Magnify"), L("Значки растут под курсором", "Icons grow under the cursor"), "волна|лупа|zoom|magnification", Pick(&[L("Нет", "None"), L("Немного", "A little"), L("Сильное", "Strong")], |i| Isle::chosen(&i.whole("dock"), "grow", 3, 2))) },
    Knob { seen: docked, ..knob("shape", Tab::Dock, L("Форма значков", "Icon shape"), L("Плитка: все одинаковые", "Tile: all of them alike"), "плитки|иконки|tiles|icons", Pick(&[L("Своя", "Own"), L("Плитка", "Tile")], |i| (i.whole("dock")["shape"] == "even" || i.paint_at() > 0) as usize)) },
    Knob { seen: docked, ..knob("paint", Tab::Dock, L("Цвет значков", "Icon colors"), L("Одинаковые, как на телефоне", "Matching, like on a phone"), "тема значков|одноцветные|прозрачные|стекло|айфон|monochrome|tinted|clear|glass|iphone", Pick(&[L("Свои", "Own"), L("Один", "Single"), L("Стекло", "Glass")], |i| i.paint_at())) },
    Knob { seen: docked, ..knob("tray", Tab::Dock, L("Программы в фоне", "Background apps"), L("За стрелкой у часов", "Behind the arrow by the clock"), "трей|значки у часов|tray|hidden icons", Pick(&[L("Стрелка", "Arrow"), L("В доке", "In the dock")], |i| (i.whole("dock")["tray"] == "dock") as usize)) },
    Knob { seen: docked, ..knob("live", Tab::Dock, L("Метки на значках", "Badges on icons"), L("Счётчики и ход загрузки", "Counters and download progress"), "непрочитанные|число|unread|progress", Flip(|i| i.whole("dock")["live"] != false)) },
    Knob { seen: docked, ..knob("contrast-marks", Tab::Dock, L("Контрастные индикаторы окон", "Contrast window markers"), L("Крупнее и с чётким контуром", "Larger, with a clear outline"), "контраст|индикаторы|активное окно|свернутые окна|contrast|accessibility|window markers|running apps", Flip(|i| i.whole("dock")["contrast-marks"] == true)) },
    Knob { seen: docked, ..knob("load", Tab::Dock, L("Папка «Загрузки» в доке", "Downloads in the dock"), NONE, "скачанное|папки в доке|folder", Flip(|i| i.stacks().iter().any(|k| k == options::LOADS))) },
    // снег только с середины декабря до середины января
    Knob { seen: |i| docked(i) && snowy(&i.time()), ..knob("snow", Tab::Dock, L("Снег на доке", "Snow on the dock"), NONE, "новый год|гирлянда|праздник|зима|christmas|lights|winter", Flip(|i| i.whole("dock")["snow"] != false)) },
    Knob { seen: |i| !docked(i), ..knob("dockless", Tab::Dock, NONE, NONE, "", Own(24.0)) },
    // «Уведомления и события»
    knob("notes", Tab::Alerts, L("Уведомления", "Notifications"), L("Плашки программ и самой Windows", "Banners from apps and from Windows"), "сообщения|плашки|messages|banners", Flip(|i| i.flag("notes", true) && i.has("notes"))),
    knob("events", Tab::Alerts, L("Живые события", "Live events"), L("Загрузки, копирование, звонки, микрофон", "Downloads, copying, calls, microphone"), "звонок|скачивание|копирование файлов|call|download|copy", Flip(|i| i.has("events"))),
    knob("track", Tab::Alerts, L("Новая песня", "New song"), L("Название и обложка на пару секунд", "Its name and cover for a couple of seconds"), "треки|музыка|трек|track|music", Flip(|i| i.flag("track", true))),
    Knob { seen: Isle::sky_on, ..knob("rain", Tab::Alerts, L("Скоро дождь", "Rain ahead"), L("За полчаса до дождя, снега или грозы", "Half an hour before rain, snow or a storm"), "погода|осадки|снег|гроза|зонт|weather|snow|storm|umbrella", Flip(|i| i.flag("rain", true))) },
    // «Обновления и отчёты»
    knob("upd", Tab::Report, L("Обновляться без вопросов", "Update without asking"), L("Пока вас нет или сразу после включения", "While you are away or right after startup"), "автообновление|сам|auto update", Flip(|i| i.flag("upd", true))),
    knob("update", Tab::Report, L("Проверить обновления", "Check for updates"), NONE, "версия|новая версия|обновить|version|new version|update", Push(|i| {
        let (t, new) = i.update_label();
        (if t == options::UPDATES.t() { t!("Проверить", "Check").into() } else { t }, new)
    })),
    knob("to", Tab::Report, L("История улучшений", "Release history"), L("Что нового в каждой версии", "What changed in each version"), "что нового|история версий|список изменений|нововведения|changelog|release notes|what is new", Go(Tab::History, "", 0, |_| (String::new(), false))),
    Knob { seen: |i| i.opts.can, ..knob("share", Tab::Report, L("Отправлять отчёт автору", "Send reports to the author"), L("Раз в день и не во время игры", "Once a day and never while you play"), "телеметрия|статистика|ошибки|telemetry|statistics|errors", Flip(|i| i.flag("share", false))) },
    Knob { seen: |i| i.opts.can && i.flag("share", false), ..knob("more", Tab::Report, L("Подробный отчёт", "Detailed report"), L("Ещё и USB, экраны, нажатия на островок", "Also USB, displays, clicks on the island"), "телеметрия|telemetry", Flip(|i| i.flag("share-more", false))) },
    knob("report", Tab::Report, L("Отчёт файлом", "Report as a file"), L("Железо, плавность, нагрузка, сбои", "Hardware, smoothness, load, crashes"), "журнал|ошибка|сбой|поддержка|log|error|crash|support", Push(|i| {
        (i.opts.report.unwrap_or(if i.has("shelf") { t!("Положить на полку", "Put on the shelf") } else { t!("Показать файл", "Show the file") }).into(), false)
    })),
    knob("about", Tab::Report, NONE, NONE, "", Own(42.0)),
];

/// Что внизу экрана: по порядку `options::BARS`.
const BARS: [L; 3] = [L("Windows", "Windows"), L("Нет", "None"), L("Док", "Dock")];

/// Стоят обои, которые рисуем сами: у своей картинки ни оттенка, ни музыки нет.
fn ours(i: &Isle) -> bool {
    (1..options::OWN).contains(&i.wall_at())
}

fn docked(i: &Isle) -> bool {
    i.bar_mode() == "dock"
}

fn snowy(t: &Moment) -> bool {
    t.month == 12 && t.day >= 15 || t.month == 1 && t.day <= 14
}

#[cfg(test)]
pub(super) fn has(key: &str) -> bool {
    KNOBS.iter().any(|k| k.key == key)
}

/// Страница собрана из строк `KNOBS`.
pub(super) fn listed(t: Tab) -> bool {
    matches!(t, Tab::Settings | Tab::Look | Tab::Wall | Tab::Dock | Tab::Alerts | Tab::Report | Tab::Sets)
}

/// Что нашлось: строка настроек или модуль по его номеру.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Knob(usize),
    Mod(usize),
}

#[derive(Default)]
pub struct Knobs {
    rolls: [Roller; TABS.len()],
    /// Когда открыли страницу: строки появляются одна за другой.
    since: f64,
    field: Field,
    /// Клавиатура у поля поиска.
    held: bool,
    found: Vec<Hit>,
    /// Строка, к которой привёл поиск, и когда.
    mark: Option<(usize, f64)>,
}

impl Knob {
    fn tall(&self) -> f32 {
        match self.how {
            Own(h) => h,
            Go(to, ..) if self.at == Tab::Settings && to != Tab::Settings => PART,
            _ if self.key == "update" || self.key == "hide" || !self.hint.is_empty() => TALL,
            _ => LOW,
        }
    }

    /// Просвет над строкой.
    fn gap(&self) -> f32 {
        if matches!(self.key, "lang" | "quit") { GAP } else { 0.0 }
    }
}

impl Isle {
    /// Строки страницы: номер в `KNOBS`, место от начала списка и высота. Второе: высота всего списка.
    fn knob_rows(&self, t: Tab) -> (Vec<(usize, f32, f32)>, f32) {
        let mut y = 0.0;
        let list = KNOBS.iter().enumerate().filter(|(_, k)| k.at == t && (k.seen)(self)).map(|(n, k)| {
            // тем столько, сколько человек сохранил
            let (at, h) = (y + k.gap(), if k.key == "set" { self.looks_tall() } else { k.tall() });
            y = at + h;
            (n, at, h)
        });
        (list.collect(), y)
    }

    fn knob_seeking(&self) -> bool {
        !self.knobs.field.text.is_empty()
    }

    /// Высота страницы без шапки.
    pub(super) fn knobs_tall(&self, t: Tab) -> f32 {
        let most = self.open_list_limit();
        if t == Tab::Settings { most } else { (self.knob_rows(t).1 + FOOT).min(most) }
    }

    /// Высота списка и окошка, в котором он ездит.
    fn knobs_span(&self, t: Tab) -> (f32, f32) {
        let view = self.knobs_tall(t) - if t == Tab::Settings { FIND } else if t == Tab::Sets { self.looks_back() } else { 0.0 };
        let all = if t == Tab::Settings && self.knob_seeking() { self.knobs.found.iter().map(|h| self.found_tall(*h)).sum() } else { self.knob_rows(t).1 };
        (all + FOOT, view)
    }

    fn found_tall(&self, h: Hit) -> f32 {
        match h {
            Hit::Knob(n) if matches!(KNOBS[n].how, Own(_)) => TALL,
            Hit::Knob(n) => KNOBS[n].tall().max(TALL),
            Hit::Mod(_) => mods::ROW,
        }
    }

    /// Страницу открыли. `back`: вернулись на неё, список стоит там же, где стоял.
    pub(super) fn knobs_open(&mut self, t: Tab, back: bool) {
        if !back {
            self.knobs.rolls[t as usize].home();
            self.knobs.since = self.now;
        }
        self.knobs.mark = None;
        if t == Tab::Sets {
            self.looks_open();
        }
    }

    /// Прокрутить открытую страницу так, чтобы было видно от `from` до `to`.
    pub(super) fn knobs_reveal(&mut self, from: f32, to: f32) {
        let (all, view) = self.knobs_span(self.tab);
        let roll = &mut self.knobs.rolls[self.tab as usize];
        roll.fit(all - view);
        roll.reveal(from, to, view);
    }

    /// Открыть страницу строки `n` и показать, где она там.
    pub(super) fn knob_lead(&mut self, n: usize) {
        let t = KNOBS[n].at;
        self.show(t);
        if let Some((_, y, h)) = self.knob_rows(t).0.into_iter().find(|k| k.0 == n) {
            let (all, view) = self.knobs_span(t);
            let roll = &mut self.knobs.rolls[t as usize];
            roll.fit(all - view);
            roll.reveal(y, y + h + FOOT, view);
            self.knobs.mark = Some((n, self.now));
        }
    }

    pub(super) fn knobs_step(&mut self, dt: f32) -> bool {
        if self.scene != Open || !listed(self.tab) {
            return false;
        }
        let (all, view) = self.knobs_span(self.tab);
        let roll = &mut self.knobs.rolls[self.tab as usize];
        roll.fit(all - view);
        self.knobs.mark = self.knobs.mark.filter(|m| self.now < m.1 + GLOW as f64);
        roll.step(if self.still { 1.0 } else { dt }) | self.knobs.mark.is_some() | (!self.still && self.now - self.knobs.since < 0.9)
    }

    pub(super) fn knobs_scroll(&mut self, d: f32) {
        self.knobs.rolls[self.tab as usize].turn(-d * TALL / 120.0 * 1.5);
    }

    // ---------- поиск ----------

    pub(super) fn knobs_held(&self) -> bool {
        self.knobs.held
    }

    /// Курсор ушёл, а человек набирает: островок остаётся открытым.
    pub(super) fn knobs_stay(&self) -> bool {
        self.knobs.held && self.focused(true)
    }

    /// Забрать клавиатуру.
    pub(super) fn knobs_take(&mut self) {
        self.knobs.held = true;
        self.focus(true, false);
    }

    /// Отдать клавиатуру. `keep`: её уже забрало другое окно.
    pub(super) fn knobs_drop(&mut self, keep: bool) {
        if std::mem::take(&mut self.knobs.held) {
            self.looks_named();
            self.never(Due::Own(Part::Options, BLINK));
            self.focus(false, keep);
            self.live = true;
        }
    }

    /// Зовётся в конце `go`. Открыли найденное: слова ждут возвращения, а ушли из настроек, забываем.
    pub(super) fn knobs_scene(&mut self) {
        let on = self.scene == Open;
        if !on || !(self.tab == Tab::Settings || self.tab == Tab::Sets && self.looks_naming()) {
            self.knobs_drop(false);
        }
        if self.knob_seeking() && !(on && (self.tab == Tab::Settings || self.tab.inner())) {
            self.knobs.field.set("");
            self.knobs.found.clear();
        }
    }

    fn knobs_typed(&mut self) {
        let q = self.knobs.field.string();
        let mut all: Vec<(u32, Hit)> = KNOBS.iter().enumerate().filter(|(_, k)| !k.name.is_empty() && (k.seen)(self)).map(|(n, k)| (fits(k.name, k.also, &q), Hit::Knob(n))).collect();
        all.extend(mods::find(&q).into_iter().map(|(k, n)| (k, Hit::Mod(n))));
        all.retain(|h| h.0 > 0);
        all.sort_by_key(|h| std::cmp::Reverse(h.0));
        self.knobs.found = all.into_iter().map(|h| h.1).take(12).collect();
        self.knobs.rolls[Tab::Settings as usize].home();
        self.go();
    }

    pub(super) fn knobs_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        // пишут имя темы, а не запрос
        if self.looks_naming() {
            return self.looks_key(vk, ctrl, shift);
        }
        match vk {
            VK_ESCAPE if self.knob_seeking() => {
                self.knobs.field.set("");
                self.knobs_typed();
            }
            VK_ESCAPE => self.knobs_drop(false),
            // к первому найденному
            VK_RETURN => match self.knobs.found.first().copied() {
                Some(Hit::Knob(n)) => match KNOBS[n].how {
                    Go(to, ..) => self.show(to),
                    _ => self.knob_lead(n),
                },
                Some(Hit::Mod(n)) => self.mod_lead(n),
                None => {}
            },
            _ => {
                let was = self.knobs.field.string();
                self.knobs.field.key(vk, ctrl, shift);
                if self.knobs.field.string() != was {
                    self.knobs_typed();
                }
            }
        }
    }

    pub(super) fn knobs_letter(&mut self, c: u16) {
        if self.looks_naming() {
            return self.looks_letter(c);
        }
        if self.knobs.field.text.len() < 40 && self.knobs.field.letter(c) {
            self.knobs_typed();
        }
    }

    pub(super) fn knobs_slid(&mut self, x: f32, done: bool) {
        let fresh = !self.knobs.held;
        if fresh {
            self.knobs_take();
        }
        if let Some(mut p) = self.p.take() {
            self.knobs.field.press(&mut p, ui::TYPED, x * ui::FIELD.1, !fresh && self.ui.held.is_some() && !done);
            self.p = Some(p);
        }
    }

    // ---------- рисунок ----------

    pub(super) fn knobs_page(&mut self, p: &mut Paint, t: Tab, a: R) {
        let (all, h) = self.knobs_span(t);
        let mut view = r(a.x, a.y, a.w, h);
        if t == Tab::Settings {
            let key = Isle::own("find");
            let mut field = std::mem::take(&mut self.knobs.field);
            let wait = self.find_box(p, r(a.x, a.y, a.w, 34.0), key, &mut field, self.knobs.held, t!("Поиск по настройкам", "Search settings"));
            self.knobs.field = field;
            if let Some(wait) = wait {
                self.later(Due::Own(Part::Options, BLINK), wait);
            }
            view.y += FIND;
        }
        if t == Tab::Sets {
            let on = self.looks_back() > 0.0;
            let k = self.ui.tw(Isle::own("set.undo"), 0, on as u8 as f32, 0.35, OUT);
            // список уступает полоске место, а не прячется под неё
            view.h = self.knobs_tall(t) - super::looks::BACK * k;
            self.looks_strip(p, r(a.x, a.y + self.knobs_tall(t) - super::looks::BACK + 3.0, a.w, super::looks::BACK), k);
        }
        self.ui.hit(r(view.x - 10.0, view.y, view.w + 20.0, view.h), Key(Part::Options, "list", t as usize), Kind::Scroll);
        let shift = p.snap(self.knobs.rolls[t as usize].x());
        let (was, went) = (p.alpha, if self.still { 9.0 } else { (self.now - self.knobs.since) as f32 });
        self.ui.view = Some(view);
        p.clip(r(view.x - 10.0, view.y, view.w + 20.0, view.h));
        if t == Tab::Settings && self.knob_seeking() {
            self.knobs_found(p, view, shift);
        } else {
            for (at, (n, y, h)) in self.knob_rows(t).0.into_iter().enumerate() {
                let b = r(view.x, view.y + y - shift, view.w, h);
                if b.bottom() < view.y || b.y > view.bottom() {
                    continue;
                }
                let (rise, by) = self.rise(went, 0.03 + 0.03 * at.min(9) as f32, 0.4);
                p.alpha = was * rise;
                p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
                if KNOBS[n].gap() > 0.0 {
                    p.fill(r(b.x, p.snap(b.y - GAP / 2.0), b.w, 1.0), 0.0, 0xffffff14);
                }
                self.knob_row(p, b, n, false);
                p.pop();
                p.alpha = was;
            }
        }
        p.unclip();
        self.ui.view = None;
        self.thumb(p, Key(Part::Options, "list", t as usize), view, all - h, self.knobs.rolls[t as usize].x());
    }

    fn knobs_found(&mut self, p: &mut Paint, view: R, shift: f32) {
        let mut y = view.y - shift;
        for h in self.knobs.found.clone() {
            let b = r(view.x, y, view.w, self.found_tall(h));
            y = b.bottom();
            if b.bottom() < view.y || b.y > view.bottom() {
                continue;
            }
            match h {
                Hit::Knob(n) => self.knob_row(p, b, n, true),
                Hit::Mod(n) => self.mod_row(p, r(b.x, b.y, b.w, b.h - 4.0), n),
            }
        }
        if self.knobs.found.is_empty() {
            let mid = (view.x + 14.0, view.y + 24.0);
            lines(p, mid, view.w - 28.0, &[(t!("Такой настройки нет", "No such setting"), TEXT.bold(), INK), (t!("Настройки самой Windows ищет наш «Пуск»", "Our Start finds the settings of Windows itself"), SMALL, DIM)]);
        }
    }

    /// Подсказка под названием: у одних строк она про то, что выбрано сейчас.
    fn knob_hint(&self, n: usize) -> String {
        let k = &KNOBS[n];
        match k.key {
            "update" => f!("Сейчас стоит {}", "You have {}", crate::update::VERSION),
            "bar" => [t!("Обычная панель задач", "The usual taskbar"), t!("Внизу пусто", "Nothing there"), t!("Своя, с крупными значками", "Our own, with big icons")][self.bar_at()].into(),
            "hide" if self.whole("dock")["hide"] == true => t!("Выедет, когда курсор у нижнего края", "It slides out at the bottom edge").into(),
            "hide" => t!("Сейчас под него выделено место на экране", "Now it has its own space on the screen").into(),
            "tray" if self.whole("dock")["tray"] == "dock" => t!("Рядом с остальными, с колечком", "Next to the others, with a ring").into(),
            "fit" if self.whole("wall")["fit"] == 1 => t!("По краям размытая копия", "A blurred copy fills the sides").into(),
            "calm" if self.wall_at() == options::OWN && !self.own_film() => match self.whole("wall")["calm"] == true {
                true => t!("Картинка стоит на месте", "The picture stays still").into(),
                _ => t!("Чуть сдвигается за курсором", "It shifts a little after the cursor").into(),
            },
            "calm" if self.whole("wall")["calm"] == true => t!("Только пока ведёте курсор", "Only while the cursor moves").into(),
            _ => k.hint.t().into(),
        }
    }

    /// Одна строка. `found`: стоит в поиске, и вместо подсказки сказано, из какого она раздела.
    fn knob_row(&mut self, p: &mut Paint, b: R, n: usize, found: bool) {
        let k = &KNOBS[n];
        let (key, mid) = (Isle::own(k.key), b.mid().1);
        let back = r(b.x - 8.0, b.y + 1.0, b.w + 16.0, b.h - 2.0);
        if let Some((_, since)) = self.knobs.mark.filter(|m| m.0 == n && !found) {
            let k = (1.0 - (self.now - since) as f32 / GLOW).clamp(0.0, 1.0);
            p.fill(back, 11.0, fade(self.look.main, 0.3 * k));
        }
        let mut left = b.x;
        let right = match k.how {
            Own(_) if !found => return self.knob_own(p, b, k.key),
            Go(to, icon, tone, said) => {
                let key = Key(Part::Options, "to", to as usize);
                self.ui.hit(b, key, Kind::Push);
                let hot = self.ui.warm(key);
                p.fill(back, 11.0, fade(FILL, 0.75 * hot));
                if !icon.is_empty() {
                    let c = r(b.x, mid - 12.0, 24.0, 24.0);
                    p.fill(c, 8.0, fade(tone, 0.2 + 0.1 * hot));
                    p.icon(icon, r(c.x + 4.5, c.y + 4.5, 15.0, 15.0), tone, 1.9);
                    left += 34.0;
                }
                let (word, new) = said(self);
                p.icon(NEXT, r(b.right() - 13.0 + 2.0 * hot, mid - 7.0, 14.0, 14.0), mix(fade(DIM, 0.7), INK, hot), 2.0);
                let s = TEXT.size(120);
                let w = p.exact(&word, s).min(b.w * 0.56);
                say(p, &word, S { align: Align::Right, ..s }, r(b.right() - 18.0 - w - 2.0, b.y, w + 2.0, b.h), if new { self.look.shelf } else { mix(DIM, INK, 0.3 * hot) });
                b.right() - 26.0 - w
            }
            Flip(on) => {
                // нажимается вся строка, а не один переключатель
                self.ui.hit(b, key, Kind::Push);
                let hot = self.ui.warm(key);
                p.fill(back, 11.0, fade(FILL, 0.5 * hot));
                self.switch(p, key, (b.right(), mid), on(self));
                b.right() - 50.0
            }
            Pick(names, at) => {
                let at = at(self);
                self.seg(p, key, (b.right(), mid), &names.iter().map(|l| l.t()).collect::<Vec<_>>(), at);
                b.right() - 62.0 * names.len() as f32 - 14.0
            }
            Dots(all) => {
                let (list, at) = all(self);
                self.dots(p, key, (b.right() - 3.0, mid), &list, at);
                b.right() - 29.0 * list.len() as f32 - 8.0
            }
            Push(word) => {
                let (word, new) = word(self);
                let need = p.exact(&word, TEXT.size(120)) + 26.0;
                let w = self.ui.tw(key, 5, need, 0.3, OUT);
                let skin = if new { Skin { bg: self.look.shelf, s: TEXT.size(120).bold(), ..NEW } } else { Skin { s: TEXT.size(120), ..PLAIN } };
                self.pill(p, key, r(b.right() - w, mid - 13.0, w, 26.0), &word, skin);
                b.right() - need - 10.0
            }
            Own(_) => b.right() - 20.0,
        };
        // у найденного подпись ведёт к нему в раздел
        let mut ink = INK;
        if found && !matches!(k.how, Go(..) | Flip(_)) {
            let key = Key(Part::Options, "lead", n);
            self.ui.hit(r(b.x, b.y, right - b.x, b.h), key, Kind::Push);
            let hot = self.ui.warm(key);
            ink = mix(INK, self.look.main, 0.6 * hot);
            if matches!(k.how, Own(_)) {
                p.icon(NEXT, r(b.right() - 13.0 + 2.0 * hot, mid - 7.0, 14.0, 14.0), mix(fade(DIM, 0.7), INK, hot), 2.0);
            }
        }
        let hint = match k.at {
            _ if !found => self.knob_hint(n),
            Tab::Settings => t!("Настройки", "Settings").into(),
            t => t.name().into(),
        };
        lines(p, (left, mid), right - left, &[(&k.name, TEXT, ink), (&hint, SMALL, DIM)]);
    }

    /// Та же строка, но на другой странице.
    pub(super) fn knob_named(&mut self, p: &mut Paint, b: R, key: &str) {
        if let Some(n) = KNOBS.iter().position(|k| k.key == key) {
            self.knob_row(p, b, n, false);
        }
    }

    /// Строки, которые рисуют себя сами.
    fn knob_own(&mut self, p: &mut Paint, b: R, key: &str) {
        match key {
            "rest" => self.rest_cards(p, b),
            "wall" => self.wall_cards(p, b),
            "set" => self.looks_cards(p, b),
            "dusk.pair" => self.looks_pair(p, b),
            "dockless" => say(p, t!("Выберите «Док», и здесь появятся его настройки", "Pick the dock and its settings will show up here"), SMALL, b, DIM),
            "about" => {
                let code = if self.opts.code.is_empty() { String::new() } else { f!("Этот компьютер: {}", "This computer: {}", self.opts.code) };
                lines(p, (b.x, b.mid().1 + 2.0), b.w, &[(t!("Имён, названий окон, файлов и программ в отчёте нет", "No names, window titles, files or programs in the report"), SMALL, DIM), (&code, SMALL, DIM)]);
            }
            _ => {}
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn knob_reveal(&mut self, key: &str) -> bool {
        let Some(n) = KNOBS.iter().position(|k| k.key == key && k.at == self.tab).filter(|_| self.open) else { return false };
        self.knob_lead(n);
        self.knobs.mark = None;
        self.knobs.rolls[self.tab as usize].step(1.0);
        true
    }

    #[cfg(debug_assertions)]
    pub(super) fn knobs_report(&self) -> Value {
        let k = &self.knobs;
        json!({"held": k.held, "text": k.field.string(), "found": k.found.iter().map(|h| match h { Hit::Knob(n) => KNOBS[*n].name.t(), Hit::Mod(_) => "+" }).collect::<Vec<_>>(), "scroll": k.rolls[self.tab as usize].x()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isle(keep: Value) -> Isle {
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        let mut i = Isle::new(HWND::default(), spot, keep.as_object().unwrap(), Box::new(|_| {}), false);
        i.fixed = Moment::of("2026-12-25T14:05:00");
        i.opts.can = true;
        i
    }

    fn tap(i: &mut Isle, key: &'static str, n: usize) {
        i.options_click(Key(Part::Options, key, n));
    }

    fn at(key: &str) -> usize {
        KNOBS.iter().position(|k| k.key == key).unwrap()
    }

    #[test]
    fn list() {
        for (n, k) in KNOBS.iter().enumerate() {
            assert!(listed(k.at) && k.also == k.also.to_lowercase() && !k.also.contains('ё'), "{}", k.key);
            assert!(KNOBS[..n].iter().all(|o| o.key == "to" || o.key != k.key), "дважды: {}", k.key);
            assert!(k.name.is_empty() == matches!(k.key, "dockless" | "about" | "dusk.pair"), "{}", k.key);
        }
        // у каждого раздела свой значок и свой цвет
        let parts: Vec<_> = KNOBS.iter().filter(|k| k.at == Tab::Settings).filter_map(|k| if let Go(to, icon, tone, _) = k.how { Some((to, icon, tone, k.name)) } else { None }).collect();
        assert_eq!(parts.len(), 7);
        for (n, p) in parts.iter().enumerate() {
            assert!(parts[..n].iter().all(|o| o.0 != p.0 && o.1 != p.1 && o.2 != p.2) && p.0.name() == p.3.t(), "{}", p.3);
        }
    }

    /// Каждая строка меняет то, что показывает.
    #[test]
    fn answering() {
        let mut i = isle(json!({"bar": "dock", "wall": {"id": "waves", "tone": 1}, "share": true, "sky": {"on": true}, "words": true, "dusk": {"on": true}}));
        for k in KNOBS.iter().filter(|k| k.key != "bar") {
            if k.at == Tab::Wall {
                let id = if k.key == "fit" { "own" } else { "waves" };
                i.keep.insert("wall".into(), json!({"id": id, "tone": 1}));
            }
            assert!((k.seen)(&i) || k.key == "dockless", "{}", k.key);
            match k.how {
                Flip(on) => {
                    for _ in 0..2 {
                        let was = on(&i);
                        tap(&mut i, k.key, 0);
                        assert_eq!(on(&i), !was, "{}", k.key);
                    }
                }
                Pick(names, now) => {
                    for n in (0..names.len()).rev() {
                        tap(&mut i, k.key, n);
                        assert_eq!(now(&i), n, "{}", k.key);
                    }
                }
                Dots(now) => {
                    for n in (0..now(&i).0.len()).rev() {
                        tap(&mut i, k.key, n);
                        assert_eq!(now(&i).1, n, "{}", k.key);
                    }
                }
                Go(..) | Push(_) | Own(_) => {}
            }
        }
        crate::lang::set(None);
    }

    /// Настройки, сохранённые прежними версиями, читаются как раньше.
    #[test]
    fn old_ones() {
        let mut i = isle(json!({"look": {"bg": 3, "acc": 2, "size": 1, "form": 1, "round": 1, "light": 2, "move": 0}, "rest": "drop", "lang": "en", "win": true, "upd": false, "notes": false, "track": false,
            "dock": {"hide": false, "size": 2, "grow": 0, "shape": "even", "tray": "dock", "live": false, "stacks": []}, "bar": "dock", "wall": {"id": "city", "tone": 3, "calm": true}, "share": true, "share-more": true, "rings": ["ram"]}));
        for (key, want) in [("lang", 2), ("size", 1), ("rest.width", 0), ("form", 1), ("round", 1), ("light", 2), ("move", 0), ("bar", 2), ("tall", 2), ("grow", 0), ("shape", 1), ("paint", 0), ("tray", 1), ("calm", 0), ("bg", 3), ("acc", 2), ("tone", 3),
            ("win", 1), ("upd", 0), ("notes", 0), ("track", 0), ("events", 1), ("hide", 0), ("live", 0), ("load", 0), ("share", 1), ("more", 1)] {
            let now = match KNOBS[at(key)].how {
                Pick(_, now) => now(&i),
                Dots(now) => now(&i).1,
                Flip(on) => on(&i) as usize,
                _ => 9,
            };
            assert_eq!(now, want, "{key}");
        }
        let said = |to: Tab| KNOBS.iter().find_map(|k| if let Go(t, .., said) = k.how { (t == to).then(|| said(&i).0) } else { None }).unwrap();
        assert_eq!([Tab::Look, Tab::Wall, Tab::Dock, Tab::Alerts, Tab::Rings].map(said), ["Вырез · Капелька", "Город", "Док", "1 из 3", ""]);
        // с погодой прибавляется карточка о дожде
        i.keep.insert("sky".into(), json!({"on": true}));
        assert_eq!(KNOBS.iter().find_map(|k| if let Go(Tab::Alerts, .., said) = k.how { Some(said(&i).0) } else { None }).unwrap(), "2 из 4");
    }

    /// Чего сейчас нет, про то и строк нет.
    #[test]
    fn to_the_point() {
        let mut i = isle(json!({}));
        let keys = |i: &Isle, t| i.knob_rows(t).0.into_iter().map(|k| KNOBS[k.0].key).collect::<Vec<_>>();
        assert_eq!(keys(&i, Tab::Dock), ["bar", "win", "dockless"]);
        assert_eq!(keys(&i, Tab::Wall), ["wall"]);
        for (file, fit, all) in [("a.jpg", 0, &["wall", "fit", "calm"][..]), ("a.jpg", 1, &["wall", "fit"]), ("a.mp4", 1, &["wall", "fit", "calm"])] {
            i.keep.insert("wall.file".into(), json!(file));
            i.keep.insert("wall".into(), json!({"id": "own", "fit": fit}));
            assert_eq!(keys(&i, Tab::Wall), all, "{file}");
        }
        i.keep.remove("wall");
        i.show(Tab::Dock);
        let was = i.tall.to;
        tap(&mut i, "bar", 2);
        assert!(keys(&i, Tab::Dock).contains(&"snow") && i.tall.to > was);
        i.fixed = Moment::of("2026-06-25T14:05:00");
        assert!(!keys(&i, Tab::Dock).contains(&"snow"));
        assert!(!keys(&i, Tab::Report).contains(&"more"));
        tap(&mut i, "share", 0);
        assert!(keys(&i, Tab::Report).contains(&"more"));
        i.opts.can = false;
        assert!(!keys(&i, Tab::Report).contains(&"share"));
        // уведомления убрали из модулей: переключатель возвращает всё сразу
        i.keep.insert("part.notes".into(), json!(false));
        i.keep.insert("notes".into(), json!(false));
        tap(&mut i, "notes", 0);
        assert!(i.has("notes") && i.flag("notes", true));
    }

    fn typed(i: &mut Isle, t: &str) -> Vec<&'static str> {
        i.show(Tab::Settings);
        i.knobs.field.set("");
        t.encode_utf16().for_each(|c| i.knobs_letter(c));
        i.knobs.found.iter().map(|h| match h { Hit::Knob(n) => KNOBS[*n].name.t(), Hit::Mod(n) => mods::name(*n) }).collect()
    }

    #[test]
    fn finding() {
        let mut i = isle(json!({"bar": "dock"}));
        assert!(typed(&mut i, "контрастные индикаторы окон").contains(&"Контрастные индикаторы окон"));
        crate::lang::english(|| { assert!(typed(&mut i, "contrast window markers").contains(&"Contrast window markers")); });
        for (q, want) in [("размер", "Размер"), ("size", "Размер"), ("ширина", "Ширина в покое"), ("width", "Ширина в покое"), ("hfpvth", "Размер"), ("вырез", "Форма"), ("автозапуск", "Запускать вместе с Windows"), ("язык", "Язык"), ("language", "Язык"), ("погода", "Погода"), ("помодоро", "Фокус"),
            ("отчёт", "Отчёт файлом"), ("обновления", "Обновления и отчёты"), ("пуск", "Клавиша Win открывает наш «Пуск»"), ("скрыть островок", "В покое"), ("капелька", "В покое"), ("стекло", "Цвет островка"), ("снег", "Снег на доке"), ("выход", "Выключить островок"), ("обои", "Обои"), ("температура", "Кружки")] {
            assert_eq!(typed(&mut i, q).first(), Some(&want), "{q}: {:?}", typed(&mut i, q));
        }
        assert!(typed(&mut i, "йцукен").is_empty());
        // ввод ведёт прямо к строке, «назад» возвращает к найденному
        typed(&mut i, "движение");
        i.knobs_key(VK_RETURN, false, false);
        assert_eq!((i.tab, i.from, i.knobs.mark.map(|m| KNOBS[m.0].key)), (Tab::Look, Tab::Settings, Some("move")));
        i.now += 0.1;
        for _ in 0..90 {
            i.now += 0.016;
            i.step(0.016);
        }
        let (_, y, h) = i.knob_rows(Tab::Look).0.into_iter().find(|k| k.0 == at("move")).unwrap();
        let x = i.knobs.rolls[Tab::Look as usize].x();
        assert!(y >= x - 0.5 && y + h <= x + i.knobs_tall(Tab::Look), "строку видно целиком: {y} {x}");
        i.show(i.from);
        assert_eq!((i.tab, i.knobs.field.string().as_str()), (Tab::Settings, "движение"));
        i.show(Tab::Home);
        assert!(i.knobs.field.text.is_empty() && i.knobs.found.is_empty());
        typed(&mut i, "погода");
        i.knobs_key(VK_RETURN, false, false);
        assert_eq!((i.tab, i.from), (Tab::Mods, Tab::Settings), "модуля нет: показываем, где его добавить");
        crate::lang::english(|| {
            let mut i = isle(json!({"bar": "dock"}));
            for (q, want) in [("size", "Size"), ("размер", "Size"), ("notch", "Shape"), ("startup", "Start with Windows"), ("weather", "Weather"), ("quit", "Turn the island off"), ("dark", ""), ("report", "Report as a file")] {
                assert_eq!(typed(&mut i, q).first().copied().unwrap_or(""), want, "{q}");
            }
        });
    }

    /// «Назад» всегда ведёт туда, откуда пришли.
    #[test]
    fn going_back() {
        let mut i = isle(json!({"sky": {"on": true, "auto": true}}));
        i.show(Tab::Settings);
        for t in [Tab::Look, Tab::Rings] {
            i.show(t);
        }
        assert_eq!((i.from, i.trail.clone()), (Tab::Look, vec![Tab::Settings, Tab::Look]));
        i.show(i.from);
        assert_eq!((i.tab, i.from), (Tab::Look, Tab::Settings));
        i.show(i.from);
        assert_eq!((i.tab, i.trail.len()), (Tab::Settings, 0));
        // модули, погода и обратно той же дорогой
        for t in [Tab::Mods, Tab::Sky] {
            i.show(t);
        }
        i.show(i.from);
        assert_eq!((i.tab, i.from), (Tab::Mods, Tab::Settings));
        // раздел из раздела открылся сам собой: назад всё равно к списку
        i.show(Tab::Wall);
        i.show(Tab::Dock);
        assert_eq!(i.from, Tab::Settings);
        i.show(Tab::Home);
        i.show(Tab::Rings);
        assert_eq!(i.from, Tab::Home);
        i.show(Tab::Start);
        i.show(Tab::Rings);
        assert_eq!(i.from, Tab::Look);
    }
}
