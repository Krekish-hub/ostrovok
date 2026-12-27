//! Настройки Windows и страницы самого островка: по каким словам их находит строка поиска.
use super::super::Tab;
use super::swap;
use crate::lang::L;

/// Что открывает строка.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    /// Адрес, который понимает сама Windows.
    Win(&'static str),
    /// Страница островка.
    Isle(Tab),
    /// Автозагрузка в нашем диспетчере и сам диспетчер.
    Boot,
    Tasks,
}

pub struct Page {
    pub name: L,
    /// Другие слова через черту. Маленькими буквами, «ё» как «е».
    also: &'static str,
    pub go: Go,
    pub icon: &'static str,
}

const fn w(name: L, also: &'static str, to: &'static str, icon: &'static str) -> Page {
    Page { name, also, go: Go::Win(to), icon }
}
const fn i(name: L, also: &'static str, to: Tab, icon: &'static str) -> Page {
    Page { name, also, go: Go::Isle(to), icon }
}

// значки в клетке 24 на 24
const SCREEN: &str = "Q3.5 5 17 11 2M9 20h6M12 16v4";
const SOUND: &str = "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9.5a4 4 0 0 1 0 5M18 7a7.500 7.500 0 0 1 0 10";
const NET: &str = "M4 10a11.500 11.500 0 0 1 16 0M7 13.500a7 7 0 0 1 10 0M10 17a3 3 0 0 1 4 0";
const BLUE: &str = "M7 8l10 8-5 4V4l5 4L7 16";
const PRINT: &str = "M7 9V4h10v5M7 17H4.500V9.500h15V17H17M7 14h10v6H7z";
const MOUSE: &str = "Q7 3.500 10 17 5M12 7v3";
const KEYS: &str = "Q3 6.500 18 11 2M7 10h.01M10.500 10h.01M14 10h.01M17.500 10h.01M8 14h8";
const BRUSH: &str = "M19.500 4.500 11 13M9.500 13.500a3 3 0 0 1 3 3c0 2.500-2.500 3.500-7.500 3 1.500-1 1.500-1.500 1.500-3a3 3 0 0 1 3-3z";
const APPS: &str = "Q4 4 6.500 6.500 2Q13.500 4 6.500 6.500 2Q4 13.500 6.500 6.500 2M16.750 14v5.500M14 16.750h5.500";
const USER: &str = "O12 8 3.500M5 20c.500-4 3-6 7-6 4 0 6.500 2 7 6";
const CLOCK: &str = "O12 12 8M12 7.500V12l3 2";
const TARGET: &str = "O12 12 8.500O12 12 4.500M12 12h.01";
const TICKS: &str = "M3.500 7l2 2 3.500-4M3.500 16l2 2 3.500-4M12.500 7.500h8M12.500 16.500h8";
const HOURS: &str = "Q3.500 4.500 17 12 2.500M9 20h6M12 16.500v3.500M12 7.500v3.200l2.200 1.300";
const GAME: &str = "M8 7h8a5 5 0 0 1 5 5.500c0 5-2.500 6-4.500 3.500L15 14H9l-1.500 2C5.500 18.500 3 17.500 3 12.500A5 5 0 0 1 8 7zM8 9.500v2.500M6.750 10.750h2.500M15.500 11h.01";
const LOCK: &str = "Q5.500 11 13 9 2.500M8.500 11V8a3.500 3.500 0 0 1 7 0v3";
const FRESH: &str = "M19 12a7 7 0 1 1-2-4.900L19.500 9.500M19.500 5v4.500H15";
const POWER: &str = "Q3 8 15 8 2M21 11v2M6 11v2M9 11v2";
const DISK: &str = "Q4 5 16 14 3M4 13.500h16M16 16.500h.01";
const GEAR: &str = "M4 7h9M19 7h1M4 17h1M11 17h9O16 7 2.600O8 17 2.600";
const BELL: &str = "M6 10a6 6 0 0 1 12 0c0 5 2 6 2 7H4c0-1 2-2 2-7M10 20.500h4";
const EYE: &str = "M3 12c2-4 5-6 9-6 4 0 7 2 9 6-2 4-5 6-9 6-4 0-7-2-9-6zO12 12 2.500";
const CHART: &str = "M4 20h16M7 16v-4M12 16V6M17 16v-7";
const PILL: &str = "Q4 8 16 8 4O15.500 12 1.500";
const RING: &str = "O12 12 8M12 4a8 8 0 0 1 8 8";
const PAW: &str = "O7 11 1.600O10.500 7.500 1.600O14.500 7.500 1.600O17.500 11 1.600M12 12c2.500 0 4.500 2.500 4 4.500-.500 2-2.500 1.500-4 1.500-1.500 0-3.500.500-4-1.500-.500-2 1.500-4.500 4-4.500z";
const TRAY: &str = "M4 13.500h4.500l1 2.500h5l1-2.500H20M4 13.500 6.500 6h11L20 13.500V19H4z";
const PAGE: &str = "M7 3.500h7l4 4V20.500H7zM10 12h5M10 16h5";
const BOARD: &str = super::super::clip::BOARD;
const PIC: &str = "Q4 5 16 14 2.500M4 16l5-5 5 5 2.500-2.500L20 17O15.500 9 1.300";
const NOTE: &str = "M9 17.500V6l10-2v11.500O6.500 17.500 2.500O16.500 15.500 2.500";

