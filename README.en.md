# Ostrovok

[Contribute (developers and AI agents): modules, pets and pull requests](AGENTS.md)

Ostrovok (Russian “Островок”, “little island”) is a free, open source desktop companion for Windows 10 (1809) and 11: a small capsule at the top of the screen in the spirit of Dynamic Island. It is written in Rust and draws natively with Direct2D, without a browser engine. The interface speaks English and Russian: it follows the Windows language (and starts in Russian if you have a Russian keyboard layout), and you can choose another one in the settings. The project is not related to the travel service of the same name.

[По-русски](README.md)

## See Ostrovok in action

![Ostrovok overview: compact capsule, system stats, timer and shelf](docs/ostrovok-overview.webp)

*Real frames of the Ostrovok window against the built-in City wallpaper, with sample data. [Still preview](docs/ostrovok-overview.png).*

## Dock: a desktop in motion

![Ostrovok dock: reveal, hover magnification, active app indicator and auto-hide](docs/ostrovok-dock.webp)

*Real frames of the dock window with native icons for ten apps against the built-in Aurora wallpaper, with sample data. [Still preview](docs/ostrovok-dock.png).*

- An optional replacement for the Windows taskbar, switchable in Settings.
- Pinned and running apps together, with window-state and active-app indicators.
- Hover magnifies the icons smoothly, with app names and previews of open windows.
- The dock can auto-hide and reveal itself at the bottom edge. A minimized window flows into its icon and returns when clicked. Right-click an app and choose Minimize windows to put away only that app’s visible windows without closing them or touching other apps.
- Quick settings for network, Bluetooth, volume and brightness; a clock and calendar with Russian public holidays.
- Customize icon appearance with matching tiles, the apps' own colors, a shared color or clear glass.

