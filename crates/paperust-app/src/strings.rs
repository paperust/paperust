//! Every text of the interface, in English and in Russian.
//!
//! A key names a text; [`Text::get`] gives it in a language. Both languages are written next
//! to each other, so neither table can miss a key. Texts with a number take it after the text
//! (`Section 3`).

use std::borrow::Cow;

/// Language of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Russian,
}

/// Bytes of unknown encoding, such as a network name, as text the renderer draws as it would
/// draw the bytes: each byte that is not part of valid UTF-8 becomes U+FFFD, as the renderer's
/// decoder reads it (`String::from_utf8_lossy` would merge a broken sequence into one).
pub(crate) fn shown_text(bytes: &[u8]) -> Cow<'_, str> {
    let mut text = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) if rest.len() == bytes.len() => return Cow::Borrowed(valid),
            Ok(valid) => {
                text.push_str(valid);
                return Cow::Owned(text);
            }
            Err(error) => {
                let (valid, after) = rest.split_at(error.valid_up_to());
                // Valid up to there, as the error says.
                text.push_str(std::str::from_utf8(valid).unwrap_or_default());
                let broken = error.error_len().unwrap_or(after.len());
                text.extend(std::iter::repeat_n(char::REPLACEMENT_CHARACTER, broken));
                rest = &after[broken..];
            }
        }
    }
}

macro_rules! texts {
    ($($key:ident => $english:literal, $russian:literal;)*) => {
        /// A text of the interface.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Text {
            $($key,)*
        }

        impl Text {
            /// Every key, for tests.
            #[cfg(test)]
            pub const ALL: &'static [Text] = &[$(Text::$key,)*];

            pub fn get(self, language: Language) -> &'static str {
                match (self, language) {
                    $(
                        (Text::$key, Language::English) => $english,
                        (Text::$key, Language::Russian) => $russian,
                    )*
                }
            }
        }
    };
}

