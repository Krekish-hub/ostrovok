//! Настройки Windows и страницы самого островка: по каким словам их находит строка поиска.
use super::super::Tab;
use super::swap;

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
    pub name: &'static str,
    /// Другие слова через черту. Маленькими буквами, «ё» как «е».
    also: &'static str,
    pub go: Go,
    pub icon: &'static str,
}

const fn w(name: &'static str, also: &'static str, to: &'static str, icon: &'static str) -> Page {
    Page { name, also, go: Go::Win(to), icon }
}
const fn i(name: &'static str, also: &'static str, to: Tab, icon: &'static str) -> Page {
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
pub const PAGES: [Page; 90] = [
    // сам островок
    i("Живые обои", "обои|фон|заставка|рабочий стол|картинка|wallpaper", Tab::Wall, PIC),
    i("Питомец", "питомец|зверь|облачко|кот|наряд|pet|гуляет|танец|автомат", Tab::Pet, PAW),
    i("Кружки", "кружок|кольца|процессор|память|температура|видеокарта|датчики", Tab::Rings, RING),
    i("Полка", "файлы|shelf", Tab::Shelf, TRAY),
    i("Вид островка", "цвет|размер|углы|движение|внешний вид|тема|крупнее|скрыть островок|спрятать островок|капелька|в покое", Tab::Look, BRUSH),
    i("Нижняя панель", "док|dock|панель задач|панель внизу|снег|гирлянда", Tab::Dock, PILL),
    i("Модули", "модуль|части|компоненты|добавить|убрать|удалить|отключить лишнее|облегчить|modules", Tab::Mods, APPS),
    i("История игр", "игры|сколько играл|время в игре|статистика|games", Tab::Games, GAME),
    i("Отчёт автору", "отчет|журнал|ошибка|сбой|поддержка|report", Tab::Report, PAGE),
    i("Таймер", "таймер|засечь|будильник|timer", Tab::Timer, CLOCK),
    i("Фокус", "помодоро|сосредоточиться|круги работы|работа и отдых|focus|pomodoro", Tab::Focus, TARGET),
    i("Буфер обмена островка", "журнал буфера|скопированное|копирование|clipboard", Tab::Clip, BOARD),
    i("Скриншоты", "снимок экрана|снимки экрана|ножницы|принтскрин|print screen|screenshot", Tab::Mods, super::super::shot::FRAME),
    i("Заметки", "дела|список дел|напоминания|что сделать|notes|todo", Tab::Jot, TICKS),
    i("Музыка", "плеер|трек|песня|music", Tab::Music, NOTE),
    i("Уведомления островка", "сообщения|notifications", Tab::Notes, BELL),
    i("Настройки островка", "настройки|параметры|островок|запуск|settings", Tab::Settings, GEAR),
    Page { name: "Автозагрузка", also: "автозапуск|запуск|при включении|вместе с windows|startup", go: Go::Boot, icon: CHART },
    Page { name: "Диспетчер задач", also: "процессы|завершить|снять задачу|нагрузка|зависло|task manager", go: Go::Tasks, icon: CHART },
    w("Параметры Windows", "настройки windows|settings", "ms-settings:", GEAR),
    // связь
    w("Bluetooth", "блютуз|блютус|блютуф|наушники|устройства|подключить", "ms-settings:bluetooth", BLUE),
    w("Wi-Fi", "вайфай|вай фай|wifi|wi fi|беспроводная сеть|интернет", "ms-settings:network-wifi", NET),
    w("Сеть и интернет", "сеть|интернет|подключение|ip|network|айпи", "ms-settings:network-status", NET),
    w("Проводная сеть", "ethernet|кабель|dns|локальная сеть", "ms-settings:network-ethernet", NET),
    w("VPN", "впн|vpn", "ms-settings:network-vpn", LOCK),
    w("Мобильный хот-спот", "раздать интернет|точка доступа|хотспот|hotspot", "ms-settings:network-mobilehotspot", NET),
    w("Режим «в самолёте»", "самолет|авиарежим|airplane", "ms-settings:network-airplanemode", NET),
    w("Прокси", "proxy|прокси сервер", "ms-settings:network-proxy", NET),
    w("Использование данных", "трафик|лимит", "ms-settings:datausage", NET),
    w("Сетевые подключения", "сетевая карта|адаптер|ncpa", "ncpa.cpl", NET),
    // экран и звук
    w("Экран", "дисплей|монитор|разрешение|масштаб|яркость|display", "ms-settings:display", SCREEN),
    // после «Экрана»: по первым буквам чаще ищут его
    i("Экранное время", "сколько времени|сколько часов|время за компьютером|время в программах|статистика|screen time", Tab::Hours, HOURS),
    w("Частота обновления экрана", "герцы|герц|гц|герцовка|hz|частота", "ms-settings:display-advanced", SCREEN),
    w("Ночной свет", "теплый|синий свет|желтый|night", "ms-settings:nightlight", SCREEN),
    w("Графика", "видеокарта|производительность игр|hdr|graphics", "ms-settings:display-advancedgraphics", SCREEN),
    w("Проецирование", "беспроводной экран|трансляция|miracast", "ms-settings:project", SCREEN),
    w("Звук", "громкость|динамики|колонки|наушники|микрофон|аудио|sound", "ms-settings:sound", SOUND),
    w("Громкость приложений", "микшер|громкость программ|mixer", "ms-settings:apps-volume", SOUND),
    w("Звуковые устройства", "запись|воспроизведение|mmsys", "mmsys.cpl", SOUND),
    // система
    w("Центр обновления Windows", "обновления|обновление|апдейт|update", "ms-settings:windowsupdate", FRESH),
    w("Журнал обновлений", "история обновлений|удалить обновление", "ms-settings:windowsupdate-history", FRESH),
    w("Питание и батарея", "электропитание|сон|спящий режим|заряд|аккумулятор|power", "ms-settings:powersleep", POWER),
    w("Память устройства", "место на диске|хранилище|очистка диска|диск|очистить|storage", "ms-settings:storagesense", DISK),
    w("Диски и тома", "разделы|том|форматировать", "ms-settings:disksandvolumes", DISK),
    w("Управление дисками", "разделы диска|буква диска|diskmgmt", "diskmgmt.msc", DISK),
    w("О системе", "имя компьютера|характеристики|версия windows|железо|about", "ms-settings:about", GEAR),
    w("Уведомления Windows", "сообщения|всплывающие|notifications", "ms-settings:notifications", BELL),
    w("Не беспокоить", "фокусировка|тишина|focus", "ms-settings:quiethours", BELL),
    w("Многозадачность", "прикрепление окон|alt tab|рабочие столы|snap", "ms-settings:multitasking", SCREEN),
    w("Буфер обмена", "журнал буфера|копирование|clipboard", "ms-settings:clipboard", PAGE),
    w("Удалённый рабочий стол", "rdp|remote desktop", "ms-settings:remotedesktop", SCREEN),
    w("Восстановление", "сброс|вернуть компьютер|особые варианты загрузки|recovery", "ms-settings:recovery", FRESH),
    w("Устранение неполадок", "проблемы|починить|troubleshoot", "ms-settings:troubleshoot", GEAR),
    w("Активация Windows", "ключ|лицензия|activation", "ms-settings:activation", LOCK),
    w("Для разработчиков", "режим разработчика|developer", "ms-settings:developers", GEAR),
    w("Диспетчер устройств", "драйвер|драйверы|оборудование|device manager|devmgmt", "devmgmt.msc", GEAR),
    w("Службы", "сервисы|services", "services.msc", GEAR),
    w("Панель управления", "классическая|control panel", "control.exe", GEAR),
    w("Дополнительные параметры системы", "переменные среды|быстродействие|файл подкачки|sysdm", "sysdm.cpl", GEAR),
    w("Просмотр событий", "журнал windows|event viewer", "eventvwr.msc", PAGE),
    w("Планировщик заданий", "расписание|task scheduler", "taskschd.msc", CLOCK),
    // устройства
    w("Принтеры и сканеры", "принтер|печать|сканер|printer", "ms-settings:printers", PRINT),
    w("Мышь", "курсор|скорость мыши|колесико|mouse", "ms-settings:mousetouchpad", MOUSE),
    w("Тачпад", "сенсорная панель|жесты|touchpad", "ms-settings:devices-touchpad", MOUSE),
    w("Ввод", "клавиатура|автозамена|печать текста|typing", "ms-settings:typing", KEYS),
    w("Камеры", "вебкамера|веб камера|camera", "ms-settings:camera", EYE),
    w("Телефон", "мобильные устройства|андроид|айфон|phone link", "ms-settings:mobile-devices", SCREEN),
    w("Автозапуск дисков", "флешка|автовоспроизведение|autoplay", "ms-settings:autoplay", DISK),
    w("Игровые устройства", "геймпад|джойстик|контроллер|joy", "joy.cpl", GAME),
    // вид Windows
    w("Фон рабочего стола", "обои windows|картинка|рабочий стол", "ms-settings:personalization-background", BRUSH),
    w("Цвета Windows", "темная тема|светлая тема|темный режим|акцент|прозрачность|colors", "ms-settings:personalization-colors", BRUSH),
    w("Темы", "персонализация|значки рабочего стола|theme", "ms-settings:themes", BRUSH),
    w("Экран блокировки", "заставка|lock screen", "ms-settings:lockscreen", LOCK),
    w("Панель задач Windows", "значки панели|taskbar", "ms-settings:taskbar", SCREEN),
    w("Меню «Пуск» Windows", "пуск|start", "ms-settings:personalization-start", SCREEN),
    w("Шрифты", "шрифт|fonts", "ms-settings:fonts", PAGE),
    // программы, люди, время
    w("Установленные приложения", "удалить программу|удаление программ|деинсталляция|программы|приложения|uninstall|apps", "ms-settings:appsfeatures", APPS),
    w("Приложения по умолчанию", "браузер по умолчанию|чем открывать|сопоставление файлов|default", "ms-settings:defaultapps", APPS),
    w("Компоненты Windows", "дополнительные компоненты|features", "ms-settings:optionalfeatures", APPS),
    w("Варианты входа", "пароль|пин|пин код|отпечаток|windows hello|password|pin", "ms-settings:signinoptions", LOCK),
    w("Ваши данные", "учетная запись|аккаунт|профиль|аватар|account", "ms-settings:yourinfo", USER),
    w("Другие пользователи", "добавить пользователя|семья|users", "ms-settings:otherusers", USER),
    w("Дата и время", "часовой пояс|часы|time", "ms-settings:dateandtime", CLOCK),
    w("Язык и регион", "раскладка|язык|формат даты|language", "ms-settings:regionlanguage", KEYS),
    // игры, удобство, защита
    w("Игровой режим", "игры|game mode", "ms-settings:gaming-gamemode", GAME),
    w("Запись экрана в играх", "захваты|клипы|game bar|xbox", "ms-settings:gaming-gamedvr", GAME),
    w("Размер текста", "крупный шрифт|увеличить текст|буквы", "ms-settings:easeofaccess-display", EYE),
    w("Анимации Windows", "визуальные эффекты|полосы прокрутки|прозрачность", "ms-settings:easeofaccess-visualeffects", EYE),
    w("Безопасность Windows", "антивирус|защитник|вирусы|брандмауэр|defender|firewall", "windowsdefender:", LOCK),
    w("Доступ к камере и микрофону", "конфиденциальность|приватность|разрешения|микрофон|privacy", "ms-settings:privacy-webcam", LOCK),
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

fn rate(p: &Page, q: &str) -> u32 {
    let name = p.name.to_lowercase().replace('ё', "е");
    // лучшее: имя или одно из слов целиком начинается так, как набрано
    if name.starts_with(q) {
        return 9;
    }
    if p.also.split('|').any(|a| a.starts_with(q)) {
        return 8;
    }
    let one = |w: &str| {
        let own = words(&name).map(|h| near(h, w) * 2 + 1).filter(|k| *k > 1).max();
        own.max(words(p.also).map(|h| near(h, w) * 2).max()).unwrap_or(0)
    };
    // «открыть настройки звука»: важен только звук
    let extra = |w: &&str| !["открыть", "включить", "выключить", "настройки", "настройка", "параметры", "настроить", "изменить", "windows", "мой", "на", "в", "и", "не"].contains(w);
    let mut list: Vec<&str> = words(q).filter(extra).collect();
    if list.is_empty() {
        list = words(q).last().into_iter().collect();
    }
    list.into_iter().map(one).min().unwrap_or(0)
}

/// Номера страниц в `PAGES`, лучшие первыми. `q` маленькими буквами. `has`: есть ли сейчас такая вкладка.
pub fn find(q: &str, has: impl Fn(Tab) -> bool) -> Vec<usize> {
    let q = q.trim().replace('ё', "е");
    // длинное это уже не название страницы
    if !(2..=40).contains(&q.chars().count()) {
        return Vec::new();
    }
    let other = swap(&q).replace('ё', "е");
    let mut all: Vec<(u32, usize)> = PAGES
        .iter()
        .enumerate()
        .filter(|(_, p)| !matches!(p.go, Go::Isle(t) if !has(t)))
        .map(|(n, p)| (rate(p, &q).max(rate(p, &other)), n))
        .filter(|x| x.0 > 0)
        .collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.into_iter().map(|x| x.1).take(4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> &'static str {
        find(q, |t| t != Tab::Music).first().map_or("-", |n| PAGES[*n].name)
    }

    #[test]
    fn finding() {
        for (q, want) in [
            ("блютуз", "Bluetooth"), (",k.nep", "Bluetooth"), ("bluetooth", "Bluetooth"), ("обновления", "Центр обновления Windows"), ("обновление", "Центр обновления Windows"), ("экран", "Экран"), ("звук", "Звук"), ("настройки звука", "Звук"),
            ("vpn", "VPN"), ("впн", "VPN"), ("мзт", "VPN"), ("принтер", "Принтеры и сканеры"), ("автозагрузка", "Автозагрузка"), ("удалить программу", "Установленные приложения"), ("удаление программы", "Установленные приложения"),
            ("обои", "Живые обои"), ("питомец", "Питомец"), ("кружки", "Кружки"), ("полка", "Полка"), ("отчёт", "Отчёт автору"), ("отчет", "Отчёт автору"), ("jnxtn", "Отчёт автору"), ("герц", "Частота обновления экрана"), ("тёмная тема", "Цвета Windows"),
            ("вай фай", "Wi-Fi"), ("wi-fi", "Wi-Fi"), ("пин-код", "Варианты входа"), ("панель управления", "Панель управления"), ("диспетчер устройств", "Диспетчер устройств"), ("диспетчер", "Диспетчер задач"), ("драйвера", "Диспетчер устройств"),
            ("место на диске", "Память устройства"), ("колонки", "Звук"), ("микшер", "Громкость приложений"), ("удалённый рабочий стол", "Удалённый рабочий стол"), ("настройки", "Настройки островка"), ("параметры windows", "Параметры Windows"), ("настройки windows", "Параметры Windows"), ("открыть настройки", "Настройки островка"), ("мышь", "Мышь"), ("док", "Нижняя панель"),
            ("экранное время", "Экранное время"), ("экранное", "Экранное время"), ("сколько времени", "Экранное время"), ("сколько времени за компьютером", "Экранное время"), ("'rhfyyjt", "Экранное время"), ("сколько играл", "История игр"), ("время в игре", "История игр"), ("дата и время", "Дата и время"),
            ("скриншот", "Скриншоты"), ("снимок экрана", "Скриншоты"), ("crhbyijn", "Скриншоты"), ("ножницы", "Скриншоты"), ("модули", "Модули"),
        ] {
            assert_eq!(first(q), want, "{q}: {:?}", find(q, |t| t != Tab::Music).iter().map(|n| PAGES[*n].name).collect::<Vec<_>>());
        }
        // модуль убран: про него ни слова, и находится то, что было
        let focus = |q, on| find(q, |t| t != Tab::Focus || on).first().map_or("-", |n| PAGES[*n].name);
        assert_eq!(["фокус", "ajrec", "помодоро", "сосредоточиться"].map(|q| focus(q, true)), ["Фокус"; 4]);
        assert_eq!(["фокус", "помодоро"].map(|q| focus(q, false)), ["Не беспокоить", "-"]);
        let clip = |q, on| find(q, |t| t != Tab::Clip || on).first().map_or("-", |n| PAGES[*n].name);
        assert_eq!(["буфер", "буфер обмена", "скопированное", ",eath", "clipboard"].map(|q| clip(q, true)), ["Буфер обмена островка"; 5]);
        assert_eq!(["буфер", "буфер обмена", "clipboard"].map(|q| clip(q, false)), ["Буфер обмена"; 3]);
        let jot = |q, on| find(q, |t| t != Tab::Jot || on).first().map_or("-", |n| PAGES[*n].name);
        assert_eq!(["заметки", "дела", "список дел", "напоминания", "pfvtnrb"].map(|q| jot(q, true)), ["Заметки"; 5]);
        assert_eq!(["заметки", "список дел"].map(|q| jot(q, false)), ["-"; 2]);
        for q in ["", "з", "йцу", "программа 29", "google chrome", "steam", "муз", "яблоко", "zoom"] {
            assert_eq!(first(q), "-", "{q}");
        }
        assert_eq!(PAGES[find("музыка", |_| true)[0]].name, "Музыка");
    }

    #[test]
    fn list() {
        for (n, p) in PAGES.iter().enumerate() {
            assert!(!p.name.is_empty() && !p.also.is_empty() && !p.also.contains('ё') && p.also == p.also.to_lowercase(), "{}", p.name);
            // своей страницы у «Скриншотов» нет, их включают в «Модулях»
            assert!(!p.icon.is_empty() && PAGES[..n].iter().all(|o| o.name != p.name && (o.go != p.go || p.name == "Скриншоты")), "дважды: {}", p.name);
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