## What it does
- Capsule: clock, music controls, volume and brightness, timer, notifications, download progress, a microphone switch during calls, weather with a card half an hour before rain
- Countdown timer: while running or paused, the duration presets become +1, +5, +15, +25 minutes and +1 hour to extend the existing countdown, preserving elapsed time and pause state. The total planned time is capped at ten hours; Reset returns to the usual presets. Focus is unchanged. On the completion card, Repeat starts the same completed duration again, including added minutes; +1 min and Done are still available. Dismissing the card disables Repeat. Timer names remain session-only.
- Stopwatch: on the Timer page, start, pause, resume, reset, and log up to ten splits. Switch between cumulative time (From start) and individual lap times without altering the recorded splits. Independent of countdown and Focus, keeps running when the island is collapsed, excludes PC sleep, and is session-only. The display refreshes only on its visible page.
- Settings → Look → Idle width: Auto keeps the familiar adaptive capsule; Wide and Wider set a larger minimum width without changing the scale. Applies to Clock at rest (including music and timer), not the drop, pet-only or hidden modes.
- Rings on the Overview page: CPU, memory, GPU, fan, disk, device batteries and network speed (download and upload)
- A volume slider for every app that plays sound: turn a game down and a call up. The page opens from the three-slider button next to the volume
- Desktop widgets, off until you add them: clock, calendar with holidays, weather, music, computer load, notes, focus timer, device batteries, game history and screen time (click a day or an app to see just that one). Drag them around, change their size and look; they snap to a grid and remember their place. When windows cover the desktop or a game is running, they draw nothing. The Computer widget also has a Network face for download and upload in MiB/s from the same Windows counters as the network ring. It requests existing sensor samples only while visible; no addresses, websites or traffic contents are read
- Weather widget: choose Other face for the dated upcoming forecast (one, three or five days, depending on size). It uses the weather service's dates and local UTC offset, not the computer's time zone, with no extra requests. An outdated or undated forecast waits for the usual refresh instead of guessing a date.
- Quick widget sets: Time (clock, calendar and Focus) and PC (clock, computer and batteries) add just the missing cards without replacing saved positions, sizes or faces. Repeated clicks do not create duplicates; if the desktop is full, only cards that fit are added.
- World time: right-click the clock widget and choose Other face to cycle three city groups. Times use the Windows time zone database, including seasonal changes; no internet required. A −1 d or +1 d marker beneath the city indicates yesterday or tomorrow relative to the computer’s current local date.
- The Notes widget also has a next-reminder face (Other face), showing the nearest outstanding reminder and its countdown, including recurring tasks. The countdown updates once a minute while the tile is visible.
- Themes: the wallpaper, the colors of the island and the dock, the shape and the motion change in one click. Eleven are ready, you can save your own, and another one can come on by itself in the evening
- Song lyrics that follow the music line by line, off until you add them: click a line to jump to it, or keep the current line in the closed capsule. Words come from the open database lrclib.net, and not every song is there. You can shift the lines if they run early or late, or ask for another version
- A QR code for any link, to open it on your phone: paste the link into search or press the button next to it in clipboard history. The code is made on your computer, nothing goes online
- Battery level of wireless mice, keyboards and headsets: Bluetooth ones, and many models with their own USB receiver (Logitech, Razer, SteelSeries, HyperX, AJAZZ and others). Ostrovok only asks known models for the battery level and link state and never changes device settings. Only an AJAZZ mouse has been tested on real hardware
- Shelf: drop files on the capsule and drag them out later
- Launcher: apps, open windows, files and Windows settings, a calculator, a unit converter (“10 km in miles”), timers (“timer 5 min”) and the time in another city (“time in Tokyo”), all offline, and amounts of money (“100 dollars”) at Bank of Russia rates if you allow it to ask for them
- Optional dock instead of the taskbar, with window previews and a calendar that knows Russian public holidays. A minimized window pours into its dock icon and flows back out on a click. Icons can sit on matching tiles, in their own colors, in a single one or as clear glass
- Optional file manager: tabs, search, thumbnails, quick look, archives
- Optional task manager and live wallpapers that react to the cursor and move to your music (sound is never recorded)
- Your own picture, GIF or video as the wallpaper. A video loops without sound and pauses while windows cover the desktop
- Live events from your own scripts: `ostrovok.exe --live "Build" 40 "step 2 of 5"`, then `--live "Build" done` (or `fail`, `wait`, `on`, `off`)
- A pet that lives in the capsule, including a capybara, glasses as an accessory, and an owl jumping rope as an alternate trick
- Game history, off until you add it: how long and what you played by day, month and year. Full-screen games only, from five minutes
- Screen time, off until you add it: how many hours each program was in use today, this week and this month. It stops counting when you step away and never reads window titles or websites
- Focus, off until you add it: work and rest rounds. While you work, Ostrovok holds its own notifications until the break. Windows shows its own banners unless you turn on Do Not Disturb
- Screenshots, off until you add them: a picture taken with Snipping Tool or PrtScn lands on the island as a card. Drag it into a chat or a folder, save it, put it on the shelf or copy the text from it. Text is read by Windows itself, offline
- Notes, off until you add them: to-dos and reminders, one-off or repeating. The time is read from plain words, in English or Russian: “call Anna tomorrow at 9”, “water the plants every weekday at 18:30”
- Clipboard history, off until you add it: the last 30 texts, links, pictures and files, plus up to 20 pinned. It lives in memory only; pinned items are saved encrypted for your Windows account. Anything an app marks as secret is never read, but a password copied from an ordinary window is stored like any other text
- Five-step introduction. In 2.19.15 the updated introduction is offered to existing users as well until explicitly completed or skipped; it can always be opened in Settings.
- Modules (Settings → Modules): remove the parts you do not need. A removed part does not run at all, and its settings and records stay until you add it back

Under a full-screen game everything hides and stops drawing.

**Neon Horizon** is a built-in live wallpaper with a retro sunset, faceted hills and a gently moving grid. It supports color tints, calm mode and music response.

![Live wallpapers: northern lights, jellyfish, rain, city, mountains and forest](docs/walls.png)