texts! {
    // Library.
    SdCard => "SD card", "Карта памяти";
    EmptyFolder => "No folders or books here", "Здесь нет папок и книг";
    Recent => "Recent", "Недавние";
    // Russian hints are shorter: the library's hint follows the platform's footer on one line.
    HintOpen => "Up/Down: move, Power: open, hold: sleep", "Power: открыть, удерж.: сон";
    // Reading statistics.
    Progress => "Progress", "Прочитано";
    TimeRead => "Time read", "Время чтения";
    Sessions => "Sessions", "Сеансы";
    PagesTurned => "Pages turned", "Перелистано страниц";
    SecondsUnit => "s", "с";
    MinutesUnit => "m", "мин";
    HoursUnit => "h", "ч";
    HintReturn => "Power: back, hold: sleep", "Power: назад, удерж.: сон";
    // Home screen.
    Read => "Read", "Читать";
    NoBookOpen => "No book open", "Нет открытой книги";
    PressLibraryToExplore => "Press \"Library\" to explore", "Нажмите «Библиотека», чтобы выбрать книгу";
    NoCover => "No Cover", "Нет обложки";
    ApplyAndReturnHome => "Apply and return", "Применить и вернуться";
    // Book menu.
    ContinueReading => "Continue reading", "Продолжить чтение";
    Library => "Library", "Библиотека";
    Settings => "Settings", "Настройки";
    GoToRow => "Go to...", "Перейти...";
    Statistics => "Statistics", "Статистика";
    AddBookmark => "Add bookmark", "Добавить закладку";
    RemoveBookmark => "Remove bookmark", "Убрать закладку";
    BookmarksFull => "Bookmarks are full", "Закладки заполнены";
    Section => "Section", "Раздел";
    ChaptersStillFound => "(chapters are still being found)", "(главы ещё ищутся)";
    NotesOnPage => "Notes on this page", "Сноски на странице";
    Note => "Note", "Сноска";
    NoteHint => "Back: close", "Назад: закрыть";
    NoteNotFound => "Note not found", "Сноска не найдена";
    NoteNoMemory => "Not enough memory for the note", "Не хватает памяти для сноски";
    OpeningNote => "Opening the note", "Открытие сноски";
    LinksOnPage => "Links on this page", "Ссылки на странице";
    ReturnFromLink => "Return", "Вернуться";
    FollowingLink => "Following the link", "Переход по ссылке";
    FindingLinkTarget => "Finding where the link leads", "Поиск места, куда ведёт ссылка";
    LayingOutToLink => "Laying out the book up to the link", "Книга раскладывается до ссылки";
    LinkNotFound => "Link not found", "Ссылка не найдена";
    LinkNoMemory => "Not enough memory for the link", "Не хватает памяти для ссылки";
    LinkOutside => "Link out of the book", "Ссылка вне книги";
    LinkWeb => "web", "веб";
    SearchRow => "Search in the book", "Поиск в книге";
    SearchResults => "Search results", "Результаты поиска";
    NextMatch => "Next match", "Следующее совпадение";
    PreviousMatch => "Previous match", "Предыдущее совпадение";
    Search => "Search", "Поиск";
    NewSearch => "New search", "Новый поиск";
    SearchFurther => "Search further", "Искать дальше";
    NextMatches => "Next matches", "Следующие совпадения";
    NothingFound => "Nothing found", "Ничего не найдено";
    SearchingBook => "Searching the book", "Поиск по книге";
    Found => "Found", "Найдено";
    LayingOutToMatch => "Laying out the book up to the match", "Книга раскладывается до совпадения";
    SearchNoMemory => "Not enough memory for the search", "Не хватает памяти для поиска";
    NoMoreMatches => "No more matches", "Больше совпадений нет";
    // Reading settings.
    Back => "Back", "Назад";
    // Applications and games.
    Apps => "Apps", "Приложения";
    Open => "Open", "Открыть";
    Menu => "Menu", "Меню";
    Retry => "Retry", "Повторить";
    Cancel => "Cancel", "Отмена";
    Score => "Score", "Счёт";
    GameTouchHint => "Swipe or tap an arrow", "Проведите или коснитесь стрелки";
    GameButtonHint => "Use direction buttons", "Двигайте кнопками";
    GameResume => "Resume", "Продолжить";
    NewGame => "New game", "Новая игра";
    GameRestart => "Start a new game?", "Начать новую игру?";
    GameContinue => "Continue", "Играть дальше";
    GameOver => "Game over", "Игра окончена";
    GameLoadError => "Cannot load game", "Не удалось загрузить игру";
    GameClearError => "Cannot clear save", "Не удалось стереть сохранение";
    GameDiscard => "Discard changes", "Не сохранять";
    GameKeepSave => "Old save may remain", "Может остаться старое сохранение";
    // Saved Wi-Fi networks.
    WifiNetworks => "Wi-Fi networks", "Сети Wi-Fi";
    AddNetwork => "Add", "Добавить";
    EditNetwork => "Edit", "Изменить";
    MoveUp => "Move up", "Выше";
    MoveDown => "Move down", "Ниже";
    ForgetNetwork => "Forget", "Забыть";
    EnterSsid => "SSID", "Имя сети";
    EnterPassword => "Enter Password", "Введите пароль";
    InvalidSsid => "SSID: 1-32 characters", "Имя сети: 1–32 символа";
    SsidAlreadySaved => "Already saved", "Уже сохранена";
    SaveFailed => "Save failed", "Не удалось сохранить";
    NetworkLimit => "Network limit reached", "Больше сетей не сохранить";
    Select => "Select", "Выбрать";
    // File transfer.
    FileTransfer => "File transfer", "Передача файлов";
    NetworkMode => "Network Mode", "Режим сети";
    RecentNetwork => "Recent", "Недавние сети";
    JoinNetwork => "Join Network", "Подключиться к сети";
    CreateHotspot => "Create Hotspot", "Создать точку доступа";
    SelectNetwork => "Select Network", "Выберите сеть";
    Scanning => "Scanning...", "Поиск сетей...";
    InitializingWifi => "Initializing WiFi...", "Запуск Wi-Fi...";
    NoNetworksFound => "No networks found", "Сети не найдены";
    Scan => "Scan", "Искать снова";
    SavePasswordQuestion => "Save Password?", "Сохранить пароль?";
    SavePasswordMsg => "Save password for this network?", "Сохранить пароль для этой сети?";
    ConnectionFailed => "Connection failed", "Не удалось подключиться";
    Connecting => "Connecting...", "Подключение...";
    HotspotFailed => "Failed to start hotspot", "Не удалось создать точку доступа";
    WebServer => "Web Server", "Веб-сервер";
    ServerStopped => "Server stopped", "Сервер остановлен";
    NetworkPassword => "Password", "Пароль";
    AccessCode => "Access code", "Код доступа";
    HintStopServer => "Back or Power: stop the server", "Назад или Power: остановить сервер";
    // Calibre.
    CalibreSync => "Calibre Sync", "Синхронизация с Calibre";
    WaitingForCalibre => "Waiting for Calibre...", "Ожидание Calibre...";
    CalibreHelp => "In Calibre: Connect/share > Wireless device", "В Calibre: «Подключить/поделиться» > «Беспроводное устройство»";
    ConnectedToCalibre => "Connected to Calibre", "Подключено к Calibre";
    Receiving => "Receiving...", "Получение...";
    BooksReceived => "Books received:", "Получено книг:";
    Kilobytes => "KB", "КБ";
    CalibreNotFound => "Calibre not found", "Calibre не найден";
    DisconnectedRestart => "Disconnected. Restart?", "Отключено. Начать снова?";
    CalibreFailed => "Connection to Calibre failed", "Ошибка связи с Calibre";
    CalibreCardFailed => "Could not save the book", "Не удалось сохранить книгу";
    CalibreWrongPassword => "Wrong password: change it in Settings", "Неверный пароль: измените его в настройках";
    CalibrePassword => "Calibre password", "Пароль Calibre";
    SetPassword => "Set", "Задать";
    ChangePassword => "Change", "Изменить";
    ClearPassword => "Clear", "Удалить";
    PasswordSet => "Set", "Задан";
    PasswordNotSet => "None", "Нет";
    LinkLost => "Wi-Fi connection lost", "Связь Wi-Fi потеряна";
    HintStopCalibre => "Back or Power: stop", "Назад или Power: остановить";
    HintRestartCalibre => "Power: restart, Back: leave", "Power: заново, Назад: выйти";
    // Firmware update.
    FirmwareUpdate => "Firmware update", "Обновление прошивки";
    FirmwareWarning => "Do not power off or remove the SD card during the update", "Не выключайте устройство и не вынимайте карту во время обновления";
    FirmwareFound => "Found /firmware.bin", "Найден /firmware.bin";
    NoFirmwareFile => "No /firmware.bin on the SD card", "На карте нет /firmware.bin";
    FlashingUpdate => "Updating...", "Обновление...";
    UpdateComplete => "Update complete! Restarting...", "Обновлено! Перезапуск...";
    UpdateFailed => "Update failed", "Обновить не удалось";
    UpdateWrongDevice => "Wrong firmware", "Прошивка не для этого устройства";
    UpdateUnsigned => "Firmware is not signed", "Прошивка не подписана";
    UpdateBadSignature => "Firmware signature is not valid", "Подпись прошивки неверна";
    UpdateUnsignedForeign => "Not signed and not Paperust", "Не подписана и не Paperust";
    UpdateHoldPower => "Hold Power 3 s to install it anyway", "Удерживайте Power 3 с, чтобы всё же установить";
    PressAnyButton => "Press any button to continue", "Нажмите любую кнопку";
    HintRunUpdate => "Power: update, Up/Down: back", "Power: обновить, вверх/вниз: назад";
    HintAnyButtonBack => "Any button: back", "Любая кнопка: назад";
    FirmwareUpdateInProgress => "Firmware update in progress", "Идёт обновление прошивки";
    DoNotPowerOff => "Do not power off", "Не выключайте устройство";
    ForcedFileKept => "Could not remove /force_update.bin: the current firmware stays. Remove the file on a computer.", "Не удалось удалить /force_update.bin: остаётся текущая прошивка. Удалите файл на компьютере.";
    // The update over Wi-Fi.
    WifiUpdate => "Update over Wi-Fi", "Обновление по Wi-Fi";
    CheckingUpdate => "Checking for an update...", "Проверка обновления...";
    UpToDate => "No newer version found", "Новой версии нет";
    NewVersion => "New version", "Новая версия";
    ThisVersion => "Installed", "Установлена";
    Downloading => "Downloading...", "Загрузка...";
    Megabytes => "MB", "МБ";
    ReleaseUnreachable => "Could not reach the update server", "Сервер обновлений недоступен";
    ReleaseNotTrusted => "The update is not signed by Paperust", "Обновление не подписано Paperust";
    ReleaseNotStored => "Could not write the update to the card", "Не удалось записать обновление на карту";
    HintDownload => "Power: download and install, Back: leave", "Power: загрузить и установить, Назад: выйти";
    // LocalSend.
    LocalSend => "LocalSend", "LocalSend";
    WaitingForFiles => "Waiting for files...", "Ожидание файлов...";
    FilesReceived => "Files received:", "Получено файлов:";
    FileNotReceived => "The last file did not arrive whole", "Последний файл получен не полностью";
    DeviceName => "Device:", "Устройство:";
    EncryptionOff => "Turn encryption off in LocalSend settings.", "Выключите шифрование в настройках LocalSend.";
    LocalSendFailed => "LocalSend start failed", "Не удалось запустить LocalSend";
    // The printer.
    Printer => "Printer", "Принтер";
    WaitingForPrint => "Waiting for print...", "Ожидание печати...";
    Printing => "Printing...", "Печать...";
    PagesPrinted => "Pages printed:", "Напечатано страниц:";
    Printouts => "Printouts:", "Отпечатков:";
    PrintFailed => "The last job did not print", "Последнее задание не напечатано";
    PrinterFailed => "Printer start failed", "Не удалось запустить принтер";
    // Book catalogs (OPDS).
    Catalogs => "Book catalogs", "Каталоги книг";
    OpenCatalog => "Open", "Открыть";
    CatalogAddress => "Catalog address", "Адрес каталога";
    CatalogUser => "User name, empty for none", "Имя (можно пусто)";
    InvalidAddress => "Not an address", "Неверный адрес";
    InvalidUser => "No colon in a user name", "Имя без двоеточия";
    CatalogKnown => "Already in the list", "Уже в списке";
    CatalogLimit => "No more catalogs fit", "Больше каталогов не сохранить";
    CatalogTooLong => "Too long: edit catalogs.txt", "Длинный адрес: правьте catalogs.txt";
    AddressTooLong => "The address is too long", "Адрес слишком длинный";
    CatalogsUnreadable => "Cannot read catalogs.txt", "Не читается catalogs.txt";
    DeleteCatalog => "Forget the catalog?", "Забыть каталог?";
    MoreEntries => "More", "Ещё";
    NextPart => "Next page", "Следующая страница";
    NoFormat => "No format the reader opens", "Нет подходящего формата";
    LoadingCatalog => "Loading the catalog...", "Загрузка каталога...";
    BookSaved => "The book is on the card", "Книга на карте памяти";
    CatalogUnreachable => "Could not reach the catalog", "Каталог недоступен";
    CatalogNeedsTls => "This address needs HTTPS, which this device does not have", "Адресу нужен HTTPS, которого на этом устройстве нет";
    CatalogPassword => "The catalog wants another user name or password", "Каталог требует другое имя или пароль";
    CatalogRefused => "The server answered with an error:", "Сервер ответил ошибкой:";
    NotACatalog => "No OPDS catalog at this address", "По этому адресу нет каталога OPDS";
    NotTheBook => "The server sent something else instead of the book", "Вместо книги сервер прислал другое";
    CatalogTooLarge => "The answer is too large", "Ответ слишком велик";
    CardFull => "No room on the card", "На карте нет места";
    BookNotStored => "Could not write to the card", "Не удалось записать на карту";
    HintDownloadBook => "Power: download, Back: return", "Power: загрузить, Назад: вернуться";
    HintTryAgain => "Power: try again, Back: return", "Power: ещё раз, Назад: вернуться";
    InvalidImage => "Invalid image", "Неверное изображение";
    HintPrintouts => "Up/Down: pages, Back: return", "Вверх/вниз: листать, Назад: вернуться";
    Yes => "Yes", "Да";
    No => "No", "Нет";
    // The question after the one-time import of the PapyriX settings and Wi-Fi networks.
    ImportedFromPapyrix => "Imported from PapyriX", "Импорт из PapyriX";
    ErasePapyrixFiles => "Erase the imported PapyriX files from the card?", "Удалить импортированные файлы PapyriX с карты?";
    ApplyAndReturn => "Apply and return to the book", "Применить и вернуться к книге";
    // The hints of a list of values over the settings: the X3 and the X4, the X4 Pro with its
    // touch screen, and without it (no Back key: Power on the marked value keeps it).
    HintPickButtons => "Left/Right: page, Confirm: set, Back: cancel", "Влево/вправо: листать, Confirm: задать, Back: отмена";
    HintPickTouch => "Tap a value to set it, Back: cancel", "Коснитесь значения, Back: отмена";
    HintPickPower => "Up/Down: move, hold: page, Power: set", "Вверх/вниз: выбор, удерж.: листать, Power: задать";
    // The hints of the level of the front light.
    HintLevelButtons => "Left/Right: −/+, Confirm: done, Back: cancel", "Влево/вправо: −/+, Confirm: готово, Back: отмена";
    HintLevelTouch => "Tap −/+ or the bar, Back: cancel", "Коснитесь −/+ или шкалы, Back: отмена";
    HintLevelPower => "Up/Down: −/+, Power: done", "Вверх/вниз: −/+, Power: готово";
    Done => "Done", "Готово";
    // The sample under the values of the layout.
    Sample => "The ferry left at dawn, and the lights of the harbour went out one by one. On the deck an old man was reading aloud to no one in particular.", "Паром отошёл на рассвете, и огни гавани гасли один за другим. На палубе старик читал вслух, ни к кому не обращаясь.";
    // The groups of the settings, and their rows back.
    GroupReading => "Reading", "Чтение";
    GroupDisplay => "Display", "Экран";
    GroupClock => "Clock & time", "Часы и время";
    GroupDevice => "Device", "Устройство";
    GroupNetwork => "Network", "Сеть";
    AllSettings => "All settings", "Все настройки";
    WifiShort => "Wi-Fi", "Wi-Fi";
    HintSettingsButtons => "Confirm: choose, Left/Right: change, Back: back", "Confirm: выбрать, влево/вправо: изменить, Back: назад";
    HintSettingsTouch => "Tap a row to choose it, Back: back", "Коснитесь строки, Back: назад";
    HintChange => "Up/Down: move, Power: change, hold: sleep", "Вверх/вниз: выбор, Power: изменить, удерж.: сон";
    FontSize => "Font size", "Размер шрифта";
    ExtraSmall => "Extra small", "Очень мелкий";
    Small => "Small", "Мелкий";
    Medium => "Medium", "Средний";
    Large => "Large", "Крупный";
    Alignment => "Alignment", "Выравнивание";
    Justified => "Justified", "По ширине";
    Left => "Left", "По левому краю";
    LineSpacing => "Line spacing", "Межстрочный интервал";
    Tight => "Tight", "Плотный";
    Normal => "Normal", "Обычный";
    Wide => "Wide", "Широкий";
    Indent => "First-line indent", "Абзацный отступ";
    NoIndent => "None", "Нет";
    SmallIndent => "Small", "Малый";
    NormalIndent => "Normal", "Обычный";
    LargeIndent => "Large", "Большой";
    Hyphenation => "Hyphenation", "Переносы";
    On => "On", "Вкл.";
    Off => "Off", "Выкл.";
    Margins => "Page margins", "Поля страницы";
    Narrow => "Narrow", "Узкие";
    NormalMargins => "Normal", "Обычные";
    WideMargins => "Wide", "Широкие";
    Smoothing => "Text smoothing", "Сглаживание текста";
    Orientation => "Reading orientation", "Ориентация";
    Portrait => "Portrait", "Книжная";
    LandscapeClockwise => "Landscape CW", "Альбом. по час.";
    Inverted => "Inverted", "Перевёрнутая";
    LandscapeCounterClockwise => "Landscape CCW", "Альбом. против час.";
    Font => "Font", "Шрифт";
    BooksFolder => "Books folder", "Папка книг";
    BuiltInFont => "Built-in", "Встроенный";
    LanguageSetting => "Language", "Язык";
    // A language is named in itself.
    English => "English", "English";
    Russian => "Русский", "Русский";
    // Go to.
    GoTo => "Go to", "Перейти";
    HintGo => "Up/Down: move, Power: go, hold: sleep", "Вверх/вниз: выбор, Power: перейти, удерж.: сон";
    LayingOutToEnd => "Laying out the book to its end", "Книга раскладывается до конца";
    // The page of a book.
    ImagePlaceholder => "[Image]", "[Рисунок]";
    EmptyBook => "the book has no text", "в книге нет текста";
    CannotReadBook => "cannot read the book", "книга не читается";
    // Messages.
    CannotRead => "Cannot read", "Не удалось прочитать";
    Sleeping => "Sleeping", "Сон";
    SleepScreen => "Sleep screen", "Экран сна";
    AutoSleep => "Auto sleep", "Автосон";
    ClockOnBattery => "Clock on battery", "Часы от батареи";
    PowerSaving => "Power saving", "Экономия";
    Minutes5 => "5 min", "5 мин";
    Minutes10 => "10 min", "10 мин";
    Minutes15 => "15 min", "15 мин";
    Minutes30 => "30 min", "30 мин";
    Never => "Never", "Никогда";
    Brightness => "Brightness", "Яркость";
    Warmth => "Warmth", "Теплота";
    LightTimer => "Light timer", "Таймер подсветки";
    SmoothLight => "Smooth light", "Плавная подсветка";
    Seconds30 => "30 s", "30 с";
    Minutes1 => "1 min", "1 мин";
    Minutes2 => "2 min", "2 мин";
    SleepCover => "Cover", "Обложка";
    SleepMessage => "Text", "Текст";
    SleepCustomImage => "Custom image", "Своя картинка";
    Theme => "Theme", "Тема";
    ThemeLight => "Light", "Светлая";
    ThemeDark => "Dark", "Тёмная";
    HoldPowerToWake => "Hold Power to wake", "Держите Power, чтобы проснуться";
    ApplyingSettings => "Applying settings", "Применение настроек";
    OpeningBook => "Opening the book", "Открытие книги";
    FindingThePlace => "Finding the place where reading stopped", "Поиск места, где остановилось чтение";
    LayingOutAgain => "Laying out the book again", "Книга раскладывается заново";
    BackToYourPage => "Wi-Fi is off: back to your page", "Wi-Fi выключен: возврат к странице";
    OneNetworkService => "One network service at a time", "Одна сетевая служба за раз";
    LeaveTheRunningService => "Leave the one running first", "Сначала закройте запущенную";
    // The clock shown asleep on external power, and its settings.
    ClockFormat => "Clock", "Часы";
    Hours24 => "24-hour", "24 часа";
    Hours12 => "12-hour", "12 часов";
    DateFormat => "Date format", "Формат даты";
    DateYmd => "YYYY/MM/DD", "ГГГГ/ММ/ДД";
    DateDmy => "DD/MM/YYYY", "ДД/ММ/ГГГГ";
    DateMdy => "MM/DD/YYYY", "ММ/ДД/ГГГГ";
    DateDmyDots => "DD.MM.YYYY", "ДД.ММ.ГГГГ";
    TimeZone => "Time zone", "Часовой пояс";
    // The regions of the time zone picker; the cities keep the English names of tzdata.
    AllRegions => "All regions", "Все регионы";
    RegionEurope => "Europe", "Европа";
    RegionAsia => "Asia", "Азия";
    RegionAmerica => "America", "Америка";
    RegionAfrica => "Africa", "Африка";
    RegionAustraliaPacific => "Australia and Pacific", "Австралия и Океания";
    RegionAtlanticIndian => "Atlantic and Indian Ocean", "Атлантика и Индийский океан";
    RegionUtc => "UTC and fixed offsets", "UTC и постоянные смещения";
    TimeNotSet => "Time not synced", "Время не установлено";
    SyncTime => "Sync time", "Синхронизировать время";
    SyncingTime => "Syncing time...", "Синхронизация времени...";
    TimeSet => "Time set", "Время установлено";
    TimeSyncFailed => "Time sync failed", "Не удалось получить время";
    Sunday => "SUN", "ВС";
    Monday => "MON", "ПН";
    Tuesday => "TUE", "ВТ";
    Wednesday => "WED", "СР";
    Thursday => "THU", "ЧТ";
    Friday => "FRI", "ПТ";
    Saturday => "SAT", "СБ";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages() {
        for text in Text::ALL {
            for language in [Language::English, Language::Russian] {
                let value = text.get(language);
                assert!(!value.is_empty() && value.trim() == value, "{text:?} in {language:?}");
            }
        }
    }

    #[test]
    fn russian_texts_are_russian() {
        // Except the names of the buttons, of the languages, of LocalSend, the name of an
        // application, and of Wi-Fi, every Russian text has Cyrillic letters.
        for text in Text::ALL.iter().filter(|text| !matches!(text, Text::English | Text::LocalSend | Text::WifiShort)) {
            let russian = text.get(Language::Russian);
            assert!(
                russian.chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)) || c == 'ё'),
                "{text:?}: {russian}"
            );
        }
    }

    #[test]
    fn the_interface_fonts_have_every_letter() {
        use paperust_builtin_fonts as builtin;
        use paperust_fonts::Style;
        let family = |id: paperust_gfx::FontId| {
            builtin::families().iter().find(|(font, _)| *font == id).map(|(_, family)| family).unwrap()
        };
        // Lists use the UI font (titles in bold), footers the small one, message titles the
        // large reader font in bold; the page placeholder is in the reader fonts.
        let mut fonts = vec![
            family(builtin::UI).font(Style::Regular),
            family(builtin::UI).font(Style::Bold),
            family(builtin::SMALL).font(Style::Regular),
        ];
        fonts.extend(
            [builtin::READER_XSMALL, builtin::READER_SMALL, builtin::READER_MEDIUM, builtin::READER_LARGE]
                .map(|id| family(id).font(Style::Regular)),
        );
        fonts.push(family(builtin::READER_LARGE).font(Style::Bold));
        for text in Text::ALL {
            for language in [Language::English, Language::Russian] {
                for c in text.get(language).chars().filter(|c| *c != ' ') {
                    for font in &fonts {
                        assert!(font.glyph(u32::from(c)).is_some(), "{c:?} of {text:?} is missing");
                    }
                }
            }
        }
    }

    /// String literals of the code of a source file: not in comments and not in its tests.
    fn literals(source: &str) -> Vec<String> {
        let code = source.replace("\r\n", "\n");
        let code = code.split("#[cfg(test)]\nmod tests").next().unwrap_or(&code).to_string();
        let mut literals = Vec::new();
        let mut chars = code.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '/' if chars.peek() == Some(&'/') => {
                    // A comment to the end of the line.
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                '\'' => {
                    // A character literal ('"', '\'') or a lifetime: skip what cannot open a
                    // string.
                    let mut taken = String::new();
                    while let Some(&next) = chars.peek() {
                        if taken.len() > 4 || next == '\n' {
                            break;
                        }
                        chars.next();
                        taken.push(next);
                        if next == '\'' && !taken.ends_with("\\'") {
                            break;
                        }
                    }
                }
                '"' => {
                    let mut literal = String::new();
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                                literal.push('_');
                            }
                            '"' => break,
                            c => literal.push(c),
                        }
                    }
                    literals.push(literal);
                }
                _ => {}
            }
        }
        literals
    }

    #[test]
    fn bytes_are_shown_as_the_renderer_decodes_them() {
        assert!(matches!(shown_text("Кафе".as_bytes()), Cow::Borrowed("Кафе")));
        // One U+FFFD per byte of a broken sequence, an overlong form, a surrogate, a cut end.
        assert_eq!(shown_text(b"ab\xE2\x82c"), "ab\u{FFFD}\u{FFFD}c");
        assert_eq!(shown_text(b"\xC0\x80"), "\u{FFFD}\u{FFFD}");
        assert_eq!(shown_text(b"\xED\xA0\x80x"), "\u{FFFD}\u{FFFD}\u{FFFD}x");
        assert_eq!(shown_text(b"x\xF0\x9F"), "x\u{FFFD}\u{FFFD}");
        assert_eq!(shown_text(b"\xFFok"), "\u{FFFD}ok");
    }

    #[test]
    fn literals_are_found_outside_comments_and_characters() {
        let source = "let a = \"Hello world\"; // \"comment\"\nlet b = '\"'; let c = '\\''; f::<'static>(\"x\\\"y\");\n#[cfg(test)]\nmod tests { \"test\" }";
        assert_eq!(literals(source), ["Hello world", "x_y"]);
    }

    /// Hints fit the footer line, the library's after a platform footer of the firmware's
    /// length; the English one was too long before this table and is left as it was.
    #[test]
    fn hints_fit_the_footer() {
        use paperust_builtin_fonts as builtin;
        use paperust_fonts::Style;
        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let view = renderer.view(paperust_gfx::Orientation::Portrait);
        let room = view.screen_width() - 2 * paperust_ui::list::MARGIN;
        let width = |text: &str| view.text_width(builtin::SMALL, text, Style::Regular);
        for language in [Language::English, Language::Russian] {
            for hint in [
                Text::HintOpen,
                Text::HintChange,
                Text::HintGo,
                Text::HintStopServer,
                Text::HintStopCalibre,
                Text::HintRestartCalibre,
                Text::HintPrintouts,
                Text::HintDownloadBook,
                Text::HintTryAgain,
            ] {
                assert!(width(hint.get(language)) <= room, "{hint:?} in {language:?}");
            }
        }
        let library = format!("Paperust 0.1.0 X4 Pro    {}", Text::HintOpen.get(Language::Russian));
        assert!(width(&library) <= room, "{library}");
    }

    /// The title over the keyboard keeps the whole of what the fields of a catalog are called.
    #[test]
    fn keyboard_titles_are_shown_whole() {
        for language in [Language::English, Language::Russian] {
            for title in [
                Text::CatalogAddress,
                Text::CatalogUser,
                Text::EnterPassword,
                Text::Search,
                Text::InvalidAddress,
                Text::InvalidUser,
                Text::AddressTooLong,
                Text::CatalogKnown,
                Text::SaveFailed,
            ] {
                let title = title.get(language);
                assert!(title.len() <= paperust_ui::KeyboardView::MAX_TITLE_LEN, "{title}");
            }
        }
    }

    /// The question after the PapyriX import fits the two lines of its dialog in portrait.
    #[test]
    fn the_import_question_fits_its_dialog() {
        use paperust_builtin_fonts as builtin;
        use paperust_fonts::Style;
        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let renderer = renderer.view(paperust_gfx::Orientation::Portrait);
        // `Dialog::draw` wraps the message at the dialog's width less its margins.
        let line = renderer.screen_width() - 60 - 40;
        for language in [Language::English, Language::Russian] {
            let message = Text::ErasePapyrixFiles.get(language);
            let lines = renderer.wrap_text_with_hyphenation(builtin::UI, message, line, 2, Style::Regular);
            // Whole: not cut with "...", no word split.
            assert_eq!(lines.join(&b' '), message.as_bytes(), "{language:?}");
        }
    }

    /// The interface writes no text of its own: every string literal with words in it outside
    /// this table is one of these, which are not interface texts (file names and keys, error
    /// reasons that carry the system's own text, and diagnostics of the reader's own faults).
    #[test]
    fn no_interface_literals_outside_the_table() {
        const TECHNICAL: &[&str] = &[
            "__MACOSX",
            // The update over Wi-Fi: its name in the log, and a size in megabytes.
            "update check",
            "update download",
            "{}.{} {}",
            // The layout thread: its feature, its files, its name and a line of the log.
            "layout-thread",
            "worker/none.rs",
            "only the thread reads them",
            "layout",
            "layout: no thread ({error})",
            // Saves of the applications.
            "apps",
            "bak",
            "2048.txt",
            "cells",
            "score",
            "won",
            "# Paperust 2048: tiles as powers of two, 0 empty_cells={}_score={}_won={}_",
            "fingerprint",
            "complete",
            "fingerprint={}_complete={}_",
            "events",
            "events=1_",
            "hyphen",
            "hyphen={hyphen}",
            "layout_{}",
            // The place and the bookmarks as positions, and the keys of the older form.
            "pos",
            "pos={}_",
            "positions",
            "guess",
            "{}_guess=1_",
            "page",
            "chapter",
            "permille",
            "percent",
            "percent={}_",
            "path",
            "entry",
            "path={}_entry={}_",
            ".config/paperust",
            ".config/paperust/cache",
            ".config/paperust/settings.txt",
            // The custom sleep image and its frame.
            "sleep",
            "image",
            "frame.bmp",
            "frame.src",
            "ok",
            "failed",
            "part",
            // Panics of helpers that only tests use.
            "no book is open",
            "the page is stored",
            "pages.bin",
            "cache.txt",
            "position.txt",
            "sections.txt",
            "bookmarks.txt",
            "last-book.txt",
            "recent.txt",
            ".paperust",
            // The name of the reader on the home screen, the same in every language.
            "Paperust",
            "books",
            "books_folder",
            "{BOOKS_FOLDER_KEY}=/{}_",
            // Font files; their load errors are not shown, the built-in font is used instead.
            "fonts",
            "regular.epdfont",
            "bold.epdfont",
            "too large",
            "not a font name",
            "not a font name: {}",
            "reading-stats.txt",
            "settings.txt",
            "cache",
            "images",
            "tmp",
            // The pictures of a book converted for the page, their markers and temporary files.
            "{hash:016x}.bmp",
            "{hash:016x}.failed",
            ".tmp_{hash:016x}.img",
            "{hash:016x}.bmp.part",
            // What a marker holds: the cause, and the budget a picture was too large for.
            "toolarge {} {}x{}",
            "failed",
            "toolarge",
            // The cover of a book and its thumbnail, the marks of a search that found nothing.
            "cover.bmp",
            "thumb.bmp",
            ".cover.failed",
            ".thumb.failed",
            "{COVER_FILE}.part",
            "{THUMBNAIL_FILE}.part",
            "cache: {error}",
            "cannot open: {error}",
            "bookmarks: {error}",
            "cannot open the archive: {error}",
            "the reader font is missing",
            "pagination made no progress",
            "the font cannot be read",
            "[Page ",
            // Where LocalSend files and printouts go, and the printer's uri.
            "/received",
            "/printouts",
            "print-",
            ".bmp",
            "ipp://{}:{PRINTER_PORT}/ipp/print",
            // The 12-hour clock marks it in every language, as the clock face does.
            "AM",
            "PM",
            // The address of the web server, and `Debug` of the requests to the radio.
            "http://{}/",
            // The Wi-Fi network in the QR code of the hotspot.
            "WIFI:T:WPA;S:{};;",
            "WIFI:T:WPA;S:{};P:{password};;",
            "{url}#code={access_code}",
            "Connect",
            "ssid",
            "StartHotspot",
            "Stop",
            "Scan",
            "ScannedNetwork",
            "rssi",
            "secured",
            "Secret(..)",
            "HotspotPassword(..)",
            "PasswordEntry(..)",
            // The firmware images on the card, as C++ names them.
            "firmware.bin",
            "force_update.bin",
            // The names of the screens in the log of a board.
            "home",
            "library",
            "reader",
            "book menu",
            "go to",
            "statistics",
            "settings",
            "settings page",
            "app",
            "transfer",
            "working",
            "note",
            "message",
            "notice",
            "import question",
            "networks",
            "firmware update",
            "calibre password",
            "link notice",
            "links",
            "notes",
            "search",
            "network",
            "web server",
            "calibre",
            "localsend",
            "printer",
            "time sync",
            "catalog",
            "catalog request",
            "clock",
        ];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        let mut folders = vec![dir];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                // The table itself, and the stored names of the settings' values; the tests of
                // the files on a card in memory and those of the shell, modules of tests only.
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let shell_tests =
                    path.ends_with("shell/tests.rs") || path.parent().is_some_and(|dir| dir.ends_with("shell/tests"));
                if name == "strings.rs" || name == "storage_tests.rs" || shell_tests {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                for literal in literals(&source) {
                    // Words outside the placeholders of `format!`.
                    let mut text = String::new();
                    let mut depth = 0;
                    for c in literal.chars() {
                        match c {
                            '{' => depth += 1,
                            '}' => depth = (depth - 1).max(0),
                            c if depth == 0 => text.push(c),
                            _ => {}
                        }
                    }
                    let words =
                        text.split(|c: char| !c.is_alphabetic()).filter(|word| word.chars().count() >= 2).count();
                    // The stored names of the settings' values, the file formats of the Wi-Fi
                    // networks, the Calibre password, the book catalogs, the page cache and the notes, the PapyriX
                    // settings read by the import, and the pattern files of hyphenation with
                    // their lines in the log, and the time zones of tzdata with their rules and
                    // the abbreviation UTC, the same in every language (no interface text).
                    let time_zone = path.parent().is_some_and(|dir| dir.ends_with("time_zone"));
                    let stored_value = time_zone
                        || [
                            "hyphen.rs",
                            "settings.rs",
                            "wifi.rs",
                            "calibre_password.rs",
                            "catalogs.rs",
                            "import.rs",
                            "secrets.rs",
                            "page_store.rs",
                            "note_index.rs",
                        ]
                        .contains(&name.as_str());
                    if words > 0 && !TECHNICAL.contains(&literal.as_str()) && !stored_value {
                        found.push(format!("{name}: {literal:?}"));
                    }
                }
            }
        }
        assert!(found.is_empty(), "interface texts outside the table: {found:#?}");
    }
}