/// Порядок важен: из одинаково подходящих выше тот, что выше здесь.
pub const PAGES: [Page; 96] = [
    // сам островок
    i(L("Живые обои", "Live wallpaper"), "обои|фон|заставка|рабочий стол|картинка|wallpaper|background", Tab::Wall, PIC),
    i(L("Питомец", "Pet"), "питомец|зверь|облачко|кот|наряд|pet|гуляет|танец|автомат|cat|dance", Tab::Pet, PAW),
    i(L("Кружки", "Rings"), "кружок|кольца|процессор|память|температура|видеокарта|датчики|ring|cpu|memory|temperature|gpu|sensors|gauges", Tab::Rings, RING),
    i(L("Полка", "Shelf"), "файлы|shelf|files", Tab::Shelf, TRAY),
    i(L("Темы островка", "Island themes"), "темы|тема|оформление|наборы|профили|themes|theme|presets|profiles", Tab::Sets, BRUSH),
    i(L("Вид островка", "Island look"), "цвет|размер|углы|движение|внешний вид|тема|крупнее|скрыть островок|спрятать островок|капелька|в покое|colour|color|size|corners|motion|appearance|theme|hide island|drop|at rest", Tab::Look, BRUSH),
    i(L("Нижняя панель", "Bottom bar"), "док|dock|панель задач|панель внизу|снег|гирлянда|snow|lights", Tab::Dock, PILL),
    i(L("Модули", "Modules"), "модуль|части|компоненты|добавить|убрать|удалить|отключить лишнее|облегчить|modules|parts|add|remove", Tab::Mods, APPS),
    i(L("История игр", "Game history"), "игры|сколько играл|время в игре|статистика|games|how long played|statistics", Tab::Games, GAME),
    i(L("Отчёт автору", "Report to the author"), "отчет|журнал|ошибка|сбой|поддержка|версия островка|report|log|error|crash|support|ostrovok version", Tab::Report, PAGE),
    i(L("События на островке", "Events on the island"), "плашки|живые события|новая песня|banners|live events|new song", Tab::Alerts, BELL),
    i(L("Таймер", "Timer"), "таймер|засечь|будильник|timer|alarm|countdown", Tab::Timer, CLOCK),
    i(L("Громкость программ", "Per-app volume"), "микшер|громкость приложений|звук программы|тише|громче|mixer|app volume|louder|quieter", Tab::Loud, SOUND),
    i(L("Фокус", "Focus"), "помодоро|сосредоточиться|круги работы|работа и отдых|focus|pomodoro|work and rest", Tab::Focus, TARGET),
    i(L("Буфер обмена островка", "Clipboard on the island"), "журнал буфера|скопированное|копирование|clipboard|clipboard history|copied", Tab::Clip, BOARD),
    i(L("QR-код ссылки", "QR code for a link"), "куар|код для телефона|открыть на телефоне|ссылка на телефон|qr|qr code|open on phone|send to phone", Tab::Code, super::super::code::QR),
    i(L("Скриншоты", "Screenshots"), "снимок экрана|снимки экрана|ножницы|принтскрин|print screen|screenshot|snipping|prtscn", Tab::Mods, super::super::shot::FRAME),
    i(L("Заметки", "Notes"), "дела|список дел|напоминания|что сделать|notes|todo|to do|reminders|list", Tab::Jot, TICKS),
    i(L("Музыка", "Music"), "плеер|трек|песня|music|player|track|song", Tab::Music, NOTE),
    i(L("Слова песни", "Song lyrics"), "текст песни|тексты песен|караоке|lyrics|karaoke|song text", Tab::Words, super::super::words::ICON),
    i(L("Виджеты", "Widgets"), "карточки|рабочий стол|часы на столе|календарь на столе|погода на столе|cards|gadgets|desktop clock|desktop calendar", Tab::Wid, super::super::wid::ICON),
    i(L("Уведомления островка", "Notifications on the island"), "сообщения|notifications|messages", Tab::Notes, BELL),
    i(L("Настройки островка", "Ostrovok settings"), "настройки|параметры|островок|запуск|settings|options|preferences|ostrovok", Tab::Settings, GEAR),
    Page { name: L("Автозагрузка", "Startup apps"), also: "автозапуск|запуск|при включении|вместе с windows|startup|autostart|start with windows", go: Go::Boot, icon: CHART },
    Page { name: L("Диспетчер задач", "Task manager"), also: "процессы|завершить|снять задачу|нагрузка|зависло|task manager|processes|end task|load|frozen", go: Go::Tasks, icon: CHART },
    w(L("Параметры Windows", "Windows settings"), "настройки windows|settings", "ms-settings:", GEAR),
    // связь
    w(L("Bluetooth", "Bluetooth"), "блютуз|блютус|блютуф|наушники|устройства|подключить|headphones|devices|pair", "ms-settings:bluetooth", BLUE),
    w(L("Wi-Fi", "Wi-Fi"), "вайфай|вай фай|wifi|wi fi|беспроводная сеть|интернет|wireless|internet", "ms-settings:network-wifi", NET),
    w(L("Сеть и интернет", "Network and internet"), "сеть|интернет|подключение|ip|network|айпи|connection", "ms-settings:network-status", NET),
    w(L("Проводная сеть", "Wired network"), "ethernet|кабель|dns|локальная сеть|cable", "ms-settings:network-ethernet", NET),
    w(L("VPN", "VPN"), "впн|vpn", "ms-settings:network-vpn", LOCK),
    w(L("Мобильный хот-спот", "Mobile hotspot"), "раздать интернет|точка доступа|хотспот|hotspot|share internet|access point", "ms-settings:network-mobilehotspot", NET),
    w(L("Режим «в самолёте»", "Airplane mode"), "самолет|авиарежим|airplane|flight mode", "ms-settings:network-airplanemode", NET),
    w(L("Прокси", "Proxy"), "proxy|прокси сервер", "ms-settings:network-proxy", NET),
    w(L("Использование данных", "Data usage"), "трафик|лимит|traffic|limit", "ms-settings:datausage", NET),
    w(L("Сетевые подключения", "Network connections"), "сетевая карта|адаптер|ncpa|adapter", "ncpa.cpl", NET),
    // экран и звук
    w(L("Экран", "Display"), "дисплей|монитор|разрешение|масштаб|яркость|display|monitor|resolution|scale|brightness|screen", "ms-settings:display", SCREEN),
    // после «Экрана»: по первым буквам чаще ищут его
    i(L("Экранное время", "Screen time"), "сколько времени|сколько часов|время за компьютером|время в программах|статистика|screen time|how many hours", Tab::Hours, HOURS),
    w(L("Частота обновления экрана", "Refresh rate"), "герцы|герц|гц|герцовка|hz|частота|hertz|frequency", "ms-settings:display-advanced", SCREEN),
    w(L("Ночной свет", "Night light"), "теплый|синий свет|желтый|night|warm|blue light", "ms-settings:nightlight", SCREEN),
    w(L("Графика", "Graphics"), "видеокарта|производительность игр|hdr|graphics|gpu", "ms-settings:display-advancedgraphics", SCREEN),
    w(L("Проецирование", "Projecting"), "беспроводной экран|трансляция|miracast|wireless display|cast", "ms-settings:project", SCREEN),
    w(L("Звук", "Sound"), "громкость|динамики|колонки|наушники|микрофон|аудио|sound|volume|speakers|headphones|microphone|audio", "ms-settings:sound", SOUND),
    w(L("Громкость приложений", "App volume"), "микшер|громкость программ|mixer|volume mixer", "ms-settings:apps-volume", SOUND),
    w(L("Звуковые устройства", "Sound devices"), "запись|воспроизведение|mmsys|recording|playback", "mmsys.cpl", SOUND),
    // система
    w(L("Центр обновления Windows", "Windows Update"), "обновления|обновление|апдейт|update|updates", "ms-settings:windowsupdate", FRESH),
    w(L("Журнал обновлений", "Update history"), "история обновлений|удалить обновление|remove update", "ms-settings:windowsupdate-history", FRESH),
    w(L("Питание и батарея", "Power and battery"), "электропитание|сон|спящий режим|заряд|аккумулятор|power|sleep|charge", "ms-settings:powersleep", POWER),
    w(L("Память устройства", "Storage"), "место на диске|хранилище|очистка диска|диск|очистить|storage|disk space|cleanup", "ms-settings:storagesense", DISK),
    w(L("Диски и тома", "Disks and volumes"), "разделы|том|форматировать|partitions|format", "ms-settings:disksandvolumes", DISK),
    w(L("Управление дисками", "Disk Management"), "разделы диска|буква диска|diskmgmt|drive letter", "diskmgmt.msc", DISK),
    w(L("О системе", "About this computer"), "имя компьютера|характеристики|версия windows|железо|about|computer name|specs|windows version|hardware|system", "ms-settings:about", GEAR),
    w(L("Уведомления Windows", "Windows notifications"), "сообщения|всплывающие|notifications|messages|banners", "ms-settings:notifications", BELL),
    w(L("Не беспокоить", "Do Not Disturb"), "фокусировка|тишина|focus|quiet|silence", "ms-settings:quiethours", BELL),
    w(L("Многозадачность", "Multitasking"), "прикрепление окон|alt tab|рабочие столы|snap|snap windows|desktops", "ms-settings:multitasking", SCREEN),
    w(L("Буфер обмена", "Clipboard"), "журнал буфера|копирование|clipboard|clipboard history|copy", "ms-settings:clipboard", PAGE),
    w(L("Удалённый рабочий стол", "Remote Desktop"), "rdp|remote desktop", "ms-settings:remotedesktop", SCREEN),
    w(L("Восстановление", "Recovery"), "сброс|вернуть компьютер|особые варианты загрузки|recovery|reset|advanced startup", "ms-settings:recovery", FRESH),
    w(L("Устранение неполадок", "Troubleshooting"), "проблемы|починить|troubleshoot|problems|fix", "ms-settings:troubleshoot", GEAR),
    w(L("Активация Windows", "Windows activation"), "ключ|лицензия|activation|key|licence|license", "ms-settings:activation", LOCK),
    w(L("Для разработчиков", "For developers"), "режим разработчика|developer|developer mode", "ms-settings:developers", GEAR),
    w(L("Диспетчер устройств", "Device Manager"), "драйвер|драйверы|оборудование|device manager|devmgmt|driver|drivers", "devmgmt.msc", GEAR),
    w(L("Службы", "Services"), "сервисы|services", "services.msc", GEAR),
    w(L("Панель управления", "Control Panel"), "классическая|control panel|classic", "control.exe", GEAR),
    w(L("Дополнительные параметры системы", "Advanced system settings"), "переменные среды|быстродействие|файл подкачки|sysdm|environment variables|performance|page file", "sysdm.cpl", GEAR),
    w(L("Просмотр событий", "Event Viewer"), "журнал windows|event viewer|windows log", "eventvwr.msc", PAGE),
    w(L("Планировщик заданий", "Task Scheduler"), "расписание|task scheduler|schedule", "taskschd.msc", CLOCK),
    // устройства
    w(L("Принтеры и сканеры", "Printers and scanners"), "принтер|печать|сканер|printer|print|scanner", "ms-settings:printers", PRINT),
    w(L("Мышь", "Mouse"), "курсор|скорость мыши|колесико|mouse|cursor|pointer speed|wheel", "ms-settings:mousetouchpad", MOUSE),
    w(L("Тачпад", "Touchpad"), "сенсорная панель|жесты|touchpad|gestures", "ms-settings:devices-touchpad", MOUSE),
    w(L("Ввод", "Typing"), "клавиатура|автозамена|печать текста|typing|keyboard|autocorrect", "ms-settings:typing", KEYS),
    w(L("Камеры", "Cameras"), "вебкамера|веб камера|camera|webcam", "ms-settings:camera", EYE),
    w(L("Телефон", "Phone"), "мобильные устройства|андроид|айфон|phone link|mobile devices|android|iphone", "ms-settings:mobile-devices", SCREEN),
    w(L("Автозапуск дисков", "AutoPlay"), "флешка|автовоспроизведение|autoplay|usb drive", "ms-settings:autoplay", DISK),
    w(L("Игровые устройства", "Game controllers"), "геймпад|джойстик|контроллер|joy|gamepad|joystick", "joy.cpl", GAME),
    // вид Windows
    w(L("Фон рабочего стола", "Desktop background"), "обои windows|картинка|рабочий стол|windows wallpaper|picture", "ms-settings:personalization-background", BRUSH),
    w(L("Цвета Windows", "Windows colors"), "темная тема|светлая тема|темный режим|акцент|прозрачность|colors|windows colors|dark theme|light theme|dark mode|accent|transparency", "ms-settings:personalization-colors", BRUSH),
    w(L("Темы", "Themes"), "персонализация|значки рабочего стола|theme|personalisation|personalization|desktop icons", "ms-settings:themes", BRUSH),
    w(L("Экран блокировки", "Lock screen"), "заставка|lock screen", "ms-settings:lockscreen", LOCK),
    w(L("Панель задач Windows", "Windows taskbar"), "значки панели|taskbar|tray icons", "ms-settings:taskbar", SCREEN),
    w(L("Меню «Пуск» Windows", "Windows Start menu"), "пуск|start", "ms-settings:personalization-start", SCREEN),
    w(L("Шрифты", "Fonts"), "шрифт|fonts", "ms-settings:fonts", PAGE),
    // программы, люди, время
    w(L("Установленные приложения", "Installed apps"), "удалить программу|удаление программ|деинсталляция|программы|приложения|uninstall|apps|programs|remove program", "ms-settings:appsfeatures", APPS),
    w(L("Приложения по умолчанию", "Default apps"), "браузер по умолчанию|чем открывать|сопоставление файлов|default|default browser|file associations", "ms-settings:defaultapps", APPS),
    w(L("Компоненты Windows", "Windows features"), "дополнительные компоненты|features|optional features", "ms-settings:optionalfeatures", APPS),
    w(L("Варианты входа", "Sign-in options"), "пароль|пин|пин код|отпечаток|windows hello|password|pin|fingerprint|login", "ms-settings:signinoptions", LOCK),
    w(L("Ваши данные", "Your info"), "учетная запись|аккаунт|профиль|аватар|account|profile|avatar", "ms-settings:yourinfo", USER),
    w(L("Другие пользователи", "Other users"), "добавить пользователя|семья|users|add user|family", "ms-settings:otherusers", USER),
    w(L("Дата и время", "Date and time"), "часовой пояс|часы|time|time zone|clock", "ms-settings:dateandtime", CLOCK),
    w(L("Язык и регион", "Language and region"), "раскладка|язык|формат даты|language|keyboard layout|date format", "ms-settings:regionlanguage", KEYS),
    // игры, удобство, защита
    w(L("Игровой режим", "Game Mode"), "игры|game mode", "ms-settings:gaming-gamemode", GAME),
    w(L("Запись экрана в играх", "Game captures"), "захваты|клипы|game bar|xbox|clips|record", "ms-settings:gaming-gamedvr", GAME),
    w(L("Размер текста", "Text size"), "крупный шрифт|увеличить текст|буквы|large font|bigger text", "ms-settings:easeofaccess-display", EYE),
    w(L("Анимации Windows", "Windows animations"), "визуальные эффекты|полосы прокрутки|прозрачность|visual effects|scrollbars", "ms-settings:easeofaccess-visualeffects", EYE),
    w(L("Безопасность Windows", "Windows Security"), "антивирус|защитник|вирусы|брандмауэр|defender|firewall|antivirus|virus", "windowsdefender:", LOCK),
    w(L("Доступ к камере и микрофону", "Camera and microphone access"), "конфиденциальность|приватность|разрешения|микрофон|privacy|permissions", "ms-settings:privacy-webcam", LOCK),
];