## Install and uninstall
Download `ostrovok-setup-….exe` from the [latest release](https://github.com/Krekish-hub/ostrovok/releases/latest) and run it. It installs for the current user and needs no administrator rights.

To uninstall, use Windows Settings → Apps → “Островок”. The uninstaller gives the taskbar, folders and Task Manager back to Windows and asks whether to delete the settings.

## Changes to your system
Nothing here happens without you turning it on, and every item can be turned off in the settings:
- start with Windows (a checkbox in the installer, ticked by default);
- the dock hides the Windows taskbar while Ostrovok is running;
- folders open in Ostrovok’s file manager;
- the Win key opens Ostrovok’s launcher;
- Ostrovok’s task manager opens instead of the Windows one.

The installer also registers the `.ostrov` file type, a small file with Ostrovok’s look that you can share. The uninstaller removes it.

Ostrovok requests administrator rights for one action at a time, and Windows asks you each time: replacing Task Manager, changing a startup entry that belongs to all users, ending a process that runs with such rights, or opening a program as administrator.

## Privacy
Ostrovok sends nothing about you without your consent. There are no accounts, ads or analytics. Settings, the log, the game history and the screen time (if you add them) stay in `%LOCALAPPDATA%\Ostrovok`; names of games and programs never go to the log or the reports. Five features use the network:
- **Updates.** Shortly after the computer starts and every six hours Ostrovok asks github.com for a new release and downloads it from there. It sends no information about you. Installing updates without asking can be turned off in the settings. Settings → Updates and reports → Release history shows the bundled release notes (original Russian text) offline.
- **Diagnostic reports.** Off until you agree. Ostrovok asks at most twice a day and stops once you answer. It goes to the author once a day or after a crash through a Google Form and holds no names, window titles, files, programs or networks. You can read the report and withdraw consent in the settings.
  - The basic report holds the Windows version, CPU, memory, GPU, displays, appearance settings, a random computer number and the log (smoothness, load, crash codes; only Windows and graphics driver libraries are named in them).
  - The detailed report adds USB device models (mouse, keyboard, headset) without serial numbers, the replies of the mouse and headset to the battery question, display layout and HDR, the system drive type and free space, the Windows edition, theme, power plan and uptime, which Ostrovok features are on (weather without the place), and how many times Ostrovok's own buttons and pages were used. What you opened, typed or searched for is never recorded. It has its own switch. If you agreed before 2.7.0, only the basic report is sent until you answer again.
- **Weather.** Off until you turn it on. It sends coordinates rounded to about a kilometre, or the place name you search for, to open-meteo.com, and coordinates to bigdatacloud.net for the place name. The last forecast is kept on your computer so it is there right after a start; turning weather off deletes it.
- **Exchange rates.** Off until you turn them on in Modules or press Enter on the offer in search. The list of Bank of Russia rates is downloaded from cbr.ru only when you type an amount (“100 dollars”), at most every three hours. The request is always the same and never contains the amount, the currency or anything you typed.
- **Lyrics.** Off until you add them in Modules or agree on their page. The title, the artist and the length of the song go to lrclib.net, only while the lyrics page is open or, if you turned on lyrics in the closed capsule, for each new song. Videos in a browser are not looked up on their own. The words stay in memory only and never go to the log or the reports.

Like any website, these services see the IP address a request comes from. The installer shows this policy (in Russian) before installation: [PRIVACY.md](PRIVACY.md).

## Code signing policy
Status: an application to SignPath Foundation is being prepared. Current releases are **not signed**. Once approved: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [Krekish-hub](https://github.com/Krekish-hub)
- Approvers: [Krekish-hub](https://github.com/Krekish-hub)

Only files built from this repository are signed: `ostrovok.exe` and the installer. Releases are built by [GitHub Actions](.github/workflows/release.yml) on GitHub-hosted runners from a version tag. Third-party code is linked from source; no third-party binaries are shipped. Changes from other people are accepted only after review, and every signing request is approved by hand.

## Build
```
cargo build --release
ISCC /DAppVersion=2.19.2 installer\ostrovok.iss
```
You need Rust (MSVC), Visual Studio Build Tools with C++ and Inno Setup 6.

## Security
Please report vulnerabilities [privately on GitHub](https://github.com/Krekish-hub/ostrovok/security/advisories/new).

## License
[MIT](LICENSE). Libraries inside the program and their licenses: [THIRD-PARTY.txt](THIRD-PARTY.txt).