/// Насколько слово запроса похоже на слово страницы: 3 она с него начинается, 2 отличается только окончанием.
fn near(have: &str, want: &str) -> u32 {
    if have.starts_with(want) {
        return 3;
    }
    let same = have.chars().zip(want.chars()).take_while(|(a, b)| a == b).count();
    let (a, b) = (have.chars().count(), want.chars().count());
    if b >= 4 && same >= 4 && same + 2 >= b && same + 3 >= a { 2 } else { 0 }
}

fn words(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Насколько название и другие его слова подходят к набранному. `q` маленькими буквами, «ё» как «е».
/// Набирают на любом из двух языков, каким бы ни был островок, и не всегда в той раскладке.
pub fn rate(name: L, also: &str, q: &str) -> u32 {
    let one = |q: &str| [name.0, name.1].iter().map(|name| called(name, also, q)).max().unwrap_or(0);
    one(q).max(one(&swap(q).replace('ё', "е")))
}

fn called(name: &str, also: &str, q: &str) -> u32 {
    let name = name.to_lowercase().replace('ё', "е");
    // лучшее: имя или одно из слов целиком начинается так, как набрано
    if name.starts_with(q) {
        return 9;
    }
    if also.split('|').any(|a| a.starts_with(q)) {
        return 8;
    }
    let one = |w: &str| {
        let own = words(&name).map(|h| near(h, w) * 2 + 1).filter(|k| *k > 1).max();
        own.max(words(also).map(|h| near(h, w) * 2).max()).unwrap_or(0)
    };
    // «открыть настройки звука»: важен только звук
    let extra = |w: &&str| !["открыть", "включить", "выключить", "настройки", "настройка", "параметры", "настроить", "изменить", "windows", "мой", "на", "в", "и", "не", "open", "settings", "setting", "change", "turn", "on", "off", "my", "the", "and"].contains(w);
    let mut list: Vec<&str> = words(q).filter(extra).collect();
    if list.is_empty() {
        list = words(q).last().into_iter().collect();
    }
    list.into_iter().map(one).min().unwrap_or(0)
}

/// То же, когда как набрано не нашлось ничего: прощаем опечатки.
pub fn slips(q: &str, has: impl Fn(Tab) -> bool) -> Vec<usize> {
    let low: Vec<String> = PAGES.iter().flat_map(|p| [p.name.0.to_lowercase(), p.name.1.to_lowercase(), p.also.to_string()]).collect();
    let mend = |q: &str| super::slip::mend(q, low.iter().map(String::as_str));
    mend(q).or_else(|| mend(&swap(q))).map_or(Vec::new(), |q| find(&q, has))
}

/// Длиннее этого названий не ищут.
pub const LONG: usize = 40;

/// Номера страниц в `PAGES`, лучшие первыми. `q` маленькими буквами. `has`: есть ли сейчас такая вкладка.
pub fn find(q: &str, has: impl Fn(Tab) -> bool) -> Vec<usize> {
    let q = q.trim().replace('ё', "е");
    // длинное это уже не название страницы
    if !(2..=LONG).contains(&q.chars().count()) {
        return Vec::new();
    }
    let mut all: Vec<(u32, usize)> = PAGES
        .iter()
        .enumerate()
        .filter(|(_, p)| !matches!(p.go, Go::Isle(t) if !has(t)))
        .map(|(n, p)| (rate(p.name, p.also, &q), n))
        .filter(|x| x.0 > 0)
        .collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.into_iter().map(|x| x.1).take(4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> &'static str {
        find(q, |t| t != Tab::Music).first().map_or("-", |n| PAGES[*n].name.t())
    }

    #[test]
    fn finding() {
        for (q, want) in [
            ("блютуз", "Bluetooth"), (",k.nep", "Bluetooth"), ("bluetooth", "Bluetooth"), ("обновления", "Центр обновления Windows"), ("обновление", "Центр обновления Windows"), ("экран", "Экран"), ("звук", "Звук"), ("настройки звука", "Звук"),
            ("vpn", "VPN"), ("впн", "VPN"), ("мзт", "VPN"), ("принтер", "Принтеры и сканеры"), ("автозагрузка", "Автозагрузка"), ("удалить программу", "Установленные приложения"), ("удаление программы", "Установленные приложения"),
            ("обои", "Живые обои"), ("питомец", "Питомец"), ("кружки", "Кружки"), ("полка", "Полка"), ("отчёт", "Отчёт автору"), ("плашки", "События на островке"), ("версия островка", "Отчёт автору"), ("отчет", "Отчёт автору"), ("jnxtn", "Отчёт автору"), ("герц", "Частота обновления экрана"), ("тёмная тема", "Цвета Windows"),
            ("вай фай", "Wi-Fi"), ("wi-fi", "Wi-Fi"), ("пин-код", "Варианты входа"), ("панель управления", "Панель управления"), ("диспетчер устройств", "Диспетчер устройств"), ("диспетчер", "Диспетчер задач"), ("драйвера", "Диспетчер устройств"),
            ("место на диске", "Память устройства"), ("колонки", "Звук"), ("микшер", "Громкость программ"), ("удалённый рабочий стол", "Удалённый рабочий стол"), ("настройки", "Настройки островка"), ("параметры windows", "Параметры Windows"), ("настройки windows", "Параметры Windows"), ("открыть настройки", "Настройки островка"), ("мышь", "Мышь"), ("док", "Нижняя панель"),
            ("экранное время", "Экранное время"), ("экранное", "Экранное время"), ("сколько времени", "Экранное время"), ("сколько времени за компьютером", "Экранное время"), ("'rhfyyjt", "Экранное время"), ("сколько играл", "История игр"), ("время в игре", "История игр"), ("дата и время", "Дата и время"),
            ("скриншот", "Скриншоты"), ("снимок экрана", "Скриншоты"), ("crhbyijn", "Скриншоты"), ("ножницы", "Скриншоты"), ("модули", "Модули"), ("qr", "QR-код ссылки"), ("qr код", "QR-код ссылки"), ("куар", "QR-код ссылки"),
        ] {
            assert_eq!(first(q), want, "{q}: {:?}", find(q, |t| t != Tab::Music).iter().map(|n| PAGES[*n].name.t()).collect::<Vec<_>>());
        }
        // модуль убран: про него ни слова, и находится то, что было
        let focus = |q, on| find(q, |t| t != Tab::Focus || on).first().map_or("-", |n| PAGES[*n].name.t());
        assert_eq!(["фокус", "ajrec", "помодоро", "сосредоточиться"].map(|q| focus(q, true)), ["Фокус"; 4]);
        assert_eq!(["фокус", "помодоро"].map(|q| focus(q, false)), ["Не беспокоить", "-"]);
        let clip = |q, on| find(q, |t| t != Tab::Clip || on).first().map_or("-", |n| PAGES[*n].name.t());
        assert_eq!(["буфер", "буфер обмена", "скопированное", ",eath", "clipboard"].map(|q| clip(q, true)), ["Буфер обмена островка"; 5]);
        assert_eq!(["буфер", "буфер обмена", "clipboard"].map(|q| clip(q, false)), ["Буфер обмена"; 3]);
        let jot = |q, on| find(q, |t| t != Tab::Jot || on).first().map_or("-", |n| PAGES[*n].name.t());
        assert_eq!(["заметки", "дела", "список дел", "напоминания", "pfvtnrb"].map(|q| jot(q, true)), ["Заметки"; 5]);
        assert_eq!(["заметки", "список дел"].map(|q| jot(q, false)), ["-"; 2]);
        for q in ["", "з", "йцу", "программа 29", "google chrome", "steam", "муз", "яблоко", "zoom"] {
            assert_eq!(first(q), "-", "{q}");
        }
        assert_eq!(PAGES[find("музыка", |_| true)[0]].name.t(), "Музыка");
        let slip = |q| slips(q, |_| true).first().map_or("-", |n| PAGES[*n].name.t());
        assert_eq!(["обнавления", "блутуз", "питамец", "принтр", "диспечер", "йцу", "яблоко", "steam"].map(slip), ["Центр обновления Windows", "Bluetooth", "Питомец", "Принтеры и сканеры", "Диспетчер задач", "-", "-", "-"]);
    }

    #[test]
    fn english() {
        crate::lang::english(|| {
            for (q, want) in [
                ("bluetooth", "Bluetooth"), ("sound", "Sound"), ("sound settings", "Sound"), ("volume", "Sound"), ("display", "Display"), ("brightness", "Display"), ("windows update", "Windows Update"), ("startup", "Startup apps"), ("uninstall", "Installed apps"),
                ("wallpaper", "Live wallpaper"), ("pet", "Pet"), ("rings", "Rings"), ("shelf", "Shelf"), ("report", "Report to the author"), ("dark mode", "Windows colors"), ("printer", "Printers and scanners"), ("task manager", "Task manager"),
                ("device manager", "Device Manager"), ("mouse", "Mouse"), ("screen time", "Screen time"), ("screenshot", "Screenshots"), ("settings", "Ostrovok settings"), ("windows settings", "Windows settings"), ("open settings", "Ostrovok settings"), ("питомец", "Pet"),
            ] {
                assert_eq!(first(q), want, "{q}: {:?}", find(q, |t| t != Tab::Music).iter().map(|n| PAGES[*n].name.t()).collect::<Vec<_>>());
            }
            assert_eq!([first("chrome"), first("steam"), first("visual studio")], ["-"; 3]);
        });
    }

    #[test]
    fn list() {
        for (n, p) in PAGES.iter().enumerate() {
            assert!(!p.name.is_empty() && !p.also.is_empty() && !p.also.contains('ё') && p.also == p.also.to_lowercase(), "{}", p.name);
            // своей страницы у «Скриншотов» нет, их включают в «Модулях»
            assert!(!p.icon.is_empty() && PAGES[..n].iter().all(|o| o.name != p.name && (o.go != p.go || p.name.0 == "Скриншоты")), "дважды: {}", p.name);
        }
        assert!(PAGES.iter().filter(|p| matches!(p.go, Go::Win(_))).count() >= 60);
    }

    /// Знает ли эти адреса сама Windows. На сервере без «Параметров» проверять негде.
    #[test]
    #[ignore]
    fn addresses() {
        let root = std::env::var("SystemRoot").unwrap();
        let wide = std::fs::read(format!("{root}\\ImmersiveControlPanel\\SystemSettings.dll")).unwrap();
        let has = |t: &str| {
            let t: Vec<u8> = t.encode_utf16().flat_map(u16::to_le_bytes).collect();
            wide.windows(t.len()).any(|w| w == t)
        };
        for p in &PAGES {
            let Go::Win(to) = p.go else { continue };
            let ok = match to.strip_prefix("ms-settings:") {
                Some(page) => page.is_empty() || has(page),
                None => to == "windowsdefender:" || std::path::Path::new(&format!("{root}\\System32\\{to}")).exists(),
            };
            assert!(ok, "{}: {to}", p.name);
        }
    }
}
